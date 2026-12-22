//! Scalar reference parameters without a pointer ABI.
//!
//! Lower before contract checking so the usual control-flow checker sees every
//! temporary loan and use. A shared parameter copies a scalar read; the
//! exclusive parameter of a unit function copies a scalar in and returns it
//! for the caller to write back. This is observationally equivalent in this
//! subset: no escaping references, callbacks, global access from a helper,
//! or concurrent code, and conflicting argument loans must all be rejected.
//! Checking and machine lowering still run on both sides of every call.

use super::{
    effect, error, AssignOp, Block, Check, Effect, Expr, ExprKind, Item, Program, Span, Stmt,
    StrPart, Type, UnOp,
};
use mikasa_syntax::expr::Literal;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scalar {
    Int,
    Bool,
}

impl Scalar {
    fn native(self) -> Type {
        match self {
            Self::Int => Type::Int,
            Self::Bool => Type::Bool,
        }
    }

    fn spelling(self) -> &'static str {
        match self {
            Self::Int => "i64",
            Self::Bool => "bool",
        }
    }
}

#[derive(Clone, Copy)]
struct Borrow {
    scalar: Scalar,
    exclusive: bool,
}

impl Borrow {
    fn parse(ty: Option<&Type>, at: Span) -> Check<Option<Self>> {
        let Some(Type::Named(name, args)) = ty else {
            return Ok(None);
        };
        let Some(rest) = name.strip_prefix('&') else {
            return Ok(None);
        };
        let rest = rest.trim_start();
        let exclusive = rest.starts_with("mut ");
        let rest = rest.strip_prefix("mut ").unwrap_or(rest).trim();
        let scalar =
            match (rest, args.as_slice()) {
                ("int" | "i64", []) => Scalar::Int,
                ("bool", []) => Scalar::Bool,
                _ => return Err(error(
                    at,
                    format!("native reference parameters support only &int, &mut int, &bool, or &mut bool; got {name:?}"),
                )),
            };
        Ok(Some(Self { scalar, exclusive }))
    }

    fn operator(self) -> UnOp {
        if self.exclusive {
            UnOp::RefMut
        } else {
            UnOp::Ref
        }
    }
}

struct Helper {
    borrows: Vec<Option<Borrow>>,
}

pub(super) fn lower(program: &mut Program) -> Check<()> {
    // An immutable string slice is already represented by a literal-pool
    // handle. This is not a borrow of a mutable local scalar.
    // Track the selected parameter positions before erasing the borrowed type.
    let mut string_args: HashMap<String, Vec<usize>> = HashMap::new();
    for item in &mut program.items {
        if let Item::Function { name, params, .. } = item {
            for (index, p) in params.iter_mut().enumerate() {
                // Lifetime normalization spells the source &str alias &string.
                if matches!(&p.ty, Some(Type::Named(ty, args)) if matches!(ty.as_str(), "&str" | "&string" | "&String") && args.is_empty())
                {
                    if name == "main" {
                        return Err(error(p.span, "native main cannot borrow parameters"));
                    }
                    string_args.entry(name.clone()).or_default().push(index);
                    p.ty = Some(Type::Str);
                }
            }
        }
    }
    let mut helpers = HashMap::new();
    for item in &program.items {
        if let Item::Function {
            name,
            params,
            return_type,
            span,
            ..
        } = item
        {
            // No allocation per signature in ordinary scalar programs.
            if !params
                .iter()
                .any(|p| matches!(&p.ty, Some(Type::Named(name, _)) if name.starts_with('&')))
            {
                continue;
            }
            let borrows: Vec<_> = params
                .iter()
                .map(|p| Borrow::parse(p.ty.as_ref(), p.span))
                .collect::<Check<_>>()?;
            if name == "main" {
                return Err(error(*span, "native main cannot borrow parameters"));
            }
            let exclusive = borrows.iter().flatten().filter(|arg| arg.exclusive).count();
            if exclusive > 1 {
                return Err(error(
                    *span,
                    "a native helper can take at most one mutable reference",
                ));
            }
            if exclusive == 1 {
                let mut actual = return_type.clone();
                effect(&mut actual);
                if actual.is_some_and(|ty| ty != Type::Unit) {
                    return Err(error(
                        *span,
                        "a native helper with a mutable reference must return void",
                    ));
                }
            }
            helpers.insert(name.clone(), Helper { borrows });
        }
    }
    if helpers.is_empty() && string_args.is_empty() {
        return Ok(());
    }
    let mut top = Lower::new(&helpers, &string_args);
    for item in &mut program.items {
        match item {
            Item::Function {
                name,
                params,
                return_type,
                body,
                span,
                ..
            } => {
                let mut lower = Lower::new(&helpers, &string_args);
                // Rewrite only source nodes, not generated call sites.
                lower.block(body)?;
                if let Some(helper) = helpers.get(name) {
                    if helper.borrows.len() != params.len() {
                        return Err(error(*span, format!("duplicate function `{name}`")));
                    }
                    let mut setup = Vec::new();
                    let mut writeback = None;
                    for (param, borrow) in params.iter_mut().zip(&helper.borrows) {
                        let Some(borrow) = *borrow else { continue };
                        let original = std::mem::replace(&mut param.name, lower.fresh("parameter"));
                        param.ty = Some(borrow.scalar.native());
                        let owner = if borrow.exclusive {
                            let owner = lower.fresh("mutable parameter");
                            setup.push(binding(
                                owner.clone(),
                                true,
                                None,
                                ident(&param.name, param.span),
                            ));
                            writeback = Some((original.clone(), borrow.scalar));
                            owner
                        } else {
                            param.name.clone()
                        };
                        setup.push(binding(
                            original,
                            false,
                            None,
                            unary(borrow.operator(), ident(&owner, param.span)),
                        ));
                    }
                    if let Some((loan, scalar)) = writeback {
                        *return_type = Some(match effect(return_type) {
                            Some(effect) => Type::Named(
                                format!(
                                    "{}<{}>",
                                    if effect == Effect::Pure { "Pure" } else { "IO" },
                                    scalar.spelling()
                                ),
                                vec![],
                            ),
                            None => scalar.native(),
                        });
                        lower.return_slots(body, &loan);
                        // Retain the original unit-tail check, including a
                        // call or assignment with observable side effects.
                        if let Some(tail) = body.tail.take() {
                            body.stmts.push(lower.unit_guard(*tail));
                        }
                        body.tail = Some(Box::new(deref(&loan, body.span)));
                    }
                    setup.append(&mut body.stmts);
                    body.stmts = setup;
                }
            }
            Item::Stmt(stmt) => top.stmt(stmt)?,
            _ => {}
        }
    }
    Ok(())
}

struct Lower<'a> {
    helpers: &'a HashMap<String, Helper>,
    string_args: &'a HashMap<String, Vec<usize>>,
    next: usize,
}

impl<'a> Lower<'a> {
    fn new(
        helpers: &'a HashMap<String, Helper>,
        string_args: &'a HashMap<String, Vec<usize>>,
    ) -> Self {
        Self {
            helpers,
            string_args,
            next: 0,
        }
    }

    fn fresh(&mut self, role: &str) -> String {
        let n = self.next;
        self.next += 1;
        // This is not a source identifier. The colon/space cannot be part
        // of a local token; keeping a readable role aids alias diagnostics.
        format!("<{role} {n}>")
    }

    fn unit_guard(&mut self, value: Expr) -> Stmt {
        binding(self.fresh("void return"), false, Some(Type::Unit), value)
    }

    fn return_slots(&mut self, block: &mut Block, loan: &str) {
        for stmt in &mut block.stmts {
            self.return_slot(stmt, loan);
        }
    }

    fn return_slot(&mut self, stmt: &mut Stmt, loan: &str) {
        match stmt {
            Stmt::Return { value, span } => {
                let updated = deref(loan, *span);
                *value = Some(match value.take() {
                    None => updated,
                    Some(value) => Expr::new(
                        ExprKind::Block(Block {
                            stmts: vec![self.unit_guard(value)],
                            tail: Some(Box::new(updated)),
                            span: *span,
                        }),
                        *span,
                    ),
                });
            }
            Stmt::BlockStmt(body)
            | Stmt::While { body, .. }
            | Stmt::Loop { body, .. }
            | Stmt::For { body, .. } => self.return_slots(body, loan),
            Stmt::If { then, els, .. } => {
                self.return_slots(then, loan);
                if let Some(other) = els {
                    self.return_slot(other, loan);
                }
            }
            // Native returns inside value expressions, as well as unsafe
            // blocks and defer/guard, are rejected separately by the backend.
            _ => {}
        }
    }

    fn block(&mut self, block: &mut Block) -> Check<()> {
        for stmt in &mut block.stmts {
            self.stmt(stmt)?;
        }
        if let Some(tail) = &mut block.tail {
            self.expr(tail)?;
        }
        Ok(())
    }

    fn stmt(&mut self, stmt: &mut Stmt) -> Check<()> {
        match stmt {
            Stmt::Let { value, .. } | Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    self.expr(value)?;
                }
            }
            Stmt::Expr(expr) | Stmt::IncDec { target: expr, .. } => self.expr(expr)?,
            Stmt::If {
                cond, then, els, ..
            } => {
                self.expr(cond)?;
                self.block(then)?;
                if let Some(other) = els {
                    self.stmt(other)?;
                }
            }
            Stmt::While { cond, body, .. }
            | Stmt::For {
                iter: cond, body, ..
            } => {
                self.expr(cond)?;
                self.block(body)?;
            }
            Stmt::Loop { body, .. } | Stmt::BlockStmt(body) => self.block(body)?,
            _ => {}
        }
        Ok(())
    }

    fn expr(&mut self, expr: &mut Expr) -> Check<()> {
        match &mut expr.kind {
            ExprKind::Call {
                callee,
                args,
                turbofish: None,
            } => {
                for arg in args.iter_mut() {
                    self.expr(arg)?;
                }
                let ExprKind::Ident(name) = &callee.kind else {
                    return Ok(());
                };
                if let Some(indices) = self.string_args.get(name) {
                    for &index in indices {
                        if let Some(arg) = args.get_mut(index) {
                            if let ExprKind::Unary {
                                op: UnOp::Ref,
                                expr,
                            } = &arg.kind
                            {
                                *arg = *expr.clone();
                            }
                        }
                    }
                }
                if let Some(helper) = self.helpers.get(name) {
                    let callee = callee.clone();
                    let args = std::mem::take(args);
                    expr.kind = self.call(callee, name, helper, args, expr.span)?;
                }
            }
            ExprKind::Literal(Literal::Str(template)) => {
                for part in &mut template.parts {
                    if let StrPart::Expr(e) = part {
                        self.expr(e)?;
                    }
                }
            }
            ExprKind::Unary { expr, .. } => self.expr(expr)?,
            ExprKind::Binary { lhs, rhs, .. }
            | ExprKind::Range {
                start: lhs,
                end: rhs,
                ..
            }
            | ExprKind::Assign {
                target: lhs,
                value: rhs,
                ..
            } => {
                self.expr(lhs)?;
                self.expr(rhs)?;
            }
            ExprKind::If { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                if let Some(other) = els {
                    self.expr(other)?;
                }
            }
            ExprKind::Ternary { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                self.expr(els)?;
            }
            ExprKind::Block(block) => self.block(block)?,
            _ => {}
        }
        Ok(())
    }

    fn call(
        &mut self,
        callee: Box<Expr>,
        name: &str,
        helper: &Helper,
        args: Vec<Expr>,
        span: Span,
    ) -> Check<ExprKind> {
        if args.len() != helper.borrows.len() {
            return Err(error(
                span,
                format!(
                    "`{name}` expects {} arguments, got {}",
                    helper.borrows.len(),
                    args.len()
                ),
            ));
        }
        let mut stmts = Vec::with_capacity(args.len());
        let mut actual = Vec::with_capacity(args.len());
        let mut update = None;
        for (index, (mut arg, borrow)) in args.into_iter().zip(&helper.borrows).enumerate() {
            let local = self.fresh("argument");
            let at = arg.span;
            if let Some(borrow) = borrow {
                // A bare place adopts the known signature. Lower it to the same
                // loan as explicit syntax, never a copy or temporary owner.
                if matches!(arg.kind, ExprKind::Ident(_)) {
                    arg = unary(borrow.operator(), arg);
                }
                if !matches!(&arg.kind, ExprKind::Unary { op, .. } if *op == borrow.operator()) {
                    let expected = if borrow.exclusive {
                        "&mut place"
                    } else {
                        "&place"
                    };
                    return Err(error(
                        at,
                        format!(
                            "argument {} of `{name}` requires an explicit `{expected}`",
                            index + 1
                        ),
                    ));
                }
                actual.push(deref(&local, at));
                if borrow.exclusive {
                    update = Some(deref(&local, at));
                }
            } else {
                actual.push(ident(&local, at));
            }
            stmts.push(binding(local, false, None, arg));
        }
        let call = Expr::new(
            ExprKind::Call {
                callee,
                args: actual,
                turbofish: None,
            },
            span,
        );
        let tail = match update {
            Some(target) => Expr::new(
                ExprKind::Assign {
                    target: Box::new(target),
                    op: AssignOp::Plain,
                    value: Box::new(call),
                },
                span,
            ),
            None => call,
        };
        Ok(ExprKind::Block(Block {
            stmts,
            tail: Some(Box::new(tail)),
            span,
        }))
    }
}

fn binding(name: String, mutable: bool, ty: Option<Type>, value: Expr) -> Stmt {
    let span = value.span;
    Stmt::Let {
        name,
        mutable,
        ty,
        value: Some(value),
        span,
    }
}

fn ident(name: &str, span: Span) -> Expr {
    Expr::new(ExprKind::Ident(name.into()), span)
}

fn unary(op: UnOp, expr: Expr) -> Expr {
    let span = expr.span;
    Expr::new(
        ExprKind::Unary {
            op,
            expr: Box::new(expr),
        },
        span,
    )
}

fn deref(name: &str, span: Span) -> Expr {
    unary(UnOp::Deref, ident(name, span))
}

#[cfg(test)]
mod tests {
    use crate::native_contract::{prepare_with_cache, ProofCache, ProofStats};
    use mikasa_syntax::program::parse_program;

    #[test]
    fn watch_proof_cache_cannot_reuse_a_changed_reference_call() {
        let initial =
            "func int fetch(v: &int) { return *v }\nfunc main() { x = 1; println(fetch(&x)) }";
        let changed =
            "func int fetch(v: int) { return v }\nfunc main() { x = 1; println(fetch(&x)) }";
        let mut cache = ProofCache::default();
        let mut stats = ProofStats::default();
        prepare_with_cache(parse_program(initial), Some(&mut cache), &mut stats).unwrap();
        assert_eq!(stats.checked, 2);
        let mut stats = ProofStats::default();
        prepare_with_cache(parse_program(initial), Some(&mut cache), &mut stats).unwrap();
        assert_eq!(stats.reused, 2);
        assert!(
            prepare_with_cache(parse_program(changed), Some(&mut cache), &mut stats)
                .unwrap_err()
                .contains("initialize a local loan")
        );
    }
}
