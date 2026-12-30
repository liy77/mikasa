//! Bounded monomorphization for the source loaders and native checker.
//! No type erasure, host-language fallback or implicit trait dispatch.
#![forbid(unsafe_code)]

pub(crate) mod classes;
mod fx;
pub(crate) use fx::{has_fx, FX_MARKER};
pub(crate) mod phantom;
mod types;

use crate::{native::StreamOp, native_ir::vector::pair::Row};
use mikasa_syntax::{
    ast::Span,
    expr::{type_from_source, Block, Expr, ExprKind, Literal, Pattern, Stmt, StrPart, Type},
    program::{ClassMember, ImportKind, Item, Param, Program},
};
use std::collections::{HashMap, HashSet};

const MAX_TYPE_PARAMS: usize = 4;
const MAX_INSTANCES: usize = 256;
type Check<T> = Result<T, String>;

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum Ground {
    Int,
    Bool,
    Str,
    Unit,
    VecInt,
    VecBool,
    VecVecInt,
    VecVecBool,
    VecPair(Row),
}

impl Ground {
    fn parse(spelling: &str) -> Option<Self> {
        Some(match spelling.trim() {
            "int" | "int64" | "i64" => Self::Int,
            "bool" => Self::Bool,
            "string" | "String" | "str" | "&str" => Self::Str,
            "void" | "()" => Self::Unit,
            _ => return None,
        })
    }

    fn ty(self) -> Type {
        match self {
            Self::Int => Type::Int,
            Self::Bool => Type::Bool,
            Self::Str => Type::Str,
            Self::Unit => Type::Unit,
            Self::VecInt => Type::Vec(Box::new(Type::Int)),
            Self::VecBool => Type::Vec(Box::new(Type::Bool)),
            Self::VecVecInt => Type::Vec(Box::new(Self::VecInt.ty())),
            Self::VecVecBool => Type::Vec(Box::new(Self::VecBool.ty())),
            Self::VecPair(row) => row.ty(),
        }
    }

    fn spelling(self) -> &'static str {
        match self {
            Self::Int => "int",
            Self::Bool => "bool",
            Self::Str => "string",
            Self::Unit => "void",
            Self::VecInt => "Vec<int>",
            Self::VecBool => "Vec<bool>",
            Self::VecVecInt => "Vec<Vec<int>>",
            Self::VecVecBool => "Vec<Vec<bool>>",
            Self::VecPair(row) => row.spelling(),
        }
    }
}

fn error(span: Span, text: impl std::fmt::Display) -> String {
    format!("generics @ {}..{}: {text}", span.start, span.end)
}

fn type_list(raw: &str, span: Span) -> Check<Vec<&str>> {
    let list = raw
        .trim()
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .ok_or_else(|| error(span, "expected a balanced <...> type list"))?;
    let list = list.trim().strip_suffix(',').unwrap_or(list.trim());
    let mut stack = Vec::new();
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, c) in list.char_indices() {
        match c {
            '<' => stack.push('>'),
            '(' => stack.push(')'),
            '[' => stack.push(']'),
            '>' | ')' | ']' if stack.pop() != Some(c) => {
                return Err(error(span, "unbalanced generic type argument"))
            }
            ',' if stack.is_empty() => {
                parts.push(list[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err(error(span, "unbalanced generic type argument"));
    }
    parts.push(list[start..].trim());
    if parts.iter().any(|item| item.is_empty()) {
        return Err(error(span, "empty generic type list or entry"));
    }
    Ok(parts)
}

fn type_params(raw: &str, span: Span) -> Check<Vec<String>> {
    let mut names = Vec::new();
    for s in type_list(raw, span)? {
        let mut chars = s.chars();
        if !chars.next().is_some_and(|c| c.is_ascii_uppercase())
            || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
            || matches!(
                s,
                "Pure"
                    | "IO"
                    | "Vec"
                    | "Option"
                    | "Result"
                    | "Positive"
                    | "NonNegative"
                    | "IntRange"
            )
            || Ground::parse(s).is_some()
        {
            return Err(error(
                span,
                "expected a plain uppercase type parameter (no bounds, lifetimes or defaults)",
            ));
        }
        if names.iter().any(|name| name == s) {
            return Err(error(span, format!("duplicate type parameter `{s}`")));
        }
        names.push(s.to_owned());
    }
    if names.len() > MAX_TYPE_PARAMS {
        return Err(error(
            span,
            format!("at most {MAX_TYPE_PARAMS} generic type parameters"),
        ));
    }
    Ok(names)
}

/// Specializations are written back as ordinary functions; this prefix is
/// not a source identifier. The VM uses it to retain argument contracts.
pub(crate) fn is_instance(name: &str) -> bool {
    name.starts_with("@generic ")
}

#[derive(Clone)]
struct Template {
    name: String,
    variables: Vec<String>,
    params: Vec<Param>,
    result: Option<Type>,
    body: Block,
    span: Span,
}

#[derive(Clone, Eq, Hash, PartialEq)]
struct Key {
    template: usize,
    types: Vec<Ground>,
}

struct State {
    fx: bool,
    templates: Vec<Template>,
    aliases: types::Aliases,
    phantom: phantom::Records,
    names: HashMap<String, usize>,
    pending: Vec<(Key, String)>,
    seen: HashMap<Key, String>,
}

/// Lower only statically named top-level templates. Existing ordinary
/// programs pay no cloning or specialization work.
pub(crate) fn expand(program: &mut Program) -> Check<()> {
    crate::lifetimes::validate_and_lower(program)?;
    classes::expand(program)?;
    let phantom = phantom::Records::new(&program.items)?;
    if !phantom.enabled()
        && !program
            .items
            .iter()
            .any(|item| matches!(item, Item::GenericFunction { .. } | Item::TypeAlias { .. }))
    {
        // Generic methods are not silently dropped by the interpreter.
        if program.items.iter().any(nested_generic) {
            return Err(
                "generic methods and nested type aliases are not supported by Astra".into(),
            );
        }
        return fx::lower(program);
    }
    let concrete_names: HashSet<_> = program
        .items
        .iter()
        .filter_map(|item| {
            if let Item::Function { name, .. } = item {
                Some(name.clone())
            } else {
                None
            }
        })
        .collect();
    let type_names: HashSet<_> = program
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Struct { name, .. }
            | Item::Class { name, .. }
            | Item::Enum { name, .. }
            | Item::Trait { name, .. } => Some(name.clone()),
            Item::InvariantStruct(spec) => Some(spec.name.clone()),
            _ => None,
        })
        .collect();
    let mut state = State {
        fx: has_fx(program),
        templates: Vec::new(),
        aliases: HashMap::new(),
        phantom,
        names: HashMap::new(),
        pending: Vec::new(),
        seen: HashMap::new(),
    };
    let mut items = Vec::with_capacity(program.items.len());
    for item in std::mem::take(&mut program.items) {
        match item {
            Item::GenericFunction {
                name,
                type_params: raw,
                params,
                return_type,
                is_unsafe,
                body,
                span,
            } => {
                if is_unsafe {
                    return Err(error(span, "unsafe generic functions are forbidden"));
                }
                if matches!(
                    name.as_str(),
                    "main" | "print" | "println" | "eprint" | "eprintln"
                ) || StreamOp::named(&name).is_some()
                    || concrete_names.contains(&name)
                    || state
                        .names
                        .insert(name.clone(), state.templates.len())
                        .is_some()
                {
                    return Err(error(
                        span,
                        format!("reserved or duplicate generic function `{name}`"),
                    ));
                }
                let variables = type_params(&raw, span)?;
                if params.iter().any(|p| p.ty.is_none()) {
                    return Err(error(span, "every generic function parameter needs a type"));
                }
                state.templates.push(Template {
                    name,
                    variables,
                    params,
                    result: return_type,
                    body,
                    span,
                });
            }
            Item::TypeAlias {
                name,
                type_params: raw,
                mut value,
                span,
            } => {
                if Ground::parse(&name).is_some()
                    || matches!(
                        name.as_str(),
                        "Vec"
                            | "Option"
                            | "Result"
                            | "Pure"
                            | "IO"
                            | "IntRange"
                            | "Positive"
                            | "NonNegative"
                    )
                    || type_names.contains(&name)
                    || state.aliases.contains_key(&name)
                {
                    return Err(error(
                        span,
                        format!("reserved or duplicate type alias {name}"),
                    ));
                }
                let params = raw
                    .as_deref()
                    .map(|raw| type_params(raw, span))
                    .transpose()?
                    .unwrap_or_default();
                // Resolve concrete phantom identities before ordinary alias
                // resolution canonicalizes scalar widths inside generic lists.
                state.phantom.ty(&mut value, span)?;
                state.aliases.insert(
                    name,
                    types::Alias {
                        params,
                        value,
                        span,
                    },
                );
            }
            Item::Struct { ref name, .. }
                if state.phantom.declares(name) || state.phantom.empty_tag(name) => {}
            _ if nested_generic(&item) => {
                return Err(
                    "generic methods and nested type aliases are not supported by Astra".into(),
                )
            }
            _ => items.push(item),
        }
    }

    types::validate(&state.aliases)?;
    let mut walk = Walk {
        state: &mut state,
        types: &[],
        validate_only: false,
        in_template: false,
    };
    for item in &mut items {
        walk.item(item)?;
    }
    // The loader removes imports only for templates exported by a
    // confirmed local source. A leftover same-named import cannot be
    // disambiguated from Rust, bundled or unresolved symbols here.
    for item in &items {
        let Item::Import { kind, span, .. } = item else {
            continue;
        };
        let declares =
            |name: &str| state.names.contains_key(name) || state.aliases.contains_key(name);
        let conflict = match kind {
            ImportKind::Items(names) => names.iter().find(|name| declares(name)),
            ImportKind::Alias(name) if declares(name) => Some(name),
            _ => None,
        };
        if let Some(name) = conflict {
            return Err(error(
                *span,
                if state.names.contains_key(name) {
                    format!("import conflicts with generic function {name}")
                } else {
                    format!("import conflicts with type alias {name}")
                },
            ));
        }
    }

    // Check every template for forbidden operations even if no specialization
    // is demanded. Return/binding typing and effects are checked on instances.
    for i in 0..state.templates.len() {
        let mut body = std::mem::take(&mut state.templates[i].body.stmts);
        let mut tail = state.templates[i].body.tail.take();
        let mut walk = Walk {
            state: &mut state,
            types: &[],
            validate_only: true,
            in_template: true,
        };
        for s in &mut body {
            walk.stmt(s)?;
        }
        walk.optional(tail.as_deref_mut())?;
        state.templates[i].body.stmts = body;
        state.templates[i].body.tail = tail;
    }

    // Breadth-first worklist: a recursive call can reuse its instance before
    // lowering its body, and all unique instances have a hard ceiling.
    let mut i = 0;
    while i < state.pending.len() {
        let (key, name) = state.pending[i].clone();
        i += 1;
        let Template {
            variables,
            mut params,
            mut result,
            mut body,
            span,
            ..
        } = state.templates[key.template].clone();
        let types: Vec<_> = variables
            .into_iter()
            .zip(key.types.into_iter().map(Ground::ty))
            .collect();
        let mut walk = Walk {
            state: &mut state,
            types: &types,
            validate_only: false,
            in_template: true,
        };
        for p in &mut params {
            walk.binding(&p.name, p.span)?;
            if let Some(ty) = &mut p.ty {
                walk.substitute(ty, p.span)?;
            }
        }
        if let Some(ty) = &mut result {
            walk.substitute(ty, span)?;
        }
        walk.block(&mut body)?;
        items.push(Item::Function {
            name,
            params,
            return_type: result,
            is_unsafe: false,
            body,
            span,
        });
    }
    items.extend(state.phantom.finish());
    program.items = items;
    fx::lower(program)
}

fn nested_generic(item: &Item) -> bool {
    match item {
        Item::Impl { items, .. } | Item::Trait { items, .. } => items.iter().any(|item| {
            matches!(item, Item::GenericFunction { .. } | Item::TypeAlias { .. })
                || nested_generic(item)
        }),
        _ => false,
    }
}

impl State {
    fn instance(
        &mut self,
        template: usize,
        raw: Option<&str>,
        bindings: &types::Bindings,
        argc: usize,
        span: Span,
    ) -> Check<String> {
        let def = &self.templates[template];
        let raw = raw.ok_or_else(|| {
            error(
                span,
                format!(
                    "generic call `{}` needs explicit type arguments, such as `{}::<int>(...)`",
                    def.name, def.name
                ),
            )
        })?;
        let args = type_list(raw, span)?;
        let types = args.into_iter().map(|source| {
            if let Some(ground) = Ground::parse(source) {
                return Ok(ground);
            }
            let recognized = source.starts_with("Vec<") || types::has_head(source, &self.aliases)
                || bindings.iter().any(|(name, _)| name == source);
            if recognized {
                let ty = types::resolve(&type_from_source(source), &self.aliases, bindings, span)?;
                let ground = match ty {
                    Type::Int => Some(Ground::Int),
                    Type::Bool => Some(Ground::Bool),
                    Type::Str => Some(Ground::Str),
                    Type::Unit => Some(Ground::Unit),
                    Type::Vec(elem) if *elem == Type::Int => Some(Ground::VecInt),
                    Type::Vec(elem) if *elem == Type::Bool => Some(Ground::VecBool),
                    Type::Vec(elem) if matches!(&*elem, Type::Vec(child) if **child == Type::Int) => Some(Ground::VecVecInt),
                    Type::Vec(elem) if matches!(&*elem, Type::Vec(child) if **child == Type::Bool) => Some(Ground::VecVecBool),
                    other => Row::parse(&other).map(Ground::VecPair),
                };
                if let Some(ground) = ground {
                    return Ok(ground);
                }
            }
            Err(error(span, format!("unsupported generic argument `{source}`; use int, bool, string, void, int/bool vectors up to depth two, or a Vec of two int/bool fields")))
        }).collect::<Check<Vec<_>>>()?;
        if types.len() != def.variables.len() {
            return Err(error(
                span,
                format!(
                    "`{}` expects {} type arguments, got {}",
                    def.name,
                    def.variables.len(),
                    types.len()
                ),
            ));
        }
        if argc != def.params.len() {
            return Err(error(
                span,
                format!(
                    "`{}` expects {} arguments, got {argc}",
                    def.name,
                    def.params.len()
                ),
            ));
        }
        let key = Key { template, types };
        if let Some(name) = self.seen.get(&key) {
            return Ok(name.clone());
        }
        if self.pending.len() == MAX_INSTANCES {
            return Err(error(
                span,
                format!("generic specialization limit ({MAX_INSTANCES}) exceeded"),
            ));
        }
        let args = key
            .types
            .iter()
            .map(|ty| ty.spelling())
            .collect::<Vec<_>>()
            .join(",");
        let name = format!("@generic {}::<{args}>", def.name);
        self.seen.insert(key.clone(), name.clone());
        self.pending.push((key, name.clone()));
        Ok(name)
    }
}

struct Walk<'a> {
    state: &'a mut State,
    types: &'a types::Bindings,
    validate_only: bool,
    in_template: bool,
}

impl Walk<'_> {
    fn binding(&self, name: &str, span: Span) -> Check<()> {
        if self.state.names.contains_key(name) {
            return Err(error(
                span,
                format!("binding `{name}` shadows a generic function"),
            ));
        }
        Ok(())
    }

    fn pattern(&self, pattern: &Pattern, span: Span) -> Check<()> {
        match pattern {
            Pattern::Ident(name) => self.binding(name, span),
            Pattern::TupleStruct { elems, .. } | Pattern::Or(elems) => {
                for p in elems {
                    self.pattern(p, span)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn item(&mut self, item: &mut Item) -> Check<()> {
        match item {
            Item::Function {
                params,
                return_type,
                body,
                span,
                ..
            } => {
                self.params(params)?;
                if let Some(ty) = return_type {
                    self.substitute(ty, *span)?;
                }
                self.block(body)
            }
            Item::Stmt(stmt) => self.stmt(stmt),
            Item::Struct { fields, .. } => {
                for field in fields {
                    if let Some(ty) = &mut field.ty {
                        self.substitute(ty, field.span)?;
                    }
                }
                Ok(())
            }
            Item::Class { members, .. } => {
                for member in members {
                    match member {
                        ClassMember::Method {
                            params,
                            return_type,
                            body,
                            span,
                            ..
                        } => {
                            self.params(params)?;
                            if let Some(ty) = return_type {
                                self.substitute(ty, *span)?;
                            }
                            self.block(body)?;
                        }
                        ClassMember::Constructor { params, body, .. } => {
                            self.params(params)?;
                            self.block(body)?;
                        }
                        ClassMember::Field(field) => {
                            if let Some(ty) = &mut field.ty {
                                self.substitute(ty, field.span)?;
                            }
                        }
                    }
                }
                Ok(())
            }
            Item::Impl { items, .. } | Item::Trait { items, .. } => {
                for item in items {
                    self.item(item)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn params(&mut self, params: &mut [Param]) -> Check<()> {
        for p in params {
            self.binding(&p.name, p.span)?;
            if let Some(ty) = &mut p.ty {
                self.substitute(ty, p.span)?;
            }
        }
        Ok(())
    }

    fn block(&mut self, b: &mut Block) -> Check<()> {
        for s in &mut b.stmts {
            self.stmt(s)?;
        }
        self.optional(b.tail.as_deref_mut())
    }

    fn optional(&mut self, value: Option<&mut Expr>) -> Check<()> {
        if let Some(value) = value {
            self.expr(value)?;
        }
        Ok(())
    }

    fn stmt(&mut self, stmt: &mut Stmt) -> Check<()> {
        let span = stmt.span();
        match stmt {
            Stmt::Let {
                name, ty, value, ..
            } => {
                self.binding(name, span)?;
                if let Some(ty) = ty {
                    self.substitute(ty, span)?;
                }
                self.optional(value.as_mut())
            }
            Stmt::Return { value, .. } | Stmt::Yield { value, .. } => self.optional(value.as_mut()),
            Stmt::Expr(expr) | Stmt::IncDec { target: expr, .. } => self.expr(expr),
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                if let Some(pat) = let_pattern {
                    self.pattern(pat, span)?;
                }
                self.expr(cond)?;
                self.block(then)?;
                if let Some(els) = els {
                    self.stmt(els)?;
                }
                Ok(())
            }
            Stmt::While {
                cond,
                let_pattern,
                body,
                ..
            } => {
                if let Some(pat) = let_pattern {
                    self.pattern(pat, span)?;
                }
                self.expr(cond)?;
                self.block(body)
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                self.pattern(pattern, span)?;
                self.expr(iter)?;
                self.block(body)
            }
            Stmt::Guard {
                cond,
                let_pattern,
                els,
                ..
            } => {
                if let Some(pat) = let_pattern {
                    self.pattern(pat, span)?;
                }
                self.expr(cond)?;
                self.block(els)
            }
            Stmt::Unsafe { .. } if self.in_template => Err(error(
                span,
                "unsafe blocks in generic functions are forbidden",
            )),
            Stmt::Loop { body, .. }
            | Stmt::Defer { body, .. }
            | Stmt::Unsafe { body, .. }
            | Stmt::BlockStmt(body) => self.block(body),
            Stmt::Contracts { .. } if self.in_template => Err(error(
                span,
                "requires/ensures/ghost are not supported on generic functions",
            )),
            // Ordinary source passes through generic resolution even when it
            // uses no templates. Keep checker-validated metadata unchanged.
            Stmt::Contracts { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => Ok(()),
        }
    }

    fn expr(&mut self, e: &mut Expr) -> Check<()> {
        if let Some(ty) = &mut e.ty {
            self.substitute(ty, e.span)?;
        }
        match &mut e.kind {
            ExprKind::Literal(Literal::Str(s)) => {
                for p in &mut s.parts {
                    if let StrPart::Expr(expr) = p {
                        self.expr(expr)?;
                    }
                }
            }
            ExprKind::Literal(_) | ExprKind::Path { .. } | ExprKind::Raw(_) => {}
            ExprKind::Ident(name) => {
                if self.state.names.contains_key(name) {
                    return Err(error(
                        e.span,
                        format!("generic function `{name}` must be called directly"),
                    ));
                }
            }
            ExprKind::Call {
                callee,
                args,
                turbofish,
            } => {
                for arg in args.iter_mut() {
                    self.expr(arg)?;
                }
                if let ExprKind::Ident(name) = &mut callee.kind {
                    if !self.validate_only {
                        if let Some(&id) = self.state.names.get(name) {
                            *name = self.state.instance(
                                id,
                                turbofish.as_deref(),
                                self.types,
                                args.len(),
                                e.span,
                            )?;
                            *turbofish = None;
                        }
                    }
                } else {
                    if !self.types.is_empty()
                        && !self.validate_only
                        && self.state.fx
                        && (matches!(&callee.kind,ExprKind::Path{segments} if segments.first().is_some_and(|name| name=="Fx"))
                            || matches!(&callee.kind,ExprKind::Member{field,..} if matches!(field.as_str(),"map"|"map_error"|"recover"|"fold"|"flat_map"|"provide"|"zip_with")))
                    {
                        if let Some(raw) = turbofish {
                            let mut args = Vec::new();
                            for name in type_list(raw, e.span)? {
                                args.push(match self.types.iter().find(|(key, _)| key == name) {
                                    Some((_, Type::Int)) => "int",
                                    Some((_, Type::Bool)) => "bool",
                                    Some((_, Type::Str)) => "str",
                                    _ => name,
                                });
                            }
                            *raw = format!("<{}>", args.join(","));
                        }
                    }
                    self.expr(callee)?;
                }
            }
            ExprKind::Cast { expr, ty } => {
                self.substitute(ty, e.span)?;
                self.expr(expr)?;
            }
            ExprKind::Member { base, .. }
            | ExprKind::Try { expr: base }
            | ExprKind::Unary { expr: base, .. } => self.expr(base)?,
            ExprKind::Index {
                base: lhs,
                index: rhs,
            }
            | ExprKind::NullCoalesce { lhs, rhs }
            | ExprKind::Binary { lhs, rhs, .. }
            | ExprKind::Assign {
                target: lhs,
                value: rhs,
                ..
            }
            | ExprKind::Range {
                start: lhs,
                end: rhs,
                ..
            } => {
                self.expr(lhs)?;
                self.expr(rhs)?;
            }
            ExprKind::Ternary { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                self.expr(els)?;
            }
            ExprKind::If { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                self.optional(els.as_deref_mut())?;
            }
            ExprKind::Array(values) | ExprKind::Tuple(values) => {
                for item in values {
                    self.expr(item)?;
                }
            }
            ExprKind::Closure { params, body } => {
                for p in params {
                    self.binding(p, e.span)?;
                }
                self.expr(body)?;
            }
            ExprKind::StructLit {
                name,
                fields,
                spread,
            } => {
                if !self.validate_only {
                    self.state
                        .phantom
                        .literal(name, fields, spread.is_some(), e.span)?;
                }
                for (_, value) in fields {
                    self.expr(value)?;
                }
                self.optional(spread.as_deref_mut())?;
            }
            ExprKind::Match { scrutinee, arms } => {
                self.expr(scrutinee)?;
                for arm in arms {
                    self.pattern(&arm.pattern, arm.span)?;
                    self.optional(arm.guard.as_mut())?;
                    self.expr(&mut arm.body)?;
                }
            }
            ExprKind::Block(block) => self.block(block)?,
        }
        Ok(())
    }

    fn substitute(&mut self, ty: &mut Type, span: Span) -> Check<()> {
        if !self.validate_only {
            self.state.phantom.ty(ty, span)?;
        }
        if !(self.validate_only || (self.types.is_empty() && self.state.aliases.is_empty())) {
            *ty = types::resolve(ty, &self.state.aliases, self.types, span)?;
            self.state.phantom.ty(ty, span)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikasa_syntax::program::parse_program;

    #[test]
    fn expands_composed_tuple_vector_aliases_before_heap_checking() {
        let mut p = parse_program(
            "type Entry<T> = (T, bool)\ntype Table<T> = Vec<Entry<T>>\nfunc main() { mut rows: Table<int> = [] }",
        );
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        expand(&mut p).unwrap();
        let [Item::Function { body, .. }] = &p.items[..] else {
            panic!("{:?}", p.items)
        };
        let [Stmt::Let {
            ty: Some(Type::Vec(elem)),
            ..
        }] = &body.stmts[..]
        else {
            panic!("{:?}", body.stmts);
        };
        assert!(
            matches!(elem.as_ref(), Type::Named(name, args) if name == "(int,bool)" && args.is_empty())
        );
    }
}
