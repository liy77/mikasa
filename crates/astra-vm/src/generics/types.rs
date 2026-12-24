//! Expand transparent type aliases before ownership checking. This pass
//! only changes types: it does not allocate heap objects or add a new ABI.
#![forbid(unsafe_code)]

use super::{error, type_list, Check};
use mikasa_syntax::{
    ast::Span,
    expr::{type_from_source, Type},
};
use std::collections::HashMap;

const MAX_TYPE_DEPTH: usize = 48;
const MAX_TYPE_NODES: usize = 1024;

pub(super) type Aliases = HashMap<String, Alias>;
pub(super) type Bindings = [(String, Type)];

pub(super) struct Alias {
    pub(super) params: Vec<String>,
    pub(super) value: Type,
    pub(super) span: Span,
}

pub(super) fn validate(aliases: &Aliases) -> Check<()> {
    let mut names: Vec<_> = aliases.keys().collect();
    names.sort_unstable();
    for name in names {
        let alias = &aliases[name];
        for param in &alias.params {
            if !uses_name(&alias.value, param) {
                return Err(error(
                    alias.span,
                    format!("unused alias type parameter `{param}`"),
                ));
            }
        }
        // Real arguments weren't provided yet. Symbolic arguments establish
        // that arity and cycles are valid regardless of specialization.
        let bindings = alias
            .params
            .iter()
            .map(|name| (name.clone(), Type::Named(name.clone(), Vec::new())))
            .collect::<Vec<_>>();
        let mut resolver = Resolve {
            aliases,
            limit: MAX_TYPE_NODES,
            stack: vec![name],
            span: alias.span,
        };
        resolver.ty(&alias.value, &bindings, 0)?;
    }
    Ok(())
}

pub(super) fn resolve(
    ty: &Type,
    aliases: &Aliases,
    bindings: &Bindings,
    span: Span,
) -> Check<Type> {
    Resolve {
        aliases,
        limit: MAX_TYPE_NODES,
        stack: Vec::new(),
        span,
    }
    .ty(ty, bindings, 0)
}

pub(super) fn has_head(text: &str, aliases: &Aliases) -> bool {
    let head = text.split('<').next().unwrap_or(text).trim();
    aliases.contains_key(head)
}

fn uses_name(ty: &Type, name: &str) -> bool {
    match ty {
        Type::Named(text, args) => {
            text.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|word| word == name)
                || args.iter().any(|arg| uses_name(arg, name))
        }
        Type::Vec(ty) | Type::Option(ty) => uses_name(ty, name),
        Type::Fn(args, result) => {
            args.iter().any(|ty| uses_name(ty, name)) || uses_name(result, name)
        }
        _ => false,
    }
}

struct Resolve<'a> {
    aliases: &'a Aliases,
    limit: usize,
    stack: Vec<&'a str>,
    span: Span,
}

impl<'a> Resolve<'a> {
    fn ty(&mut self, ty: &Type, bindings: &Bindings, depth: usize) -> Check<Type> {
        if depth >= MAX_TYPE_DEPTH || self.limit == 0 {
            return Err(error(self.span, "type alias expansion limit exceeded"));
        }
        self.limit -= 1;
        let below = depth + 1;
        Ok(match ty {
            Type::Vec(inner) => Type::Vec(Box::new(self.ty(inner, bindings, below)?)),
            Type::Option(inner) => Type::Option(Box::new(self.ty(inner, bindings, below)?)),
            Type::Fn(args, result) => Type::Fn(
                args.iter()
                    .map(|arg| self.ty(arg, bindings, below))
                    .collect::<Check<_>>()?,
                Box::new(self.ty(result, bindings, below)?),
            ),
            Type::Named(name, args) if args.is_empty() => {
                if let Some((_, value)) = bindings.iter().find(|(key, _)| key == name) {
                    // Charge even if this argument was expanded on a previous
                    // branch of a wide alias, preventing exponential copies.
                    self.charge(value)?;
                    return Ok(value.clone());
                }
                let (prefix, raw) = if let Some(inner) = name.strip_prefix("&mut ") {
                    ("&mut ", inner)
                } else if let Some(inner) = name.strip_prefix('&') {
                    ("&", inner)
                } else {
                    ("", name.as_str())
                };
                if !prefix.is_empty() {
                    let inner = self.ty(&type_from_source(raw), bindings, below)?;
                    return Ok(Type::Named(
                        format!("{prefix}{}", spelling(&inner)),
                        Vec::new(),
                    ));
                }
                // Tuples retain their established Named spelling in the
                // source AST. Normalize each field so an alias such as
                // Vec<Entry<int>> is the same type as Vec<(int, bool)>.
                if let Some(fields) = name.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
                    let list = format!("<{fields}>");
                    let parts = type_list(&list, self.span)?
                        .into_iter()
                        .map(|part| self.ty(&type_from_source(part), bindings, below))
                        .collect::<Check<Vec<_>>>()?;
                    let tail = if parts.len() == 1 && fields.trim_end().ends_with(',') {
                        ","
                    } else {
                        ""
                    };
                    let fields = parts.iter().map(spelling).collect::<Vec<_>>().join(",");
                    return Ok(Type::Named(format!("({fields}{tail})"), Vec::new()));
                }
                if let Some((head, _)) = name.split_once('<') {
                    let head = head.trim();
                    if !head.is_empty()
                        && head
                            .chars()
                            .all(|c| c.is_alphanumeric() || matches!(c, '_' | ':'))
                        && name.ends_with('>')
                    {
                        let outer = &name[head.len()..];
                        let args = type_list(outer.trim_start(), self.span)?
                            .into_iter()
                            .map(|arg| self.ty(&type_from_source(arg), bindings, below))
                            .collect::<Check<Vec<_>>>()?;
                        return self.named(head, args, below);
                    }
                    // Retain representations of types outside this alias
                    // grammar (e.g. tuple spellings) for their backend.
                }
                self.named(name, Vec::new(), below)?
            }
            Type::Named(name, args) => {
                let args = args
                    .iter()
                    .map(|ty| self.ty(ty, bindings, below))
                    .collect::<Check<Vec<_>>>()?;
                self.named(name, args, below)?
            }
            _ => ty.clone(),
        })
    }

    fn named(&mut self, head: &str, args: Vec<Type>, depth: usize) -> Check<Type> {
        if let Some((name, alias)) = self.aliases.get_key_value(head) {
            if alias.params.len() != args.len() {
                return Err(error(
                    self.span,
                    format!(
                        "type alias `{name}` expects {} arguments, got {}",
                        alias.params.len(),
                        args.len()
                    ),
                ));
            }
            if self.stack.contains(&name.as_str()) {
                return Err(error(self.span, format!("cyclic type alias `{name}`")));
            }
            self.stack.push(name);
            let bindings = alias.params.iter().cloned().zip(args).collect::<Vec<_>>();
            let ty = self.ty(&alias.value, &bindings, depth);
            self.stack.pop();
            ty
        } else if args.is_empty() {
            Ok(Type::Named(head.to_owned(), Vec::new()))
        } else {
            let args = args.iter().map(spelling).collect::<Vec<_>>().join(",");
            // Native effect wrappers/refinements, and other unlowered types,
            // keep their established named representation.
            Ok(Type::Named(format!("{head}<{args}>"), Vec::new()))
        }
    }

    fn charge(&mut self, ty: &Type) -> Check<()> {
        self.limit = self
            .limit
            .checked_sub(1)
            .ok_or_else(|| error(self.span, "type alias expansion limit exceeded"))?;
        match ty {
            Type::Vec(ty) | Type::Option(ty) => self.charge(ty),
            Type::Fn(args, result) => {
                for ty in args {
                    self.charge(ty)?;
                }
                self.charge(result)
            }
            Type::Named(raw, args) => {
                self.limit = self
                    .limit
                    .checked_sub(raw.len() / 8)
                    .ok_or_else(|| error(self.span, "type alias expansion limit exceeded"))?;
                for ty in args {
                    self.charge(ty)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

fn spelling(ty: &Type) -> String {
    match ty {
        Type::Int => "int".into(),
        Type::Float => "float".into(),
        Type::Float32 => "f32".into(),
        Type::Bool => "bool".into(),
        Type::Str => "string".into(),
        Type::Unit => "void".into(),
        Type::Vec(inner) => format!("Vec<{}>", spelling(inner)),
        Type::Option(inner) => format!("Option<{}>", spelling(inner)),
        Type::Fn(args, result) => format!(
            "fn({})->{}",
            args.iter().map(spelling).collect::<Vec<_>>().join(","),
            spelling(result)
        ),
        Type::Named(name, args) if args.is_empty() => name.clone(),
        Type::Named(name, args) => format!(
            "{name}<{}>",
            args.iter().map(spelling).collect::<Vec<_>>().join(",")
        ),
        Type::Unknown => "_".into(),
    }
}
