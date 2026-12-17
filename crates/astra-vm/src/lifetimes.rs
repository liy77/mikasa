//! Explicit input lifetimes for checked borrows. Once a signature is
//! validated, the ordinary loan checker enforces every actual borrow. These
//! functions cannot return a reference, so no lifetime is erased on a
//! boundary that could outlive the call.
#![forbid(unsafe_code)]

use mikasa_syntax::{
    ast::Span,
    expr::{type_from_source, Block, Type},
    lexicon::split_reference_lifetime,
    program::{ClassMember, Item, Param, Program},
};

type Check<T> = Result<T, String>;

fn error(span: Span, text: impl std::fmt::Display) -> String {
    format!("lifetime @ {}..{}: {text}", span.start, span.end)
}

struct Lifetime<'src> {
    name: &'src str,
    used: bool,
}

pub(crate) fn validate_and_lower(program: &mut Program) -> Check<()> {
    for item in &mut program.items {
        lower(item, true)?;
    }
    Ok(())
}

fn lower(item: &mut Item, top_level: bool) -> Check<()> {
    match item {
        Item::GenericFunction {
            name,
            type_params,
            params,
            return_type,
            is_unsafe,
            body,
            span,
        } if type_params.contains('\'') => {
            if !top_level {
                return Err(error(*span, "named lifetimes on methods are not supported"));
            }
            if *is_unsafe {
                return Err(error(*span, "unsafe lifetime functions are forbidden"));
            }
            let (mut binders, types) = declaration(type_params, *span)?;
            input_types(params, &mut binders)?;
            if return_type.as_ref().is_some_and(contains_reference) {
                return Err(error(
                    *span,
                    "returning a reference from a named-lifetime function is not supported",
                ));
            }
            if let Some(unused) = binders.iter().find(|binder| !binder.used) {
                return Err(error(
                    *span,
                    format!(
                        "lifetime `{}` must be used on an input reference",
                        unused.name
                    ),
                ));
            }
            if types.is_empty() {
                *item = Item::Function {
                    name: std::mem::take(name),
                    params: std::mem::take(params),
                    return_type: return_type.take(),
                    is_unsafe: false,
                    body: Block {
                        stmts: std::mem::take(&mut body.stmts),
                        tail: body.tail.take(),
                        span: body.span,
                    },
                    span: *span,
                };
            } else {
                *type_params = format!("<{}>", types.join(","));
            }
        }
        Item::Function {
            params,
            return_type,
            span,
            ..
        }
        | Item::GenericFunction {
            params,
            return_type,
            span,
            ..
        } => {
            input_types(params, &mut [])?;
            if return_type.as_ref().is_some_and(Type::has_named_lifetime) {
                return Err(error(
                    *span,
                    "returning a named-lifetime reference is not supported",
                ));
            }
        }
        Item::TypeAlias {
            type_params,
            value,
            span,
            ..
        } => {
            if type_params.as_ref().is_some_and(|p| p.contains('\'')) || value.has_named_lifetime()
            {
                return Err(error(
                    *span,
                    "named lifetimes in type aliases are not supported",
                ));
            }
        }
        Item::Struct {
            fields,
            generics,
            span,
            ..
        } => {
            if generics.as_ref().is_some_and(|p| p.contains('\''))
                || fields
                    .iter()
                    .any(|f| f.ty.as_ref().is_some_and(Type::has_named_lifetime))
            {
                return Err(error(*span, "named lifetimes in fields are not supported"));
            }
        }
        Item::Class { members, span, .. } => {
            let named = members.iter().any(|member| match member {
                ClassMember::Field(field) => {
                    field.ty.as_ref().is_some_and(Type::has_named_lifetime)
                }
                ClassMember::Constructor { params, .. } => named_params(params),
                ClassMember::Method {
                    params,
                    return_type,
                    ..
                } => {
                    named_params(params)
                        || return_type.as_ref().is_some_and(Type::has_named_lifetime)
                }
            });
            if named {
                return Err(error(
                    *span,
                    "named lifetimes on class members are not supported",
                ));
            }
        }
        Item::Impl { items, .. } | Item::Trait { items, .. } => {
            for child in items {
                lower(child, false)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn named_params(params: &[Param]) -> bool {
    params
        .iter()
        .any(|p| p.ty.as_ref().is_some_and(Type::has_named_lifetime))
}

fn declaration(source: &str, span: Span) -> Check<(Vec<Lifetime<'_>>, Vec<&str>)> {
    let inner = source
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .ok_or_else(|| error(span, "unterminated lifetime parameter list"))?;
    let inner = inner.strip_suffix(',').unwrap_or(inner);
    let mut lifetimes = Vec::new();
    let mut types = Vec::new();
    for part in inner.split(',').map(str::trim) {
        if !part.starts_with('\'') {
            if part.is_empty() {
                return Err(error(span, "empty generic parameter"));
            }
            types.push(part);
            continue;
        }
        if !types.is_empty() {
            return Err(error(span, "lifetimes must precede type parameters"));
        }
        let (name, extra) = split_reference_lifetime(part)
            .ok_or_else(|| error(span, "expected a named lifetime"))?;
        if !extra.is_empty() {
            return Err(error(
                span,
                "lifetime bounds and defaults are not supported",
            ));
        }
        if matches!(name, "'static" | "'_") {
            return Err(error(span, format!("lifetime `{name}` cannot be declared")));
        }
        if lifetimes
            .iter()
            .any(|entry: &Lifetime<'_>| entry.name == name)
        {
            return Err(error(span, format!("duplicate lifetime `{name}`")));
        }
        if lifetimes.len() == 8 {
            return Err(error(span, "at most eight input lifetime parameters"));
        }
        lifetimes.push(Lifetime { name, used: false });
    }
    Ok((lifetimes, types))
}

fn input_types(params: &mut [Param], binders: &mut [Lifetime<'_>]) -> Check<()> {
    for param in params {
        let Some(ty) = &mut param.ty else { continue };
        if !ty.has_named_lifetime() {
            continue;
        }
        let at = param.span;
        let Type::Named(spelling, args) = ty else {
            return Err(error(
                at,
                "a lifetime must annotate an outer input reference",
            ));
        };
        let Some((name, rest)) = spelling
            .strip_prefix('&')
            .map(str::trim_start)
            .and_then(split_reference_lifetime)
        else {
            return Err(error(
                at,
                "a lifetime must annotate an outer input reference",
            ));
        };
        if matches!(name, "'static" | "'_") {
            return Err(error(
                at,
                format!("input lifetime `{name}` is not supported; use a declared name or omit it"),
            ));
        }
        let binder = binders
            .iter_mut()
            .find(|binder| binder.name == name)
            .ok_or_else(|| error(at, format!("undeclared input lifetime `{name}`")))?;
        let rest = rest.trim_start();
        if !args.is_empty() || rest.is_empty() || rest.contains(['&', '\'']) {
            return Err(error(at, "nested reference lifetimes are not supported"));
        }
        if rest.starts_with("mut Vec<") {
            return Err(error(
                at,
                "named lifetimes on mutable vector parameters are not supported",
            ));
        }
        binder.used = true;
        *ty = type_from_source(&format!("&{rest}"));
    }
    Ok(())
}

fn contains_reference(ty: &Type) -> bool {
    match ty {
        Type::Named(name, args) => {
            name.contains('&') || name.contains('\'') || args.iter().any(contains_reference)
        }
        Type::Option(ty) | Type::Vec(ty) => contains_reference(ty),
        Type::Fn(args, result) => args.iter().any(contains_reference) || contains_reference(result),
        _ => false,
    }
}
