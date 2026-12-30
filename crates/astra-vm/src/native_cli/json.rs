//! Standalone typed JSON, using the portable locator and a sealed text slice.
use crate::native_contract::ast_walk;
use crate::native_contract::{NATIVE_TEXT_CUT, NATIVE_TEXT_JOIN_BYTES};
use mikasa_syntax::{
    expr::{Expr, ExprKind, Literal, Pattern, Stmt, StrPart, UnOp},
    program::{parse_program, ImportKind, Item, Program},
};
use std::collections::HashSet;

const PORTABLE: &str = include_str!("../../../../std/portable_json_document.mika");
const WRAPPER: &str = include_str!("../../../../std/json_native.mika");
const EXPORTS: [&str; 10] = [
    "as_float",
    "object_keys",
    "decode",
    "lookup",
    "kind",
    "as_int",
    "as_bool",
    "as_string",
    "array_len",
    "encode",
];
const READERS: [&str; 8] = [
    "as_float",
    "object_keys",
    "kind",
    "as_int",
    "as_bool",
    "as_string",
    "array_len",
    "encode",
];

fn is_json(item: &Item) -> bool {
    matches!(item, Item::Import { path, kind, .. }
        if !matches!(kind, ImportKind::File) && path.trim_matches(['\'', '"']) == "json")
}

pub(super) fn link(program: &mut Program, locked: bool, needed: bool) -> Result<bool, String> {
    let imports: Vec<_> = program.items.iter().filter(|item| is_json(item)).collect();
    if imports.is_empty() && !needed {
        return Ok(false);
    }
    if locked {
        return Err("json bundled source is not supported by native source locks".into());
    }
    let mut selected = HashSet::new();
    for item in imports {
        let Item::Import {
            kind: ImportKind::Items(names),
            ..
        } = item
        else {
            return Err("json host library requires named imports in direct native".into());
        };
        for name in names {
            if !EXPORTS.contains(&name.as_str()) {
                return Err(format!(
                    "json host library: direct native does not support `{name}`"
                ));
            }
            selected.insert(name.clone());
        }
    }
    if selected.is_empty() && !needed {
        return Err("json host library requires named imports in direct native".into());
    }
    let portable_source = PORTABLE.replace(
        "if text.byte_len() > 65536 { return Err(-4) }",
        "if text.byte_len() > 262144 { return Err(-4) }",
    );
    let mut portable = parse_program(&portable_source);
    let source = if selected.contains("as_float") {
        concat!(
            include_str!("../../../../std/json_native.mika"),
            "\n",
            include_str!("../../../../std/json_native_float.mika")
        )
    } else {
        WRAPPER
    };
    let mut wrapper = parse_program(source);
    if !portable.errors.is_empty() || !wrapper.errors.is_empty() {
        return Err("invalid bundled native JSON source".into());
    }
    // Documents may exceed the 64 KiB of the ordinary text operations.
    seal(
        &mut wrapper,
        "json_native_slice",
        NATIVE_TEXT_CUT,
        &["input", "first", "after"],
    )?;
    seal(
        &mut wrapper,
        "json_native_text",
        NATIVE_TEXT_JOIN_BYTES,
        &["input"],
    )?;
    let local: HashSet<_> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function { name, .. } | Item::GenericFunction { name, .. } => Some(name.clone()),
            Item::Struct { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    if let Some(name) = selected.iter().find(|name| local.contains(name.as_str())) {
        return Err(format!("json host library: cannot shadow import `{name}`"));
    }
    if local.contains("JsonDocument") || local.contains("json_lookup_text") {
        return Err("json host library: cannot shadow bundled JSON names".into());
    }
    // Exports nobody imported must not take the names of user functions.
    let hidden: HashSet<String> = EXPORTS
        .iter()
        .filter(|name| local.contains(**name))
        .map(|name| (*name).to_owned())
        .collect();
    let mut probes = false;
    if !hidden.contains("lookup") {
        for item in &mut program.items {
            if let Item::Function { body, .. } = item {
                ast_walk::rewrite_block(body, &mut |expr| {
                    probes |= rewrite_probe(expr);
                    Ok(())
                })?;
            }
        }
    }
    if probes {
        wrapper.items.extend(super::library::json_probes()?);
    }
    program.items.retain(|item| !is_json(item));
    if hidden.is_empty() {
        program.items.append(&mut portable.items);
        program.items.append(&mut wrapper.items);
        rewrite_program(program, &hidden)?;
        return Ok(true);
    }
    rewrite_program(program, &hidden)?;
    for item in &mut wrapper.items {
        if let Item::Function { name, .. } = item {
            if hidden.contains(name) {
                *name = private(name);
            }
        }
    }
    hide(&mut wrapper.items, &hidden)?;
    program.items.append(&mut portable.items);
    program.items.append(&mut wrapper.items);
    Ok(true)
}

fn private(name: &str) -> String {
    format!("<json {name}>")
}

/// Point calls in bundled code at the exports renamed for this program.
pub(super) fn follow(program: &Program, items: &mut [Item]) -> Result<(), String> {
    let hidden: HashSet<String> = EXPORTS
        .iter()
        .filter(|name| {
            let own = private(name);
            program
                .items
                .iter()
                .any(|item| matches!(item, Item::Function { name, .. } if *name == own))
        })
        .map(|name| (*name).to_owned())
        .collect();
    if hidden.is_empty() {
        return Ok(());
    }
    hide(items, &hidden)
}

fn hide(items: &mut [Item], hidden: &HashSet<String>) -> Result<(), String> {
    for item in items {
        if let Item::Function { body, .. } = item {
            ast_walk::rewrite_block(body, &mut |expr| {
                if let ExprKind::Call { callee, .. } = &mut expr.kind {
                    if let ExprKind::Ident(name) = &mut callee.kind {
                        if hidden.contains(name) {
                            *name = private(name);
                        }
                    }
                }
                Ok(())
            })?;
        }
    }
    Ok(())
}

fn seal(
    source: &mut Program,
    export: &str,
    intrinsic: &str,
    parameters: &[&str],
) -> Result<(), String> {
    let err = || format!("invalid trusted json {export} binding");
    let item = source
        .items
        .iter_mut()
        .find(|item| matches!(item, Item::Function { name, .. } if name == export))
        .ok_or_else(err)?;
    let Item::Function { body, .. } = item else {
        unreachable!()
    };
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = body.stmts.last_mut()
    else {
        return Err(err());
    };
    let ExprKind::Call {
        callee,
        args,
        turbofish: None,
    } = &mut value.kind
    else {
        return Err(err());
    };
    if !matches!(&callee.kind, ExprKind::Ident(name) if name == "Ok") {
        return Err(err());
    }
    let [placeholder] = args.as_mut_slice() else {
        return Err(err());
    };
    if !matches!(&placeholder.kind, ExprKind::Literal(Literal::Str(t))
        if matches!(t.parts.as_slice(), [StrPart::Lit(s)] if s.is_empty()) || t.parts.is_empty())
    {
        return Err(err());
    }
    let at = placeholder.span;
    let name = |ident: &str| Expr::new(ExprKind::Ident(ident.to_owned()), at);
    *placeholder = Expr::new(
        ExprKind::Call {
            callee: Box::new(name(intrinsic)),
            args: parameters.iter().map(|param| name(param)).collect(),
            turbofish: None,
        },
        at,
    );
    Ok(())
}

#[derive(Default)]
struct Rewrites {
    next: usize,
    keys: HashSet<String>,
    /// Export names that belong to the program here.
    hidden: HashSet<String>,
}

impl Rewrites {
    fn is_keys(&self, expr: &Expr) -> bool {
        matches!(&expr.kind, ExprKind::Ident(name) if self.keys.contains(name))
            || unwrap_base(expr).is_some_and(|inner| self.calls(inner, "object_keys"))
    }

    fn calls(&self, expr: &Expr, name: &str) -> bool {
        !self.hidden.contains(name) && is_call(expr, name)
    }

    fn lookup_args(&self, expr: &Expr) -> Option<(Expr, Expr)> {
        if self.hidden.contains("lookup") {
            return None;
        }
        lookup_args(expr)
    }

    fn lower_read(&self, expr: &mut Expr) {
        let at = expr.span;
        let call = |name: &str, args| ExprKind::Call {
            callee: Box::new(Expr::new(ExprKind::Ident(name.into()), at)),
            args,
            turbofish: None,
        };
        match &expr.kind {
            ExprKind::Index { base, index } if self.is_keys(base) => {
                expr.kind = call(
                    "json_native_key_at",
                    vec![(**base).clone(), (**index).clone()],
                );
            }
            ExprKind::Call { callee, args, .. } if args.is_empty() => {
                if let ExprKind::Member {
                    base,
                    field,
                    optional: false,
                } = &callee.kind
                {
                    if field == "len" && self.is_keys(base) {
                        expr.kind = call("json_native_key_count", vec![(**base).clone()]);
                    }
                }
            }
            _ => {}
        }
    }
}

fn rewrite_program(program: &mut Program, hidden: &HashSet<String>) -> Result<(), String> {
    let mut next = Rewrites {
        hidden: hidden.clone(),
        ..Rewrites::default()
    };
    for item in &mut program.items {
        if let Item::Function { body, .. } = item {
            rewrite_block(body, &mut next)?;
        }
    }
    if !hidden.contains("lookup") && program.items.iter().any(contains_lookup) {
        return Err("native json lookup must be matched or unwrapped".into());
    }
    Ok(())
}

fn contains_lookup(item: &Item) -> bool {
    let Item::Function { body, name, .. } = item else {
        return false;
    };
    name != "json_lookup_text" && block_has_lookup(body)
}

fn block_has_lookup(block: &mikasa_syntax::expr::Block) -> bool {
    block.stmts.iter().any(stmt_has_lookup)
        || block
            .tail
            .as_ref()
            .is_some_and(|tail| expr_has_lookup(tail))
}

fn stmt_has_lookup(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => expr_has_lookup(value),
        Stmt::If {
            cond, then, els, ..
        } => {
            expr_has_lookup(cond)
                || block_has_lookup(then)
                || els.as_ref().is_some_and(|els| stmt_has_lookup(els))
        }
        Stmt::While { cond, body, .. } => expr_has_lookup(cond) || block_has_lookup(body),
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            block_has_lookup(body)
        }
        Stmt::For { iter, body, .. } => expr_has_lookup(iter) || block_has_lookup(body),
        _ => false,
    }
}

fn expr_has_lookup(expr: &Expr) -> bool {
    if is_call(expr, "lookup") {
        return true;
    }
    match &expr.kind {
        ExprKind::Call { callee, args, .. } => {
            expr_has_lookup(callee) || args.iter().any(expr_has_lookup)
        }
        ExprKind::Match { scrutinee, arms } => {
            expr_has_lookup(scrutinee) || arms.iter().any(|arm| expr_has_lookup(&arm.body))
        }
        ExprKind::Member { base, .. }
        | ExprKind::Unary { expr: base, .. }
        | ExprKind::Try { expr: base } => expr_has_lookup(base),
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
        } => expr_has_lookup(lhs) || expr_has_lookup(rhs),
        ExprKind::If { cond, then, els } => {
            expr_has_lookup(cond)
                || expr_has_lookup(then)
                || els.as_ref().is_some_and(|els| expr_has_lookup(els))
        }
        ExprKind::Array(items) | ExprKind::Tuple(items) => items.iter().any(expr_has_lookup),
        ExprKind::Index { base, index } => expr_has_lookup(base) || expr_has_lookup(index),
        ExprKind::Block(block) => block_has_lookup(block),
        ExprKind::Literal(Literal::Str(text)) => text.parts.iter().any(|part| match part {
            StrPart::Expr(inner) => expr_has_lookup(inner),
            _ => false,
        }),
        _ => false,
    }
}

fn rewrite_block(
    block: &mut mikasa_syntax::expr::Block,
    next: &mut Rewrites,
) -> Result<(), String> {
    let outer = next.keys.clone();
    let mut stmts = Vec::new();
    for mut stmt in std::mem::take(&mut block.stmts) {
        rewrite_stmt(&mut stmt, next, &mut stmts)?;
        if let Stmt::Let { name, value, .. } = &stmt {
            if value.as_ref().is_some_and(|v| next.is_keys(v)) {
                next.keys.insert(name.clone());
            } else {
                next.keys.remove(name);
            }
        }
        stmts.push(stmt);
    }
    block.stmts = stmts;
    if let Some(tail) = &mut block.tail {
        let mut prefix = Vec::new();
        rewrite_expr(tail, next, &mut prefix)?;
        if !prefix.is_empty() {
            block.stmts.extend(prefix);
        }
    }
    next.keys = outer;
    Ok(())
}

fn rewrite_stmt(
    stmt: &mut Stmt,
    next: &mut Rewrites,
    prefix: &mut Vec<Stmt>,
) -> Result<(), String> {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => rewrite_expr(value, next, prefix)?,
        Stmt::If {
            cond, then, els, ..
        } => {
            rewrite_expr(cond, next, prefix)?;
            rewrite_block(then, next)?;
            if let Some(els) = els {
                rewrite_stmt(els, next, prefix)?;
            }
        }
        Stmt::While { cond, body, .. } => {
            rewrite_expr(cond, next, prefix)?;
            rewrite_block(body, next)?;
        }
        Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
            rewrite_block(body, next)?;
        }
        Stmt::For { iter, body, .. } => {
            rewrite_expr(iter, next, prefix)?;
            rewrite_block(body, next)?;
        }
        _ => {}
    }
    Ok(())
}

fn rewrite_expr(
    expr: &mut Expr,
    next: &mut Rewrites,
    prefix: &mut Vec<Stmt>,
) -> Result<(), String> {
    match &mut expr.kind {
        ExprKind::Call { callee, args, .. } => {
            rewrite_expr(callee, next, prefix)?;
            for arg in args.iter_mut() {
                rewrite_expr(arg, next, prefix)?;
            }
            if !ast_walk::callee(expr).is_some_and(|name| next.hidden.contains(name)) {
                strip_document_ref(expr);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            rewrite_expr(scrutinee, next, prefix)?;
            if let Some(mut rewritten) = rewrite_lookup_match(scrutinee, arms, next)? {
                rewrite_expr(&mut rewritten, next, prefix)?;
                *expr = rewritten;
                return Ok(());
            }
            let keys = next.calls(scrutinee, "object_keys");
            for arm in arms {
                let outer = next.keys.clone();
                if let Pattern::TupleStruct { name, elems } = &arm.pattern {
                    if let [Pattern::Ident(id)] = elems.as_slice() {
                        next.keys.remove(id);
                        if keys && name == "Ok" {
                            next.keys.insert(id.clone());
                        }
                    }
                }
                rewrite_expr(&mut arm.body, next, prefix)?;
                next.keys = outer;
            }
        }
        ExprKind::Member { base, .. }
        | ExprKind::Unary { expr: base, .. }
        | ExprKind::Try { expr: base } => {
            rewrite_expr(base, next, prefix)?;
        }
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
            rewrite_expr(lhs, next, prefix)?;
            rewrite_expr(rhs, next, prefix)?;
        }
        ExprKind::If { cond, then, els } => {
            rewrite_expr(cond, next, prefix)?;
            rewrite_expr(then, next, prefix)?;
            if let Some(els) = els {
                rewrite_expr(els, next, prefix)?;
            }
        }
        ExprKind::Array(items) | ExprKind::Tuple(items) => {
            for item in items {
                rewrite_expr(item, next, prefix)?;
            }
        }
        ExprKind::Index { base, index } => {
            rewrite_expr(base, next, prefix)?;
            rewrite_expr(index, next, prefix)?;
        }
        ExprKind::Block(block) => rewrite_block(block, next)?,
        ExprKind::Literal(Literal::Str(text)) => {
            for part in &mut text.parts {
                if let StrPart::Expr(inner) = part {
                    rewrite_expr(inner, next, prefix)?;
                }
            }
        }
        _ => {}
    }
    next.lower_read(expr);
    if let Some(document) = rewrite_lookup_unwrap(expr, next, prefix)? {
        *expr = document;
    }
    Ok(())
}

fn is_call(expr: &Expr, name: &str) -> bool {
    matches!(&expr.kind, ExprKind::Call { callee, turbofish: None, .. }
        if matches!(&callee.kind, ExprKind::Ident(found) if found == name))
}

fn strip_document_ref(expr: &mut Expr) {
    let ExprKind::Call { callee, args, .. } = &mut expr.kind else {
        return;
    };
    let ExprKind::Ident(name) = &callee.kind else {
        return;
    };
    if !(READERS.contains(&name.as_str()) || name == "lookup" || name == "json_lookup_text") {
        return;
    }
    if let Some(first) = args.first_mut() {
        if let ExprKind::Unary {
            op: UnOp::Ref,
            expr: inner,
        } = &first.kind
        {
            *first = (**inner).clone();
        }
    }
}

fn lookup_args(expr: &Expr) -> Option<(Expr, Expr)> {
    let ExprKind::Call {
        callee,
        args,
        turbofish: None,
    } = &expr.kind
    else {
        return None;
    };
    if !matches!(&callee.kind, ExprKind::Ident(name) if name == "lookup") || args.len() != 2 {
        return None;
    }
    let mut doc = args[0].clone();
    if let ExprKind::Unary {
        op: UnOp::Ref,
        expr: inner,
    } = &doc.kind
    {
        doc = (**inner).clone();
    }
    Some((doc, args[1].clone()))
}

/// `lookup(..).is_ok()`, `.is_err()` and `lookup(..).unwrap().is_some()` or `.is_none()`.
fn rewrite_probe(expr: &mut Expr) -> bool {
    use crate::native_contract::ast_walk::{call, method};
    let ExprKind::Call {
        callee,
        args,
        turbofish: None,
    } = &expr.kind
    else {
        return false;
    };
    let ExprKind::Member {
        base,
        field,
        optional: false,
    } = &callee.kind
    else {
        return false;
    };
    if !args.is_empty() {
        return false;
    }
    let at = expr.span;
    match field.as_str() {
        "is_ok" | "is_err" => {
            let Some((doc, pointer)) = lookup_args(base) else {
                return false;
            };
            *expr = method(
                call("json_lookup_text", vec![doc, pointer], at),
                field,
                vec![],
                at,
            );
            false
        }
        "is_some" | "is_none" => {
            let Some((doc, pointer)) = unwrap_base(base).and_then(lookup_args) else {
                return false;
            };
            let probe = if field == "is_some" {
                "__mk_json_found"
            } else {
                "__mk_json_missing"
            };
            *expr = call(probe, vec![doc, pointer], at);
            true
        }
        _ => false,
    }
}

fn unwrap_base(expr: &Expr) -> Option<&Expr> {
    let ExprKind::Call {
        callee,
        args,
        turbofish: None,
    } = &expr.kind
    else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    let ExprKind::Member {
        base,
        field,
        optional: false,
    } = &callee.kind
    else {
        return None;
    };
    (field == "unwrap").then_some(base.as_ref())
}

fn rewrite_lookup_unwrap(
    expr: &Expr,
    next: &mut Rewrites,
    prefix: &mut Vec<Stmt>,
) -> Result<Option<Expr>, String> {
    let Some(inner) = unwrap_base(expr) else {
        return Ok(None);
    };
    let Some(result) = unwrap_base(inner) else {
        return Ok(None);
    };
    let Some((doc, pointer)) = next.lookup_args(result) else {
        return Ok(None);
    };
    next.next += 1;
    let slot = format!("__json_lookup_{}", next.next);
    let at = expr.span;
    let ident = |name: &str| Expr::new(ExprKind::Ident(name.into()), at);
    let call = Expr::new(
        ExprKind::Call {
            callee: Box::new(ident("json_lookup_text")),
            args: vec![doc, pointer],
            turbofish: None,
        },
        at,
    );
    let unwrapped = Expr::new(
        ExprKind::Call {
            callee: Box::new(Expr::new(
                ExprKind::Member {
                    base: Box::new(call),
                    field: "unwrap".into(),
                    optional: false,
                },
                at,
            )),
            args: vec![],
            turbofish: None,
        },
        at,
    );
    prefix.push(Stmt::Let {
        name: slot.clone(),
        ty: None,
        value: Some(unwrapped),
        mutable: false,
        span: at,
    });
    let empty = Expr::new(
        ExprKind::Binary {
            op: mikasa_syntax::expr::BinOp::Eq,
            lhs: Box::new(ident(&slot)),
            rhs: Box::new(Expr::new(
                ExprKind::Literal(Literal::Str(mikasa_syntax::expr::StrTemplate {
                    parts: vec![StrPart::Lit(String::new())],
                })),
                at,
            )),
        },
        at,
    );
    prefix.push(Stmt::If {
        cond: empty,
        let_pattern: None,
        then: mikasa_syntax::expr::Block {
            stmts: vec![
                Stmt::Expr(Expr::new(
                    ExprKind::Call {
                        callee: Box::new(ident("eprintln")),
                        args: vec![Expr::new(
                            ExprKind::Literal(Literal::Str(mikasa_syntax::expr::StrTemplate {
                                parts: vec![StrPart::Lit("json: missing value".into())],
                            })),
                            at,
                        )],
                        turbofish: None,
                    },
                    at,
                )),
                Stmt::Expr(Expr::new(
                    ExprKind::Binary {
                        op: mikasa_syntax::expr::BinOp::Div,
                        lhs: Box::new(Expr::new(ExprKind::Literal(Literal::Int(1)), at)),
                        rhs: Box::new(Expr::new(ExprKind::Literal(Literal::Int(0)), at)),
                    },
                    at,
                )),
            ],
            tail: None,
            span: at,
        },
        els: None,
        span: at,
    });
    Ok(Some(Expr::new(
        ExprKind::StructLit {
            name: "JsonDocument".into(),
            fields: vec![("text".into(), ident(&slot))],
            spread: None,
        },
        at,
    )))
}

fn rewrite_lookup_match(
    scrutinee: &Expr,
    arms: &[mikasa_syntax::expr::MatchArm],
    next: &mut Rewrites,
) -> Result<Option<Expr>, String> {
    let Some((doc, pointer)) = next.lookup_args(scrutinee) else {
        return Ok(None);
    };
    let mut some = None;
    let mut none = None;
    let mut err = None;
    for arm in arms {
        if arm.guard.is_some() {
            return Err("native json lookup match must be unguarded".into());
        }
        match &arm.pattern {
            Pattern::TupleStruct { name, elems } if name == "Ok" && elems.len() == 1 => {
                match &elems[0] {
                    Pattern::TupleStruct { name, elems } if name == "Some" && elems.len() == 1 => {
                        some = Some((elems[0].clone(), arm.body.clone()));
                    }
                    Pattern::Ident(name) if name == "None" => {
                        none = Some(arm.body.clone());
                    }
                    Pattern::TupleStruct { name, elems } if name == "None" && elems.is_empty() => {
                        none = Some(arm.body.clone());
                    }
                    _ => {
                        return Err(
                            "native json lookup match needs Ok(Some), Ok(None), and Err".into()
                        )
                    }
                }
            }
            Pattern::TupleStruct { name, elems } if name == "Err" && elems.len() == 1 => {
                err = Some((elems[0].clone(), arm.body.clone()));
            }
            _ => return Err("native json lookup match needs Ok(Some), Ok(None), and Err".into()),
        }
    }
    let (Some((binding, some_body)), Some(none_body), Some((err_binding, err_body))) =
        (some, none, err)
    else {
        return Err("native json lookup match needs Ok(Some), Ok(None), and Err".into());
    };
    next.next += 1;
    let slot = format!("__json_lookup_{}", next.next);
    let at = scrutinee.span;
    let ident = |name: &str| Expr::new(ExprKind::Ident(name.into()), at);
    let empty = Expr::new(
        ExprKind::Binary {
            op: mikasa_syntax::expr::BinOp::Eq,
            lhs: Box::new(ident(&slot)),
            rhs: Box::new(Expr::new(
                ExprKind::Literal(Literal::Str(mikasa_syntax::expr::StrTemplate {
                    parts: vec![StrPart::Lit(String::new())],
                })),
                at,
            )),
        },
        at,
    );
    let mut some_stmts = Vec::new();
    if let Pattern::Ident(name) = binding {
        some_stmts.push(Stmt::Let {
            name,
            ty: None,
            value: Some(Expr::new(
                ExprKind::StructLit {
                    name: "JsonDocument".into(),
                    fields: vec![("text".into(), ident(&slot))],
                    spread: None,
                },
                at,
            )),
            mutable: false,
            span: at,
        });
    }
    some_stmts.push(Stmt::Expr(some_body));
    let ok_body = Expr::new(
        ExprKind::Block(mikasa_syntax::expr::Block {
            stmts: vec![Stmt::If {
                cond: empty,
                let_pattern: None,
                then: mikasa_syntax::expr::Block {
                    stmts: vec![Stmt::Expr(none_body)],
                    tail: None,
                    span: at,
                },
                els: Some(Box::new(Stmt::BlockStmt(mikasa_syntax::expr::Block {
                    stmts: some_stmts,
                    tail: None,
                    span: at,
                }))),
                span: at,
            }],
            tail: None,
            span: at,
        }),
        at,
    );
    let ok_pattern = Pattern::TupleStruct {
        name: "Ok".into(),
        elems: vec![Pattern::Ident(slot)],
    };
    let err_pattern = Pattern::TupleStruct {
        name: "Err".into(),
        elems: vec![err_binding],
    };
    Ok(Some(Expr::new(
        ExprKind::Match {
            scrutinee: Box::new(Expr::new(
                ExprKind::Call {
                    callee: Box::new(ident("json_lookup_text")),
                    args: vec![doc, pointer],
                    turbofish: None,
                },
                at,
            )),
            arms: vec![
                mikasa_syntax::expr::MatchArm {
                    pattern: ok_pattern,
                    guard: None,
                    body: ok_body,
                    span: at,
                },
                mikasa_syntax::expr::MatchArm {
                    pattern: err_pattern,
                    guard: None,
                    body: err_body,
                    span: at,
                },
            ],
        },
        at,
    )))
}
