//! Exhaustive traversal of function bodies for the lowering passes.
//! Every expression form is visited, including string interpolation and
//! match guards, so a rewrite cannot silently miss a nested use.
use super::Check;
use mikasa_syntax::{
    ast::Span,
    expr::{
        AssignOp, BinOp, Block, Expr, ExprKind as E, Literal, Stmt, StrPart, StrTemplate, Type,
        UnOp,
    },
};

/// Visit the direct children of `expr` in evaluation order.
pub(crate) fn children_mut(
    expr: &mut Expr,
    visit: &mut dyn FnMut(&mut Expr) -> Check<()>,
) -> Check<()> {
    match &mut expr.kind {
        E::Literal(Literal::Str(text)) => {
            for part in &mut text.parts {
                if let StrPart::Expr(inner) = part {
                    visit(inner)?;
                }
            }
        }
        E::Literal(_) | E::Ident(_) | E::Path { .. } | E::Raw(_) => {}
        E::Member { base: inner, .. }
        | E::Unary { expr: inner, .. }
        | E::Cast { expr: inner, .. }
        | E::Try { expr: inner }
        | E::Closure { body: inner, .. } => visit(inner)?,
        E::Call { callee, args, .. } => {
            visit(callee)?;
            for arg in args {
                visit(arg)?;
            }
        }
        E::Index {
            base: lhs,
            index: rhs,
        }
        | E::Binary { lhs, rhs, .. }
        | E::NullCoalesce { lhs, rhs }
        | E::Range {
            start: lhs,
            end: rhs,
            ..
        }
        | E::Assign {
            target: lhs,
            value: rhs,
            ..
        } => {
            visit(lhs)?;
            visit(rhs)?;
        }
        E::Ternary { cond, then, els } => {
            visit(cond)?;
            visit(then)?;
            visit(els)?;
        }
        E::If { cond, then, els } => {
            visit(cond)?;
            visit(then)?;
            if let Some(els) = els {
                visit(els)?;
            }
        }
        E::Array(items) | E::Tuple(items) => {
            for item in items {
                visit(item)?;
            }
        }
        E::StructLit { fields, spread, .. } => {
            for (_, value) in fields {
                visit(value)?;
            }
            if let Some(spread) = spread {
                visit(spread)?;
            }
        }
        E::Match { scrutinee, arms } => {
            visit(scrutinee)?;
            for arm in arms {
                if let Some(guard) = &mut arm.guard {
                    visit(guard)?;
                }
                visit(&mut arm.body)?;
            }
        }
        E::Block(block) => block_children_mut(block, visit)?,
    }
    Ok(())
}

/// Visit the direct children of `expr` in evaluation order.
pub(crate) fn children<'a>(expr: &'a Expr, visit: &mut dyn FnMut(&'a Expr)) {
    match &expr.kind {
        E::Literal(Literal::Str(text)) => {
            for part in &text.parts {
                if let StrPart::Expr(inner) = part {
                    visit(inner);
                }
            }
        }
        E::Literal(_) | E::Ident(_) | E::Path { .. } | E::Raw(_) => {}
        E::Member { base: inner, .. }
        | E::Unary { expr: inner, .. }
        | E::Cast { expr: inner, .. }
        | E::Try { expr: inner }
        | E::Closure { body: inner, .. } => visit(inner),
        E::Call { callee, args, .. } => {
            visit(callee);
            args.iter().for_each(visit);
        }
        E::Index {
            base: lhs,
            index: rhs,
        }
        | E::Binary { lhs, rhs, .. }
        | E::NullCoalesce { lhs, rhs }
        | E::Range {
            start: lhs,
            end: rhs,
            ..
        }
        | E::Assign {
            target: lhs,
            value: rhs,
            ..
        } => {
            visit(lhs);
            visit(rhs);
        }
        E::Ternary { cond, then, els } => {
            visit(cond);
            visit(then);
            visit(els);
        }
        E::If { cond, then, els } => {
            visit(cond);
            visit(then);
            if let Some(els) = els {
                visit(els);
            }
        }
        E::Array(items) | E::Tuple(items) => items.iter().for_each(visit),
        E::StructLit { fields, spread, .. } => {
            for (_, value) in fields {
                visit(value);
            }
            if let Some(spread) = spread {
                visit(spread);
            }
        }
        E::Match { scrutinee, arms } => {
            visit(scrutinee);
            for arm in arms {
                if let Some(guard) = &arm.guard {
                    visit(guard);
                }
                visit(&arm.body);
            }
        }
        E::Block(block) => block_children(block, visit),
    }
}

pub(crate) fn block_children_mut(
    block: &mut Block,
    visit: &mut dyn FnMut(&mut Expr) -> Check<()>,
) -> Check<()> {
    for stmt in &mut block.stmts {
        stmt_children_mut(stmt, visit)?;
    }
    if let Some(tail) = &mut block.tail {
        visit(tail)?;
    }
    Ok(())
}

pub(crate) fn stmt_children_mut(
    stmt: &mut Stmt,
    visit: &mut dyn FnMut(&mut Expr) -> Check<()>,
) -> Check<()> {
    match stmt {
        Stmt::Let { value, .. } | Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
            if let Some(value) = value {
                visit(value)?;
            }
        }
        Stmt::Expr(value) | Stmt::IncDec { target: value, .. } => visit(value)?,
        Stmt::If {
            cond, then, els, ..
        } => {
            visit(cond)?;
            block_children_mut(then, visit)?;
            if let Some(els) = els {
                stmt_children_mut(els, visit)?;
            }
        }
        Stmt::While { cond, body, .. }
        | Stmt::For {
            iter: cond, body, ..
        }
        | Stmt::Guard {
            cond, els: body, ..
        } => {
            visit(cond)?;
            block_children_mut(body, visit)?;
        }
        Stmt::Loop { body, .. }
        | Stmt::Unsafe { body, .. }
        | Stmt::Defer { body, .. }
        | Stmt::BlockStmt(body) => block_children_mut(body, visit)?,
        Stmt::Contracts { clauses, .. } => {
            for clause in clauses {
                visit(&mut clause.expr)?;
            }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } => {}
    }
    Ok(())
}

pub(crate) fn block_children<'a>(block: &'a Block, visit: &mut dyn FnMut(&'a Expr)) {
    for stmt in &block.stmts {
        stmt_children(stmt, visit);
    }
    if let Some(tail) = &block.tail {
        visit(tail);
    }
}

pub(crate) fn stmt_children<'a>(stmt: &'a Stmt, visit: &mut dyn FnMut(&'a Expr)) {
    match stmt {
        Stmt::Let { value, .. } | Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
            if let Some(value) = value {
                visit(value);
            }
        }
        Stmt::Expr(value) | Stmt::IncDec { target: value, .. } => visit(value),
        Stmt::If {
            cond, then, els, ..
        } => {
            visit(cond);
            block_children(then, visit);
            if let Some(els) = els {
                stmt_children(els, visit);
            }
        }
        Stmt::While { cond, body, .. }
        | Stmt::For {
            iter: cond, body, ..
        }
        | Stmt::Guard {
            cond, els: body, ..
        } => {
            visit(cond);
            block_children(body, visit);
        }
        Stmt::Loop { body, .. }
        | Stmt::Unsafe { body, .. }
        | Stmt::Defer { body, .. }
        | Stmt::BlockStmt(body) => block_children(body, visit),
        Stmt::Contracts { clauses, .. } => {
            for clause in clauses {
                visit(&clause.expr);
            }
        }
        Stmt::Break { .. } | Stmt::Continue { .. } => {}
    }
}

/// Whether `expr` or any expression inside it satisfies `test`.
pub(crate) fn any(expr: &Expr, test: &dyn Fn(&Expr) -> bool) -> bool {
    if test(expr) {
        return true;
    }
    let mut found = false;
    children(expr, &mut |child| found = found || any(child, test));
    found
}

pub(crate) fn any_in(block: &Block, test: &dyn Fn(&Expr) -> bool) -> bool {
    let mut found = false;
    block_children(block, &mut |child| found = found || any(child, test));
    found
}

/// Rewrite every expression bottom-up.
pub(crate) fn rewrite(expr: &mut Expr, visit: &mut dyn FnMut(&mut Expr) -> Check<()>) -> Check<()> {
    children_mut(expr, &mut |child| rewrite(child, visit))?;
    visit(expr)
}

pub(crate) fn rewrite_block(
    block: &mut Block,
    visit: &mut dyn FnMut(&mut Expr) -> Check<()>,
) -> Check<()> {
    block_children_mut(block, &mut |child| rewrite(child, visit))
}

/// Visit every statement of `block`, including those inside expressions.
pub(crate) fn each_stmt_mut(
    block: &mut Block,
    visit: &mut dyn FnMut(&mut Stmt) -> Check<()>,
) -> Check<()> {
    fn in_expr(expr: &mut Expr, visit: &mut dyn FnMut(&mut Stmt) -> Check<()>) -> Check<()> {
        match &mut expr.kind {
            E::Block(block) => each_stmt_mut(block, visit),
            _ => children_mut(expr, &mut |child| in_expr(child, visit)),
        }
    }
    fn in_stmt(stmt: &mut Stmt, visit: &mut dyn FnMut(&mut Stmt) -> Check<()>) -> Check<()> {
        visit(stmt)?;
        match stmt {
            Stmt::If {
                cond, then, els, ..
            } => {
                in_expr(cond, visit)?;
                each_stmt_mut(then, visit)?;
                if let Some(els) = els {
                    in_stmt(els, visit)?;
                }
                Ok(())
            }
            Stmt::While { cond, body, .. }
            | Stmt::For {
                iter: cond, body, ..
            }
            | Stmt::Guard {
                cond, els: body, ..
            } => {
                in_expr(cond, visit)?;
                each_stmt_mut(body, visit)
            }
            Stmt::Loop { body, .. }
            | Stmt::Unsafe { body, .. }
            | Stmt::Defer { body, .. }
            | Stmt::BlockStmt(body) => each_stmt_mut(body, visit),
            other => stmt_children_mut(other, &mut |child| in_expr(child, visit)),
        }
    }
    for stmt in &mut block.stmts {
        in_stmt(stmt, visit)?;
    }
    if let Some(tail) = &mut block.tail {
        in_expr(tail, visit)?;
    }
    Ok(())
}

/// The name of a directly called function.
pub(crate) fn callee(expr: &Expr) -> Option<&str> {
    match &expr.kind {
        E::Call { callee, .. } => match &callee.kind {
            E::Ident(name) => Some(name),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn ident(name: &str, span: Span) -> Expr {
    Expr::new(E::Ident(name.into()), span)
}

pub(crate) fn int(value: i64, span: Span) -> Expr {
    Expr::new(E::Literal(Literal::Int(value)), span)
}

pub(crate) fn boolean(value: bool, span: Span) -> Expr {
    Expr::new(E::Literal(Literal::Bool(value)), span)
}

pub(crate) fn text(value: &str, span: Span) -> Expr {
    Expr::new(
        E::Literal(Literal::Str(StrTemplate {
            parts: vec![StrPart::Lit(value.into())],
        })),
        span,
    )
}

pub(crate) fn call(name: &str, args: Vec<Expr>, span: Span) -> Expr {
    Expr::new(
        E::Call {
            callee: Box::new(ident(name, span)),
            args,
            turbofish: None,
        },
        span,
    )
}

pub(crate) fn field(base: Expr, name: &str, span: Span) -> Expr {
    Expr::new(
        E::Member {
            base: Box::new(base),
            field: name.into(),
            optional: false,
        },
        span,
    )
}

pub(crate) fn method(base: Expr, name: &str, args: Vec<Expr>, span: Span) -> Expr {
    Expr::new(
        E::Call {
            callee: Box::new(field(base, name, span)),
            args,
            turbofish: None,
        },
        span,
    )
}

pub(crate) fn index(base: Expr, at: Expr, span: Span) -> Expr {
    Expr::new(
        E::Index {
            base: Box::new(base),
            index: Box::new(at),
        },
        span,
    )
}

pub(crate) fn binary(op: BinOp, lhs: Expr, rhs: Expr, span: Span) -> Expr {
    Expr::new(
        E::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        },
        span,
    )
}

pub(crate) fn not(expr: Expr, span: Span) -> Expr {
    Expr::new(
        E::Unary {
            op: UnOp::Not,
            expr: Box::new(expr),
        },
        span,
    )
}

pub(crate) fn bind(name: &str, ty: Option<Type>, value: Expr, mutable: bool, span: Span) -> Stmt {
    Stmt::Let {
        name: name.into(),
        mutable,
        ty,
        value: Some(value),
        span,
    }
}

pub(crate) fn assign(target: Expr, value: Expr, span: Span) -> Stmt {
    Stmt::Expr(Expr::new(
        E::Assign {
            target: Box::new(target),
            op: AssignOp::Plain,
            value: Box::new(value),
        },
        span,
    ))
}

pub(crate) fn block(stmts: Vec<Stmt>, span: Span) -> Block {
    Block {
        stmts,
        tail: None,
        span,
    }
}

pub(crate) fn branch(cond: Expr, then: Block, els: Option<Block>, span: Span) -> Stmt {
    Stmt::If {
        cond,
        let_pattern: None,
        then,
        els: els.map(|els| Box::new(Stmt::BlockStmt(els))),
        span,
    }
}

/// A value that only initializes a slot every path overwrites.
pub(crate) fn placeholder(ty: &Type, span: Span) -> Option<Expr> {
    match ty {
        Type::Int => Some(int(0, span)),
        Type::Bool => Some(boolean(false, span)),
        Type::Str => Some(text("", span)),
        Type::Float => Some(Expr::new(E::Literal(Literal::Float(0.0)), span)),
        _ => None,
    }
}
