//! Evaluation order for passes that move part of an expression in front of
//! its statement. Operands to the left of the moved part are evaluated first.
use super::ast_walk::{self, any, assign, bind, block, branch, ident, not};
use mikasa_syntax::{
    ast::Span,
    expr::{BinOp, Block, Expr, ExprKind as E, Literal, Stmt, StrPart, Type, UnOp},
    program::Item,
};
use std::collections::HashSet;

/// Functions whose result is a scalar and can wait in a temporary.
#[derive(Default)]
pub(crate) struct Scalars(HashSet<String>);

impl Scalars {
    pub fn of(items: &[Item]) -> Self {
        Self(
            items
                .iter()
                .filter_map(|item| match item {
                    Item::Function {
                        name,
                        return_type: Some(Type::Int | Type::Bool | Type::Float | Type::Str),
                        ..
                    } => Some(name.clone()),
                    _ => None,
                })
                .collect(),
        )
    }

    pub fn insert(&mut self, name: String) {
        self.0.insert(name);
    }

    /// Whether an untyped temporary can hold the value of `expr`.
    pub fn holds(&self, expr: &Expr) -> bool {
        match &expr.kind {
            E::Ident(_)
            | E::Literal(_)
            | E::Binary { .. }
            | E::Index { .. }
            | E::Member { .. }
            | E::Cast { .. }
            | E::Ternary { .. } => true,
            E::Unary { op, .. } => matches!(op, UnOp::Neg | UnOp::Not),
            E::Call { callee, .. } => match &callee.kind {
                E::Ident(name) => {
                    self.0.contains(name)
                        || mikasa_syntax::rust_forms::statics::arity(name).is_some()
                }
                E::Member { field, .. } => matches!(
                    field.as_str(),
                    "len" | "byte_len" | "byte_at" | "is_empty" | "to_string"
                ),
                _ => false,
            },
            _ => false,
        }
    }
}

/// Whether `expr` has the same value wherever it is evaluated.
pub(crate) fn is_constant(expr: &Expr) -> bool {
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

/// A call that builds a value and needs the context it is written in.
fn is_constructor(expr: &Expr) -> bool {
    matches!(&expr.kind, E::Call { callee, .. } if match &callee.kind {
        E::Path { .. } => true,
        E::Ident(name) => matches!(name.as_str(), "Some" | "Ok" | "Err"),
        _ => false,
    })
}

/// Keep aggregates and constructors in place and save what they are made of.
/// Returns whether `expr` was such a form.
pub(crate) fn save_parts(expr: &mut Expr, save: &mut dyn FnMut(&mut Expr)) -> bool {
    let constructor = is_constructor(expr);
    match &mut expr.kind {
        E::StructLit { fields, spread, .. } => {
            for (_, value) in fields {
                save(value);
            }
            if let Some(spread) = spread {
                save(spread);
            }
        }
        E::Array(items) | E::Tuple(items) => items.iter_mut().for_each(save),
        E::Call { args, .. } if constructor => args.iter_mut().for_each(save),
        _ => return false,
    }
    true
}

/// Calls that only read their operands.
fn only_reads(expr: &Expr) -> bool {
    let E::Call { callee, .. } = &expr.kind else {
        return true;
    };
    match &callee.kind {
        E::Ident(name) => {
            name == super::NATIVE_TEXT_UNPACK
                || name == super::NATIVE_TEXT_PACK
                || name.starts_with("<Result literal")
                || name.starts_with("native_math_")
        }
        E::Member { field, .. } => matches!(
            field.as_str(),
            "len" | "byte_len" | "byte_at" | "is_empty" | "is_ok" | "is_err" | "to_string"
        ),
        E::Path { .. } => true,
        _ => false,
    }
}

fn root(expr: &Expr) -> Option<&str> {
    match &expr.kind {
        E::Ident(name) => Some(name),
        E::Member { base, .. } | E::Index { base, .. } => root(base),
        E::Unary { expr, .. } => root(expr),
        _ => None,
    }
}

/// Whether `later` may change the local `name`.
fn changes(later: &[Stmt], name: &str) -> bool {
    let writes = |e: &Expr| match &e.kind {
        E::Assign { target, .. } => root(target) == Some(name),
        E::Unary {
            op: UnOp::RefMut,
            expr,
        } => root(expr) == Some(name),
        E::Call { callee, .. } => {
            matches!(&callee.kind, E::Member { base, .. } if root(base) == Some(name))
                && !only_reads(e)
        }
        _ => false,
    };
    let mut body = block(later.to_vec(), Span::default());
    let mut found = ast_walk::any_in(&body, &writes);
    let _ = ast_walk::each_stmt_mut(&mut body, &mut |stmt| {
        found |= match stmt {
            Stmt::Let { name: bound, .. } => bound == name,
            Stmt::IncDec { target, .. } => root(target) == Some(name),
            _ => false,
        };
        Ok(())
    });
    found
}

/// Whether evaluating `expr` after `later` could give another result.
fn observable(expr: &Expr, later: &[Stmt]) -> bool {
    any(expr, &|e| match &e.kind {
        E::Call { .. } => !only_reads(e) && !is_constructor(e),
        E::Assign { .. } | E::Block(_) | E::Try { .. } | E::Match { .. } => true,
        E::Ident(name) => changes(later, name),
        _ => false,
    })
}

/// Evaluate `expr` now, ahead of `later`, when moving it behind them shows.
pub(crate) fn save_before(
    expr: &mut Expr,
    later: &[Stmt],
    out: &mut Vec<Stmt>,
    fresh: &mut dyn FnMut() -> String,
    scalars: &Scalars,
) {
    if is_constant(expr) || !observable(expr, later) {
        return;
    }
    if save_parts(expr, &mut |part| {
        save_before(part, later, out, fresh, scalars)
    }) {
        return;
    }
    if !scalars.holds(expr) {
        // A wrapper such as `value.unwrap()` or `dbg(value)` stays in place.
        if let E::Call { callee, args, .. } = &mut expr.kind {
            if let E::Member { base, .. } = &mut callee.kind {
                if matches!(base.kind, E::Call { .. }) {
                    save_before(base, later, out, fresh, scalars);
                }
            }
            for arg in args {
                save_before(arg, later, out, fresh, scalars);
            }
        }
        return;
    }
    let span = expr.span;
    let slot = fresh();
    let value = std::mem::replace(expr, ident(&slot, span));
    out.push(bind(&slot, None, value, false, span));
}

/// Operands lowered one by one, each with the statements it moved out.
#[derive(Default)]
pub(crate) struct Sequence {
    parts: Vec<Vec<Stmt>>,
}

impl Sequence {
    pub fn push(&mut self, moved: Vec<Stmt>) {
        self.parts.push(moved);
    }

    /// Append the moved statements to `out`, saving each operand that
    /// precedes a later moved part.
    pub fn finish(
        self,
        operands: Vec<&mut Expr>,
        out: &mut Vec<Stmt>,
        fresh: &mut dyn FnMut() -> String,
        scalars: &Scalars,
    ) {
        let Some(last) = self.parts.iter().rposition(|part| !part.is_empty()) else {
            return;
        };
        let later: Vec<Stmt> = self.parts.iter().flatten().cloned().collect();
        for (i, (operand, part)) in operands.into_iter().zip(self.parts).enumerate() {
            out.extend(part);
            if i < last {
                save_before(operand, &later, out, fresh, scalars);
            }
        }
    }
}

/// `lhs && rhs` or `lhs || rhs` whose right side moved statements out.
pub(crate) fn short_circuit(
    op: BinOp,
    lhs: Expr,
    mut moved: Vec<Stmt>,
    rhs: Expr,
    slot: &str,
    out: &mut Vec<Stmt>,
    span: Span,
) -> Expr {
    out.push(bind(slot, Some(Type::Bool), lhs, true, span));
    moved.push(assign(ident(slot, span), rhs, span));
    let cond = if op == BinOp::And {
        ident(slot, span)
    } else {
        not(ident(slot, span), span)
    };
    out.push(branch(cond, block(moved, span), None, span));
    ident(slot, span)
}

/// `while cond { body }` as a loop that runs `moved` before every test.
pub(crate) fn retested_loop(mut moved: Vec<Stmt>, cond: Expr, mut body: Block, span: Span) -> Stmt {
    moved.push(branch(
        not(cond, span),
        block(vec![Stmt::Break { span }], span),
        None,
        span,
    ));
    moved.append(&mut body.stmts);
    body.stmts = moved;
    Stmt::Loop { body, span }
}

/// One statement for `stmts`.
pub(crate) fn single(mut stmts: Vec<Stmt>, span: Span) -> Stmt {
    if stmts.len() == 1 {
        stmts.pop().expect("one statement")
    } else {
        Stmt::BlockStmt(block(stmts, span))
    }
}
