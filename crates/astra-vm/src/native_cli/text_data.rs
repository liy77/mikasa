//! Resolve the exact standalone native text_data source surface.
//! Never replace a reserved import with a same-named project definition.
use crate::native_contract::{NATIVE_TEXT_FROM_BYTES, NATIVE_TEXT_SLICE};
use mikasa_syntax::{
    expr::{Expr, ExprKind, Literal, Stmt, StrPart},
    program::{parse_program, ImportKind, Item, Program},
};
use std::collections::HashSet;

const SOURCE: &str = include_str!("../../../../std/text_data_native.mika");
const EXPORTS: [&str; 5] = [
    "scalar_count",
    "utf8_to_bytes",
    "stable_unique_ints",
    "scalar_slice",
    "utf8_from_bytes",
];

// Buffer decoding shares the UTF-8 validation without the text_data item cap.
const BUFFER_DECODE: &str = "__mika_buffer_utf8";

fn bundled_source() -> String {
    let start = SOURCE
        .find("func Result<str,str> utf8_from_bytes")
        .expect("bundled utf8_from_bytes");
    let decoder = SOURCE[start..]
        .replacen("utf8_from_bytes", BUFFER_DECODE, 1)
        .replacen(
            "if size > 65536 { return Err(\"text_data: byte vector exceeds 65536 items\") }",
            "",
            1,
        );
    format!("{SOURCE}\n{decoder}")
}

fn is_text_data(item: &Item) -> bool {
    matches!(item, Item::Import { path, kind, .. }
        if !matches!(kind, ImportKind::File) && path.trim_matches(['\'', '"']) == "text_data")
}

/// The JIT reads Buffer text straight from the byte bank.
#[cfg(feature = "jit")]
pub(crate) fn link_jit_buffer(program: &mut Program) {
    let before = program.items.len();
    program.items.retain(|item| {
        !(is_text_data(item)
            && matches!(item, Item::Import { kind: ImportKind::Items(names), .. }
                if names.len() == 1 && names[0] == BUFFER_DECODE))
    });
    if program.items.len() == before {
        return;
    }
    let direct = parse_program(
        "func str __mika_buffer_decode(start: int, size: int) {\n    return native_buffer_utf8(start,size)\n}\n",
    );
    let Some(Item::Function { body: next, .. }) = direct.items.into_iter().next() else {
        unreachable!("bundled Buffer decoder")
    };
    for item in &mut program.items {
        if let Item::Function { name, body, .. } = item {
            if name == "__mika_buffer_decode" {
                *body = next;
                break;
            }
        }
    }
}

pub(super) fn link(program: &mut Program, locked: bool) -> Result<bool, String> {
    let imports: Vec<_> = program
        .items
        .iter()
        .filter(|item| is_text_data(item))
        .collect();
    if imports.is_empty() {
        return Ok(false);
    }
    if locked {
        return Err("text_data bundled source is not supported by native source locks".into());
    }
    let mut selected = HashSet::new();
    for item in imports {
        let Item::Import {
            kind: ImportKind::Items(names),
            ..
        } = item
        else {
            return Err("text_data host library requires named imports in direct native".into());
        };
        for name in names {
            if !EXPORTS.contains(&name.as_str()) && name != BUFFER_DECODE {
                return Err(format!(
                    "text_data host library: direct native does not support `{name}`"
                ));
            }
            selected.insert(name.clone());
        }
    }
    if selected.is_empty() {
        return Err("text_data host library requires named imports in direct native".into());
    }
    for item in &program.items {
        if let Item::Function { name, .. } = item {
            if selected.contains(name) {
                return Err(format!(
                    "text_data host library: cannot shadow import `{name}`"
                ));
            }
        }
    }
    let mut source = parse_program(&bundled_source());
    if !source.errors.is_empty() {
        return Err(format!(
            "invalid bundled text_data native source: {:?}",
            source.errors
        ));
    }
    let slice = selected.contains("scalar_slice");
    let decode = selected.contains("utf8_from_bytes");
    let buffer = selected.contains(BUFFER_DECODE);
    if buffer {
        seal(
            &mut source,
            BUFFER_DECODE,
            NATIVE_TEXT_FROM_BYTES,
            &["input"],
        )?;
    }
    if slice {
        seal(
            &mut source,
            "scalar_slice",
            NATIVE_TEXT_SLICE,
            &["input", "first", "after"],
        )?;
    }
    if decode {
        seal(
            &mut source,
            "utf8_from_bytes",
            NATIVE_TEXT_FROM_BYTES,
            &["input"],
        )?;
    }
    program.items.retain(|item| !is_text_data(item));
    program.items.extend(
        source
            .items
            .into_iter()
            .filter(|item| matches!(item, Item::Function { name, .. } if selected.contains(name))),
    );
    Ok(slice || decode || buffer)
}

fn seal(
    source: &mut Program,
    export: &str,
    intrinsic: &str,
    parameters: &[&str],
) -> Result<(), String> {
    let err = || format!("invalid trusted text_data {export} binding");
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
