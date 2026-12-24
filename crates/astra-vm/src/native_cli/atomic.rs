//! Seal the supported process-global atomic bank operations for AOT only.
use crate::native_ir::Scalar;
use crate::rust_only_concurrency::NativeAtomicOp;
use mikasa_syntax::{
    expr::{Expr, ExprKind, Stmt},
    program::{parse_program, ImportKind, Item, Program},
};
use std::collections::HashSet;

fn is_atomic(item: &Item) -> bool {
    matches!(item, Item::Import {path, kind, ..}
        if !matches!(kind, ImportKind::File) && path.trim_matches(['\'', '"']) == "atomic")
}

pub(super) fn link(program: &mut Program, locked: bool) -> Result<bool, String> {
    let mut selected = HashSet::new();
    let mut seen = false;
    for item in &program.items {
        if !is_atomic(item) {
            continue;
        }
        seen = true;
        let Item::Import { kind, .. } = item else {
            unreachable!()
        };
        if !NativeAtomicOp::supported_import(kind) {
            return Err(crate::rust_only_concurrency::diagnostic("atomic"));
        }
        let ImportKind::Items(names) = kind else {
            unreachable!()
        };
        selected.extend(names.iter().cloned());
    }
    if !seen {
        return Ok(false);
    }
    if locked {
        return Err(
            "atomic bundled native operations are not supported by native source locks".into(),
        );
    }
    for item in &program.items {
        if let Item::Function { name, .. } = item {
            if selected.contains(name) {
                return Err(format!("atomic: cannot shadow import `{name}`"));
            }
        }
    }
    program.items.retain(|item| !is_atomic(item));
    // Deterministic order independent of import order and randomized hashes.
    for op in NativeAtomicOp::ALL {
        if !selected.contains(op.export()) {
            continue;
        }
        let result = match op.signature().1 {
            Scalar::Int => "int",
            Scalar::Bool => "bool",
            Scalar::Unit => "void",
            _ => unreachable!(),
        };
        let parameters = op
            .params()
            .iter()
            .map(|p| format!("{p}: int"))
            .collect::<Vec<_>>()
            .join(", ");
        let mut wrapper =
            parse_program(&format!("func {result} {}({parameters}) {{}}", op.export()));
        if !wrapper.errors.is_empty() || wrapper.items.len() != 1 {
            return Err(format!(
                "invalid trusted atomic binding for {}",
                op.export()
            ));
        }
        let Item::Function {
            name, params, body, ..
        } = &mut wrapper.items[0]
        else {
            return Err("invalid trusted atomic function".into());
        };
        if name != op.export()
            || params
                .iter()
                .map(|p| p.name.as_str())
                .ne(op.params().iter().copied())
        {
            return Err("invalid trusted atomic function signature".into());
        }
        let at = body.span;
        let ident = |name: &str| Expr::new(ExprKind::Ident(name.to_owned()), at);
        body.stmts.push(Stmt::Return {
            value: Some(Expr::new(
                ExprKind::Call {
                    callee: Box::new(ident(op.private())),
                    args: op.params().iter().map(|name| ident(name)).collect(),
                    turbofish: None,
                },
                at,
            )),
            span: at,
        });
        program.items.append(&mut wrapper.items);
    }
    Ok(true)
}
