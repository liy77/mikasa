//! Standalone native filesystem access for the bounded `fs` API.
use crate::native::Target;
use crate::native_contract::{
    NATIVE_FS_HOST_WINDOWS, NATIVE_FS_LIST, NATIVE_FS_NAMES_GET, NATIVE_FS_NAMES_LEN,
    NATIVE_FS_READ, NATIVE_FS_STATUS, NATIVE_FS_WRITE, NATIVE_TEXT_FROM_BYTES,
};
use mikasa_syntax::{
    expr::{Expr, ExprKind, Stmt},
    program::{parse_program, ImportKind, Item, Program},
};
use std::collections::HashSet;

const SOURCE: &str = include_str!("../../../../std/fs_native.mika");
const EXPORTS: [&str; 4] = [
    "join_path",
    "read_text_bounded",
    "list_sorted",
    "write_text_atomic",
];

fn is_fs(item: &Item) -> bool {
    matches!(item, Item::Import { path, kind, .. }
        if !matches!(kind, ImportKind::File) && path.trim_matches(['\'', '"']) == "fs")
}

pub(super) fn link(program: &mut Program, locked: bool, target: Target) -> Result<bool, String> {
    let imports: Vec<_> = program.items.iter().filter(|item| is_fs(item)).collect();
    if imports.is_empty() {
        return Ok(false);
    }
    if locked {
        return Err("fs bundled source is not supported by native source locks".into());
    }
    let mut selected = HashSet::new();
    for item in imports {
        let Item::Import {
            kind: ImportKind::Items(names),
            ..
        } = item
        else {
            return Err("fs host library requires named imports in direct native".into());
        };
        for name in names {
            if !EXPORTS.contains(&name.as_str()) {
                return Err(format!(
                    "fs host library: direct native does not support `{name}`"
                ));
            }
            selected.insert(name.clone());
        }
    }
    if selected.is_empty() {
        return Err("fs host library requires named imports in direct native".into());
    }
    for item in &program.items {
        if let Item::Function { name, .. } = item {
            if selected.contains(name) || name.starts_with("fs_") {
                return Err(format!("fs host library: cannot shadow import `{name}`"));
            }
        }
    }
    let mut source = parse_program(SOURCE);
    if !source.errors.is_empty() {
        return Err(format!(
            "invalid bundled fs native source: {:?}",
            source.errors
        ));
    }
    seal_call(&mut source, "fs_host_windows", NATIVE_FS_HOST_WINDOWS, &[])?;
    seal_call(&mut source, "fs_native_status", NATIVE_FS_STATUS, &[])?;
    seal_call(
        &mut source,
        "fs_native_read",
        NATIVE_FS_READ,
        &["path", "max"],
    )?;
    seal_call(
        &mut source,
        "fs_native_list",
        NATIVE_FS_LIST,
        &["path", "max"],
    )?;
    seal_call(
        &mut source,
        "fs_native_write",
        NATIVE_FS_WRITE,
        &["path", "text"],
    )?;
    seal_call(
        &mut source,
        "fs_native_names_len",
        NATIVE_FS_NAMES_LEN,
        &["names"],
    )?;
    seal_call(
        &mut source,
        "fs_native_names_get",
        NATIVE_FS_NAMES_GET,
        &["names", "index"],
    )?;
    seal_text(&mut source)?;
    if target == Target::WindowsX64 {
        set_host_windows(&mut source)?;
    }
    program.items.retain(|item| !is_fs(item));
    program.items.extend(source.items);
    if selected.contains("list_sorted") {
        rewrite_lists(program)?;
    }
    Ok(true)
}

fn set_host_windows(source: &mut Program) -> Result<(), String> {
    let item = source
        .items
        .iter_mut()
        .find(|item| matches!(item, Item::Function { name, .. } if name == "fs_host_windows"))
        .ok_or("invalid trusted fs host binding")?;
    let Item::Function { body, .. } = item else {
        unreachable!()
    };
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = body.stmts.last_mut()
    else {
        return Err("invalid trusted fs host binding".into());
    };
    value.kind = ExprKind::Literal(mikasa_syntax::expr::Literal::Int(1));
    Ok(())
}

fn seal_text(source: &mut Program) -> Result<(), String> {
    let item = source
        .items
        .iter_mut()
        .find(|item| matches!(item, Item::Function { name, .. } if name == "fs_native_text"))
        .ok_or("invalid trusted fs text binding")?;
    let Item::Function { body, .. } = item else {
        unreachable!()
    };
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = body.stmts.last_mut()
    else {
        return Err("invalid trusted fs text binding".into());
    };
    let at = value.span;
    value.kind = ExprKind::Call {
        callee: Box::new(Expr::new(ExprKind::Ident("Ok".into()), at)),
        args: vec![Expr::new(
            ExprKind::Call {
                callee: Box::new(Expr::new(
                    ExprKind::Ident(NATIVE_TEXT_FROM_BYTES.into()),
                    at,
                )),
                args: vec![Expr::new(ExprKind::Ident("input".into()), at)],
                turbofish: None,
            },
            at,
        )],
        turbofish: None,
    };
    Ok(())
}

fn seal_call(
    source: &mut Program,
    export: &str,
    intrinsic: &str,
    parameters: &[&str],
) -> Result<(), String> {
    let item = source
        .items
        .iter_mut()
        .find(|item| matches!(item, Item::Function { name, .. } if name == export))
        .ok_or_else(|| format!("invalid trusted fs {export} binding"))?;
    let Item::Function { body, .. } = item else {
        unreachable!()
    };
    let Some(Stmt::Return {
        value: Some(value), ..
    }) = body.stmts.last_mut()
    else {
        return Err(format!("invalid trusted fs {export} binding"));
    };
    let at = value.span;
    value.kind = ExprKind::Call {
        callee: Box::new(Expr::new(ExprKind::Ident(intrinsic.into()), at)),
        args: parameters
            .iter()
            .map(|name| Expr::new(ExprKind::Ident((*name).into()), at))
            .collect(),
        turbofish: None,
    };
    Ok(())
}

fn rewrite_lists(program: &mut Program) -> Result<(), String> {
    let mut names = HashSet::new();
    for item in &program.items {
        collect_names(item, &mut names);
    }
    for item in &mut program.items {
        rewrite_item(item, &names);
    }
    Ok(())
}

fn collect_names(item: &Item, names: &mut HashSet<String>) {
    match item {
        Item::Function { body, .. } => collect_block(body, names),
        Item::Stmt(stmt) => collect_stmt(stmt, names),
        _ => {}
    }
}

fn collect_block(block: &mikasa_syntax::expr::Block, names: &mut HashSet<String>) {
    for stmt in &block.stmts {
        collect_stmt(stmt, names);
    }
    if let Some(tail) = &block.tail {
        collect_expr(tail, names);
    }
}

fn collect_stmt(stmt: &Stmt, names: &mut HashSet<String>) {
    match stmt {
        Stmt::Let {
            name,
            value: Some(value),
            ..
        } if unwrap_list(value) => {
            names.insert(name.clone());
            collect_expr(value, names);
        }
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => collect_expr(value, names),
        Stmt::BlockStmt(block) => collect_block(block, names),
        _ => {}
    }
}

fn collect_expr(expr: &Expr, names: &mut HashSet<String>) {
    match &expr.kind {
        ExprKind::Match { scrutinee, arms } => {
            if list_call(scrutinee) {
                for arm in arms {
                    if let mikasa_syntax::expr::Pattern::TupleStruct { name, elems } = &arm.pattern
                    {
                        if name == "Ok" {
                            if let [mikasa_syntax::expr::Pattern::Ident(binding)] = elems.as_slice()
                            {
                                names.insert(binding.clone());
                            }
                        }
                    }
                }
            }
            collect_expr(scrutinee, names);
            for arm in arms {
                collect_expr(&arm.body, names);
            }
        }
        ExprKind::Call { callee, args, .. } => {
            collect_expr(callee, names);
            for arg in args {
                collect_expr(arg, names);
            }
        }
        ExprKind::Block(block) => collect_block(block, names),
        ExprKind::If { cond, then, els } => {
            collect_expr(cond, names);
            collect_expr(then, names);
            if let Some(els) = els {
                collect_expr(els, names);
            }
        }
        ExprKind::Index { base, index }
        | ExprKind::Binary {
            lhs: base,
            rhs: index,
            ..
        } => {
            collect_expr(base, names);
            collect_expr(index, names);
        }
        ExprKind::Member { base, .. } | ExprKind::Unary { expr: base, .. } => {
            collect_expr(base, names)
        }
        _ => {}
    }
}

fn list_call(expr: &Expr) -> bool {
    matches!(&expr.kind, ExprKind::Call { callee, .. }
        if matches!(&callee.kind, ExprKind::Ident(name) if name == "list_sorted"))
}

fn unwrap_list(expr: &Expr) -> bool {
    matches!(&expr.kind, ExprKind::Call { callee, args, .. }
        if args.is_empty()
            && matches!(&callee.kind, ExprKind::Member { base, field, optional: false }
                if field == "unwrap" && list_call(base)))
}

fn rewrite_item(item: &mut Item, names: &HashSet<String>) {
    match item {
        Item::Function { body, .. } => rewrite_block(body, names),
        Item::Stmt(stmt) => rewrite_stmt(stmt, names),
        _ => {}
    }
}

fn rewrite_block(block: &mut mikasa_syntax::expr::Block, names: &HashSet<String>) {
    for stmt in &mut block.stmts {
        rewrite_stmt(stmt, names);
    }
    if let Some(tail) = &mut block.tail {
        rewrite_expr(tail, names);
    }
}

fn rewrite_stmt(stmt: &mut Stmt, names: &HashSet<String>) {
    match stmt {
        Stmt::Let {
            value: Some(value), ..
        }
        | Stmt::Expr(value)
        | Stmt::Return {
            value: Some(value), ..
        } => rewrite_expr(value, names),
        Stmt::BlockStmt(block) => rewrite_block(block, names),
        _ => {}
    }
}

fn rewrite_expr(expr: &mut Expr, names: &HashSet<String>) {
    match &mut expr.kind {
        ExprKind::Index { base, index } => {
            rewrite_expr(base, names);
            rewrite_expr(index, names);
            if let ExprKind::Ident(name) = &base.kind {
                if names.contains(name) {
                    let at = expr.span;
                    let base = base.clone();
                    let index = index.clone();
                    expr.kind = ExprKind::Call {
                        callee: Box::new(Expr::new(
                            ExprKind::Ident("fs_native_names_get".into()),
                            at,
                        )),
                        args: vec![*base, *index],
                        turbofish: None,
                    };
                }
            }
        }
        ExprKind::Call { callee, args, .. } => {
            if let ExprKind::Member {
                base,
                field,
                optional: false,
            } = &callee.kind
            {
                if field == "len" && args.is_empty() {
                    if let ExprKind::Ident(name) = &base.kind {
                        if names.contains(name) {
                            let at = expr.span;
                            let base = base.clone();
                            expr.kind = ExprKind::Call {
                                callee: Box::new(Expr::new(
                                    ExprKind::Ident("fs_native_names_len".into()),
                                    at,
                                )),
                                args: vec![*base],
                                turbofish: None,
                            };
                            return;
                        }
                    }
                }
            }
            rewrite_expr(callee, names);
            for arg in args {
                rewrite_expr(arg, names);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            rewrite_expr(scrutinee, names);
            for arm in arms {
                rewrite_expr(&mut arm.body, names);
            }
        }
        ExprKind::Block(block) => rewrite_block(block, names),
        ExprKind::If { cond, then, els } => {
            rewrite_expr(cond, names);
            rewrite_expr(then, names);
            if let Some(els) = els {
                rewrite_expr(els, names);
            }
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            rewrite_expr(lhs, names);
            rewrite_expr(rhs, names);
        }
        ExprKind::Member { base, .. } | ExprKind::Unary { expr: base, .. } => {
            rewrite_expr(base, names)
        }
        _ => {}
    }
}
