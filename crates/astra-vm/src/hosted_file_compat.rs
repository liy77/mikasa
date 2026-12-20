//! Closed ordinary fs spelling for hosted AOT. This is not an ambient fs bridge.
use super::{access, call, ident, int, literal, shape, Profile, Result, E};
use mikasa_syntax::{
    expr::{Expr, Literal, Stmt},
    program,
};
use std::path::Path;

pub(super) fn op(profile: Profile) -> Result<&'static str> {
    match profile {
        Profile::File => Ok("read_text_bounded"),
        Profile::List => Ok("list_sorted"),
        Profile::Write => Ok("write_text_atomic"),
        Profile::Csv => Err(shape()),
    }
}

pub(super) fn logical_leaf(path: &str) -> bool {
    !path.contains(['/', '\\', ':'])
        && !path.chars().any(char::is_control)
        && path.len() <= 255
        && access::valid_component(path.as_ref())
}

pub(super) fn grant(logical: &str, path: &Path) -> Result<()> {
    if !access::valid_absolute(path, false)
        || path.file_name().and_then(|name| name.to_str()) != Some(logical)
    {
        return Err(
            "ordinary hosted fs requires an absolute grant with the exact source filename".into(),
        );
    }
    Ok(())
}

pub(super) fn arm(
    body: &mut Expr,
    profile: Profile,
    success: bool,
    binding: Option<&str>,
) -> Result<()> {
    if let E::Block(block) = &mut body.kind {
        for stmt in &mut block.stmts {
            let Stmt::Expr(expr) = stmt else {
                return Err(shape());
            };
            arm(expr, profile, success, binding)?;
        }
        return block
            .tail
            .as_deref_mut()
            .map_or(Ok(()), |tail| arm(tail, profile, success, binding));
    }
    let E::Call {
        callee,
        args,
        turbofish: None,
    } = &mut body.kind
    else {
        return Err(shape());
    };
    let E::Ident(name) = &callee.kind else {
        return Err(shape());
    };
    let newline = match name.as_str() {
        "print" => 0,
        "println" => 1,
        _ => return Err(shape()),
    };
    let [arg] = args.as_slice() else {
        return Err(shape());
    };
    if literal(arg) || matches!(arg.kind, E::Literal(Literal::Int(_) | Literal::Bool(_))) {
        return Ok(());
    }
    let span = body.span;
    let bound =
        |expr: &Expr| matches!(&expr.kind, E::Ident(name) if Some(name.as_str()) == binding);
    let replacement = if !success && bound(arg) {
        call(
            "__astra_fs_error",
            vec![ident("__astra_file_status", span), int(newline, span)],
            span,
        )
    } else if success && matches!(profile, Profile::File) && bound(arg) {
        call("__astra_fs_print", vec![int(newline, span)], span)
    } else if success && matches!(profile, Profile::List) {
        let E::Index { base, index } = &arg.kind else {
            return Err(shape());
        };
        let E::Literal(Literal::Int(index)) = index.kind else {
            return Err(shape());
        };
        if !bound(base) || !(0..4096).contains(&index) {
            return Err(shape());
        }
        call(
            "__astra_fs_name",
            vec![int(index, span), int(newline, span)],
            span,
        )
    } else {
        return Err(shape());
    };
    *body = replacement;
    Ok(())
}

pub(super) fn append(program: &mut program::Program, profile: Profile) -> Result<()> {
    let invalid = match profile {
        Profile::List => "not_directory",
        _ => "not_regular_file",
    };
    let limit = match profile {
        Profile::List => "entry_limit_exceeded",
        _ => "byte_limit_exceeded",
    };
    let utf8 = match profile {
        Profile::List => "invalid_utf8_name",
        _ => "invalid_utf8",
    };
    let error_handler = format!(
        r#"
func void __astra_fs_error(code: int, line: int) {{
    if code == 1 {{ print("not_found") }}
    if code == 2 {{ print("{invalid}") }}
    if code == 3 {{ print("{limit}") }}
    if code == 4 {{ print("{utf8}") }}
    if code == 5 {{ print("io_error") }}
    if code == 6 {{ print("name_byte_limit_exceeded") }}
    __astra_fs_end(line)
}}
"#
    );
    let helpers = include_str!("hosted_file_compat_adapter.mika");
    let mut adapter = program::parse_program(&format!("{helpers}\n{error_handler}"));
    if !adapter.errors.is_empty() {
        return Err("invalid internal ordinary hosted fs adapter".into());
    }
    program.items.append(&mut adapter.items);
    Ok(())
}
