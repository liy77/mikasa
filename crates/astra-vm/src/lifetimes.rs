//! Explicit input lifetimes for checked borrows. Once a signature is
//! validated, the ordinary loan checker enforces every actual borrow. A restricted slice
//! projection retains its validated provenance for checked heap lowering;
//! other reference returns remain forbidden.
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
            if let Some(result) = return_type.as_mut() {
                verify_projection(result, params, &binders, &types, body, *span)?;
            }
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
            body,
            span,
            is_unsafe,
            ..
        } => {
            if top_level && !*is_unsafe {
                if let Some(result) = return_type.as_mut() {
                    verify_projection(result, params, &[], &[], body, *span)?;
                }
            }
            unnamed_inputs(params, return_type.as_ref(), *span)?;
        }
        Item::GenericFunction {
            params,
            return_type,
            span,
            ..
        } => {
            unnamed_inputs(params, return_type.as_ref(), *span)?;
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

fn unnamed_inputs(params: &mut [Param], result: Option<&Type>, at: Span) -> Check<()> {
    input_types(params, &mut [])?;
    if result.is_some_and(Type::has_named_lifetime) {
        return Err(error(
            at,
            "returning a named-lifetime reference is not supported",
        ));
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

pub(crate) const PROJECTION: &str = "<validated shared slice projection>";

/// Accepted escaping references have a syntactic provenance proof: a direct
/// half-open range or a bool-gated choice of two such returns, all rooted
/// in shared inputs with no intervening statements or locals.
fn verify_projection(
    result: &mut Type,
    params: &[Param],
    binders: &[Lifetime<'_>],
    types: &[&str],
    body: &Block,
    at: Span,
) -> Check<()> {
    let Type::Named(ret, _) = result else {
        return Ok(());
    };
    let Some(rest) = ret.strip_prefix('&') else {
        return Ok(());
    };
    let rest = rest.trim_start();
    let (life, referent) =
        split_reference_lifetime(rest).map_or((None, rest), |(name, ty)| (Some(name), ty));
    let Some(elem) = referent
        .trim()
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
    else {
        return Ok(());
    };
    let elem = match elem {
        "int" | "i64" => "int",
        "bool" => "bool",
        _ => return Err(error(at, "slice element must be int or bool")),
    };
    let projection = projection_bounds(body, params).ok_or_else(|| {
        error(
            at,
            "return a half-open slice of the declared input, or select between two shared vector inputs with a bool parameter",
        )
    })?;
    fn source_type(p: &Param) -> Option<&str> {
        match &p.ty {
            Some(Type::Named(n, args)) if args.is_empty() => {
                n.strip_prefix('&').map(str::trim_start)
            }
            _ => None,
        }
    }
    let shared = source_type(&params[projection.first.source])
        .ok_or_else(|| error(at, "slice return requires a shared vector input"))?;
    let (source_life, vector) =
        split_reference_lifetime(shared).map_or((None, shared), |(name, ty)| (Some(name), ty));
    // The implicit region is determined from the only possible shared owner.
    // Never use this elision rule to bless an undeclared or unmatched name.
    let valid_region = match (life, source_life, binders) {
        (None, None, []) => true,
        (None, Some(input), [binder]) => binder.name == input,
        (Some(out), Some(input), [binder]) => out == input && binder.name == input,
        _ => false,
    };
    let same = matches!(
        (elem, vector.trim()),
        ("int", "Vec<int>" | "Vec<i64>") | ("bool", "Vec<bool>")
    );
    if !same || !valid_region || !types.is_empty() {
        return Err(error(
            at,
            "slice return must match the element type and provenance of its shared input",
        ));
    }
    if let Some((_, alt)) = projection.alternative {
        let other = source_type(&params[alt.source]);
        let compatible = matches!(
            (elem, other),
            ("int", Some("Vec<int>" | "Vec<i64>")) | ("bool", Some("Vec<bool>"))
        );
        if life.is_some() || source_life.is_some() || !binders.is_empty() || !compatible {
            return Err(error(at, "conditional slice returns require two elided shared inputs of the same element type"));
        }
    }
    *result = Type::Named(PROJECTION.into(), vec![]);
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) enum Endpoint {
    Literal(i64),
    Argument(usize),
}

#[derive(Clone, Copy)]
pub(crate) struct RangeProjection {
    pub source: usize,
    pub start: Endpoint,
    pub end: Endpoint,
}

#[derive(Clone, Copy)]
pub(crate) struct Projection {
    pub first: RangeProjection,
    pub alternative: Option<(usize, RangeProjection)>,
}

pub(crate) fn projection_bounds(body: &Block, params: &[Param]) -> Option<Projection> {
    use mikasa_syntax::expr::{ExprKind as E, Stmt};
    let [stmt] = body.stmts.as_slice() else {
        return None;
    };
    if body.tail.is_some() {
        return None;
    }
    if let Stmt::Return {
        value: Some(value), ..
    } = stmt
    {
        let first = range_projection(value, params)?;
        if params
            .iter()
            .enumerate()
            .any(|(i, p)| i != first.source && p.ty != Some(Type::Int))
        {
            return None;
        }
        return Some(Projection {
            first,
            alternative: None,
        });
    }
    let Stmt::If {
        cond,
        let_pattern: None,
        then,
        els: Some(els),
        ..
    } = stmt
    else {
        return None;
    };
    let E::Ident(flag) = &cond.kind else {
        return None;
    };
    let flag = params
        .iter()
        .position(|p| p.name == *flag && p.ty == Some(Type::Bool))?;
    let Stmt::BlockStmt(other) = els.as_ref() else {
        return None;
    };
    let first = block_projection(then, params)?;
    let second = block_projection(other, params)?;
    if first.source == second.source
        || params.iter().enumerate().any(|(i, p)| {
            i != flag && i != first.source && i != second.source && p.ty != Some(Type::Int)
        })
    {
        return None;
    }
    Some(Projection {
        first,
        alternative: Some((flag, second)),
    })
}

fn block_projection(body: &Block, params: &[Param]) -> Option<RangeProjection> {
    use mikasa_syntax::expr::Stmt;
    let (
        [Stmt::Return {
            value: Some(value), ..
        }],
        None,
    ) = (body.stmts.as_slice(), body.tail.as_ref())
    else {
        return None;
    };
    range_projection(value, params)
}

fn range_projection(
    value: &mikasa_syntax::expr::Expr,
    params: &[Param],
) -> Option<RangeProjection> {
    use mikasa_syntax::expr::{ExprKind as E, Literal, UnOp};
    let E::Unary {
        op: UnOp::Ref,
        expr,
    } = &value.kind
    else {
        return None;
    };
    let E::Index { base, index } = &expr.kind else {
        return None;
    };
    let E::Ident(name) = &base.kind else {
        return None;
    };
    let source = params
        .iter()
        .position(|p| p.name == *name && p.ty != Some(Type::Int) && p.ty != Some(Type::Bool))?;
    let E::Range {
        start,
        end,
        inclusive: false,
    } = &index.kind
    else {
        return None;
    };
    let endpoint = |kind: &E| match kind {
        E::Literal(Literal::Int(i)) => Some(Endpoint::Literal(*i)),
        E::Ident(name) => params
            .iter()
            .position(|p| p.name == *name && p.ty == Some(Type::Int))
            .map(Endpoint::Argument),
        _ => None,
    };
    Some(RangeProjection {
        source,
        start: endpoint(&start.kind)?,
        end: endpoint(&end.kind)?,
    })
}
