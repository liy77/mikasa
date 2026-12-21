//! Standalone CSV, using the same bounded source parser as the
//! portable byte-table API and materializing its validated output as text.
mod table;

use crate::native_contract::NATIVE_CSV_FROM_BYTES;
use mikasa_syntax::{
    expr::{Expr, ExprKind, Literal, Stmt, StrPart},
    program::{parse_program, ImportKind, Item, Program},
};
use std::collections::HashSet;

const PORTABLE: &str = include_str!("../../../../std/portable_csv_table.mika");
const WRAPPER: &str = include_str!("../../../../std/csv_text_native.mika");

fn is_csv(item: &Item) -> bool {
    matches!(item, Item::Import { path, kind, .. }
        if !matches!(kind, ImportKind::File) && path.trim_matches(['\'', '"']) == "csv_text")
}

pub(super) fn link(program: &mut Program, locked: bool) -> Result<bool, String> {
    let imports: Vec<_> = program.items.iter().filter(|item| is_csv(item)).collect();
    if imports.is_empty() {
        return Ok(false);
    }
    if locked {
        return Err("csv_text bundled source is not supported by native source locks".into());
    }
    let mut selected = HashSet::new();
    for item in imports {
        let Item::Import {
            kind: ImportKind::Items(names),
            ..
        } = item
        else {
            return Err("csv_text host library requires named imports in standalone native".into());
        };
        if names.is_empty() {
            return Err("csv_text host library requires named imports".into());
        }
        for name in names {
            if !matches!(name.as_str(), "normalize" | "parse" | "stringify") {
                return Err(format!("csv_text host library: unsupported export {name}"));
            }
            selected.insert(name.clone());
        }
    }
    let mut portable = parse_program(PORTABLE);
    let mut wrapper = parse_program(WRAPPER);
    if !selected.contains("normalize") {
        wrapper
            .items
            .retain(|item| !matches!(item, Item::Function { name, .. } if name == "normalize"));
    }
    if !portable.errors.is_empty() || !wrapper.errors.is_empty() {
        return Err("invalid bundled native CSV source".into());
    }
    portable.items.retain(|item| matches!(item, Item::Function { name, .. } if matches!(
        name.as_str(), "portable_csv_parse_table" | "portable_csv_validate_table" | "portable_csv_stringify_table" | "portable_csv_find_mark" | "portable_csv_table_cell" | "portable_csv_frame_len" | "portable_csv_set_table_cell"
    )));
    let local_names: HashSet<_> = program
        .items
        .iter()
        .filter_map(|item| {
            if let Item::Function { name, .. } | Item::GenericFunction { name, .. } = item {
                Some(name.as_str())
            } else {
                None
            }
        })
        .collect();
    if let Some(name) = selected
        .iter()
        .find(|name| local_names.contains(name.as_str()))
    {
        return Err(format!(
            "csv_text host library: cannot shadow import {name}"
        ));
    }
    if let Some(name) = portable
        .items
        .iter()
        .chain(&wrapper.items)
        .find_map(|item| {
            if let Item::Function { name, .. } | Item::GenericFunction { name, .. } = item {
                local_names.contains(name.as_str()).then_some(name)
            } else {
                None
            }
        })
    {
        return Err(format!("csv_text: cannot shadow bundled function {name}"));
    }
    if selected
        .iter()
        .any(|name| name == "parse" || name == "stringify")
    {
        table::lower(
            program,
            selected.contains("parse"),
            selected.contains("stringify"),
        )?;
    }

    seal(&mut wrapper, "native_csv_render")?;
    seal(&mut wrapper, "native_csv_cell")?;
    program.items.retain(|item| !is_csv(item));
    program.items.append(&mut portable.items);
    program.items.append(&mut wrapper.items);
    Ok(true)
}

fn seal(wrapper: &mut Program, function: &str) -> Result<(), String> {
    let malformed = || "invalid bundled CSV text conversion binding".to_owned();
    let body = wrapper
        .items
        .iter_mut()
        .find_map(|item| match item {
            Item::Function { name, body, .. } if name == function => Some(body),
            _ => None,
        })
        .ok_or_else(malformed)?;
    let mut replacements = 0;
    seal_block(body, &mut replacements);
    if replacements != 1 {
        return Err(malformed());
    }
    Ok(())
}

fn seal_block(block: &mut mikasa_syntax::expr::Block, replacements: &mut usize) {
    let values = block.stmts.iter_mut().filter_map(|stmt| match stmt {
        Stmt::Return {
            value: Some(value), ..
        }
        | Stmt::Expr(value) => Some(value),
        _ => None,
    });
    for value in values.chain(block.tail.as_deref_mut()) {
        match &mut value.kind {
            ExprKind::Literal(Literal::Str(text)) if matches!(text.parts.as_slice(), [StrPart::Lit(s)] if s == "csv_native_cell_requires_linker") =>
            {
                let at = value.span;
                *value = Expr::new(
                    ExprKind::Call {
                        callee: Box::new(Expr::new(
                            ExprKind::Ident(NATIVE_CSV_FROM_BYTES.into()),
                            at,
                        )),
                        args: vec![Expr::new(ExprKind::Ident("encoded".into()), at)],
                        turbofish: None,
                    },
                    at,
                );
                *replacements += 1;
            }
            ExprKind::Block(block) => seal_block(block, replacements),
            ExprKind::Match { arms, .. } => {
                for arm in arms {
                    if let ExprKind::Block(block) = &mut arm.body.kind {
                        seal_block(block, replacements);
                    }
                }
            }
            ExprKind::Call {
                callee,
                args,
                turbofish: None,
            } if matches!(&callee.kind, ExprKind::Ident(name) if name == "Err") => {
                let [placeholder] = args.as_mut_slice() else {
                    continue;
                };
                if matches!(&placeholder.kind, ExprKind::Literal(Literal::Str(text))
                    if matches!(text.parts.as_slice(), [StrPart::Lit(s)] if s == "csv_native_template_requires_linker"))
                {
                    let at = placeholder.span;
                    let ident = |name: &str| Expr::new(ExprKind::Ident(name.into()), at);
                    **callee = ident("Ok");
                    *placeholder = Expr::new(
                        ExprKind::Call {
                            callee: Box::new(ident(NATIVE_CSV_FROM_BYTES)),
                            args: vec![ident("encoded")],
                            turbofish: None,
                        },
                        at,
                    );
                    *replacements += 1;
                }
            }
            _ => {}
        }
    }
}
