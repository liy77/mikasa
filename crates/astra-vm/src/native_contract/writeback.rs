//! Calls that change a record through `&mut` or a mutating method.
//!
//! The callee returns the changed record, alone or paired with its result.
//! Each call moves in front of its statement and stores the record back in
//! the caller. Operands evaluated earlier are saved first, and calls on
//! conditional paths stay on those paths.
use super::ast_walk::{any, assign, bind, block, branch, callee, field, ident, not};
use super::{error, Check};
use mikasa_syntax::expr::{
    AssignOp, BinOp, Block, Expr, ExprKind as E, Literal, Stmt, StrPart, Type, UnOp,
};
use std::collections::HashMap;

#[derive(Clone)]
pub(super) struct Writeback {
    /// Position of the record among the arguments.
    pub owner: usize,
    /// Arguments passed as `&R`.
    pub shared: Vec<usize>,
    /// What the lowered callee returns.
    pub returned: Type,
    /// The source result, when `returned` pairs it with the record.
    pub result: Option<Type>,
}

pub(super) fn lower(body: &mut Block, calls: &HashMap<String, Writeback>) -> Check<()> {
    let mut pass = Pass { calls, next: 0 };
    pass.block(body)
}

struct Pass<'a> {
    calls: &'a HashMap<String, Writeback>,
    next: usize,
}

fn root(expr: &Expr) -> Option<&str> {
    match &expr.kind {
        E::Ident(name) => Some(name),
        E::Member {
            base,
            optional: false,
            ..
        } => root(base),
        _ => None,
    }
}

fn unborrow(expr: &mut Expr) {
    if let E::Unary {
        op: UnOp::Ref | UnOp::RefMut,
        expr: inner,
    } = &expr.kind
    {
        *expr = (**inner).clone();
    }
}

fn is_constant(expr: &Expr) -> bool {
    match &expr.kind {
        E::Literal(Literal::Str(text)) => text.parts.iter().all(|p| matches!(p, StrPart::Lit(_))),
        E::Literal(_) | E::Path { .. } => true,
        E::Unary {
            op: UnOp::Neg,
            expr,
        } => is_constant(expr),
        _ => false,
    }
}

impl Pass<'_> {
    fn fresh(&mut self, kind: &str) -> String {
        self.next += 1;
        format!("__hoist_{kind}_{}", self.next)
    }

    fn target(&self, expr: &Expr) -> Option<&Writeback> {
        self.calls.get(callee(expr)?)
    }

    fn contains(&self, expr: &Expr) -> bool {
        any(expr, &|e| self.target(e).is_some())
    }

    fn block(&mut self, body: &mut Block) -> Check<()> {
        let mut out = Vec::with_capacity(body.stmts.len());
        for stmt in std::mem::take(&mut body.stmts) {
            self.stmt(stmt, &mut out)?;
        }
        if let Some(mut tail) = body.tail.take() {
            if self.target(&tail).is_some_and(|w| w.result.is_none()) {
                self.discard(*tail, &mut out)?;
            } else {
                self.expr(&mut tail, &mut out)?;
                body.tail = Some(tail);
            }
        }
        body.stmts = out;
        Ok(())
    }

    fn nested(&mut self, stmt: Stmt) -> Check<Stmt> {
        let span = stmt.span();
        let mut out = Vec::new();
        self.stmt(stmt, &mut out)?;
        Ok(if out.len() == 1 {
            out.pop().unwrap()
        } else {
            Stmt::BlockStmt(block(out, span))
        })
    }

    fn stmt(&mut self, mut stmt: Stmt, out: &mut Vec<Stmt>) -> Check<()> {
        let span = stmt.span();
        match &mut stmt {
            Stmt::Expr(expr) => {
                if self.target(expr).is_some() {
                    let expr = std::mem::replace(expr, ident("", span));
                    return self.discard(expr, out);
                }
                self.expr(expr, out)?;
            }
            Stmt::Let {
                value: Some(value), ..
            }
            | Stmt::Return {
                value: Some(value), ..
            }
            | Stmt::Yield {
                value: Some(value), ..
            } => self.expr(value, out)?,
            Stmt::If {
                cond, then, els, ..
            } => {
                self.expr(cond, out)?;
                self.block(then)?;
                if let Some(other) = els.take() {
                    *els = Some(Box::new(self.nested(*other)?));
                }
            }
            Stmt::While {
                cond,
                let_pattern,
                body,
                ..
            } => {
                self.block(body)?;
                let mut head = Vec::new();
                self.expr(cond, &mut head)?;
                if !head.is_empty() {
                    if let_pattern.is_some() {
                        return Err(error(span, "unsupported mutating call in a loop condition"));
                    }
                    // The condition runs again on every iteration.
                    head.push(branch(
                        not(cond.clone(), span),
                        block(vec![Stmt::Break { span }], span),
                        None,
                        span,
                    ));
                    head.append(&mut body.stmts);
                    body.stmts = head;
                    stmt = Stmt::Loop {
                        body: std::mem::replace(body, block(Vec::new(), span)),
                        span,
                    };
                }
            }
            Stmt::For { iter, body, .. }
            | Stmt::Guard {
                cond: iter,
                els: body,
                ..
            } => {
                self.expr(iter, out)?;
                self.block(body)?;
            }
            Stmt::Loop { body, .. }
            | Stmt::Defer { body, .. }
            | Stmt::Unsafe { body, .. }
            | Stmt::BlockStmt(body) => self.block(body)?,
            _ => {}
        }
        out.push(stmt);
        Ok(())
    }

    fn discard(&mut self, mut expr: Expr, out: &mut Vec<Stmt>) -> Check<()> {
        self.call(&mut expr, out, true).map(|_| ())
    }

    /// Emit the call and the store into its owner. Returns the result value.
    fn call(&mut self, expr: &mut Expr, out: &mut Vec<Stmt>, discard: bool) -> Check<Expr> {
        let span = expr.span;
        let info = self.target(expr).cloned().expect("writeback call");
        let E::Call { args, .. } = &mut expr.kind else {
            unreachable!()
        };
        let Some(owner) = args.get_mut(info.owner) else {
            return Err(error(span, "mutable record writeback needs a named owner"));
        };
        unborrow(owner);
        if root(owner).is_none() {
            return Err(error(span, "mutable record writeback needs a named owner"));
        }
        let owner = owner.clone();
        for &shared in &info.shared {
            if let Some(arg) = args.get_mut(shared) {
                unborrow(arg);
            }
        }
        for arg in args.iter_mut() {
            self.expr(arg, out)?;
        }
        let call = expr.clone();
        if info.result.is_none() {
            if !discard {
                return Err(error(
                    span,
                    "a mutating call without a result cannot be used as a value",
                ));
            }
            out.push(assign(owner, call, span));
            return Ok(ident("", span));
        }
        let temp = self.fresh("writeback");
        out.push(bind(&temp, Some(info.returned), call, false, span));
        out.push(assign(
            owner,
            field(ident(&temp, span), "owner", span),
            span,
        ));
        Ok(field(ident(&temp, span), "result", span))
    }

    /// Evaluate operands left to right, saving earlier ones before a later
    /// mutating call runs.
    fn sequence(&mut self, operands: Vec<&mut Expr>, out: &mut Vec<Stmt>) -> Check<()> {
        let last = operands.iter().rposition(|e| self.contains(e));
        let Some(last) = last else {
            return Ok(());
        };
        for (i, operand) in operands.into_iter().enumerate().take(last + 1) {
            self.expr(operand, out)?;
            if i < last && !is_constant(operand) && !self.is_saved(operand) {
                let span = operand.span;
                let saved = self.fresh("operand");
                let value = std::mem::replace(operand, ident(&saved, span));
                out.push(bind(&saved, None, value, false, span));
            }
        }
        Ok(())
    }

    fn is_saved(&self, expr: &Expr) -> bool {
        matches!(&expr.kind, E::Member { base, .. }
            if matches!(&base.kind, E::Ident(name) if name.starts_with("__hoist_writeback_")))
            || matches!(&expr.kind, E::Ident(name) if name.starts_with("__hoist_"))
            || matches!(
                &expr.kind,
                E::Unary {
                    op: UnOp::Ref | UnOp::RefMut,
                    ..
                }
            )
            || matches!(&expr.kind, E::StructLit { .. })
            || matches!(&expr.kind, E::Call { callee, .. } if matches!(callee.kind, E::Path { .. }))
            || matches!(&expr.kind, E::Closure { .. } | E::Range { .. })
    }

    /// Keep the statements of a conditional operand inside that operand.
    fn conditional(&mut self, expr: &mut Expr) -> Check<()> {
        if !self.contains(expr) {
            return Ok(());
        }
        let span = expr.span;
        if let E::Block(body) = &mut expr.kind {
            return self.block(body);
        }
        let mut stmts = Vec::new();
        if self.target(expr).is_some_and(|w| w.result.is_none()) {
            self.discard(expr.clone(), &mut stmts)?;
            *expr = Expr::new(E::Block(block(stmts, span)), span);
            return Ok(());
        }
        self.expr(expr, &mut stmts)?;
        if !stmts.is_empty() {
            *expr = Expr::new(
                E::Block(Block {
                    stmts,
                    tail: Some(Box::new(expr.clone())),
                    span,
                }),
                span,
            );
        }
        Ok(())
    }

    fn expr(&mut self, expr: &mut Expr, out: &mut Vec<Stmt>) -> Check<()> {
        if !self.contains(expr) {
            return Ok(());
        }
        let span = expr.span;
        if self.target(expr).is_some() {
            *expr = self.call(expr, out, false)?;
            return Ok(());
        }
        match &mut expr.kind {
            E::Literal(Literal::Str(text)) => {
                let parts = text
                    .parts
                    .iter_mut()
                    .filter_map(|part| match part {
                        StrPart::Expr(inner) => Some(inner.as_mut()),
                        StrPart::Lit(_) => None,
                    })
                    .collect();
                self.sequence(parts, out)?;
            }
            E::Call { callee, args, .. } => {
                let mut operands: Vec<&mut Expr> = Vec::new();
                if let E::Member { base, .. } = &mut callee.kind {
                    // A receiver stays in place unless it calls something itself.
                    if self.contains(base) {
                        operands.push(base);
                    }
                }
                operands.extend(args.iter_mut());
                self.sequence(operands, out)?;
            }
            E::Member { base: inner, .. }
            | E::Unary { expr: inner, .. }
            | E::Cast { expr: inner, .. }
            | E::Try { expr: inner } => self.expr(inner, out)?,
            E::Binary {
                op: op @ (BinOp::And | BinOp::Or),
                lhs,
                rhs,
            } => {
                self.expr(lhs, out)?;
                if self.contains(rhs) {
                    let slot = self.fresh("logic");
                    out.push(bind(&slot, Some(Type::Bool), (**lhs).clone(), true, span));
                    let mut inner = Vec::new();
                    self.expr(rhs, &mut inner)?;
                    inner.push(assign(ident(&slot, span), (**rhs).clone(), span));
                    let cond = if *op == BinOp::And {
                        ident(&slot, span)
                    } else {
                        not(ident(&slot, span), span)
                    };
                    out.push(branch(cond, block(inner, span), None, span));
                    *expr = ident(&slot, span);
                }
            }
            E::Binary { lhs, rhs, .. }
            | E::Index {
                base: lhs,
                index: rhs,
            }
            | E::Range {
                start: lhs,
                end: rhs,
                ..
            } => self.sequence(vec![lhs, rhs], out)?,
            E::NullCoalesce { lhs, rhs } => {
                self.expr(lhs, out)?;
                self.conditional(rhs)?;
            }
            E::Assign { target, op, value } => {
                self.expr(target, out)?;
                let compound = match op {
                    AssignOp::Add => Some(BinOp::Add),
                    AssignOp::Sub => Some(BinOp::Sub),
                    AssignOp::Mul => Some(BinOp::Mul),
                    AssignOp::Div => Some(BinOp::Div),
                    AssignOp::Rem => Some(BinOp::Rem),
                    _ => None,
                };
                if let (Some(compound), true) = (compound, self.contains(value)) {
                    if matches!(target.kind, E::Member { .. }) {
                        let mut left = (**target).clone();
                        self.sequence(vec![&mut left, value], out)?;
                        **value = super::ast_walk::binary(compound, left, (**value).clone(), span);
                        *op = AssignOp::Plain;
                        return Ok(());
                    }
                }
                self.expr(value, out)?;
            }
            E::Ternary { cond, then, els } => {
                self.expr(cond, out)?;
                self.conditional(then)?;
                self.conditional(els)?;
            }
            E::If { cond, then, els } => {
                self.expr(cond, out)?;
                self.conditional(then)?;
                if let Some(els) = els {
                    self.conditional(els)?;
                }
            }
            E::Array(items) | E::Tuple(items) => {
                self.sequence(items.iter_mut().collect(), out)?;
            }
            E::StructLit { fields, spread, .. } => {
                let mut operands: Vec<&mut Expr> = fields.iter_mut().map(|(_, v)| v).collect();
                if let Some(spread) = spread {
                    operands.push(spread);
                }
                self.sequence(operands, out)?;
            }
            E::Match { scrutinee, arms } => {
                self.expr(scrutinee, out)?;
                for arm in arms {
                    if arm.guard.as_ref().is_some_and(|g| self.contains(g)) {
                        return Err(error(
                            arm.span,
                            "mutating calls are not supported in match guards",
                        ));
                    }
                    self.conditional(&mut arm.body)?;
                }
            }
            E::Block(body) => self.block(body)?,
            E::Closure { .. } => {
                return Err(error(span, "mutating calls are not supported in closures"))
            }
            _ => {}
        }
        Ok(())
    }
}
