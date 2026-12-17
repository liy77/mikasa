//! Bounded scalar monomorphization for the source loaders and native checker.
//! No type erasure, host-language fallback or implicit trait dispatch.
#![forbid(unsafe_code)]

use crate::native::StreamOp;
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
enum Scalar {
    Int,
    Bool,
    Str,
    Unit,
}

impl Scalar {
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
        }
    }

    fn spelling(self) -> &'static str {
        match self {
            Self::Int => "int",
            Self::Bool => "bool",
            Self::Str => "string",
            Self::Unit => "void",
        }
    }
}

fn error(span: Span, text: impl std::fmt::Display) -> String {
    format!("generics @ {}..{}: {text}", span.start, span.end)
}

fn type_list(raw: &str, span: Span) -> Check<impl Iterator<Item = &str>> {
    let list = raw
        .strip_prefix('<')
        .and_then(|s| s.strip_suffix('>'))
        .ok_or_else(|| error(span, "expected a balanced <...> type list"))?;
    let list = list.trim().strip_suffix(',').unwrap_or(list.trim());
    if list.is_empty() || list.split(',').any(|s| s.trim().is_empty()) {
        return Err(error(span, "empty generic type list or entry"));
    }
    Ok(list.split(',').map(str::trim))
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
            || Scalar::parse(s).is_some()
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
    types: Vec<Scalar>,
}

struct State {
    templates: Vec<Template>,
    names: HashMap<String, usize>,
    pending: Vec<(Key, String)>,
    seen: HashMap<Key, String>,
}

/// Lower only statically named top-level templates. Existing ordinary
/// programs pay no cloning or specialization work.
pub(crate) fn expand(program: &mut Program) -> Check<()> {
    if !program
        .items
        .iter()
        .any(|item| matches!(item, Item::GenericFunction { .. }))
    {
        // Generic methods are not silently dropped by the interpreter.
        if program.items.iter().any(nested_generic) {
            return Err("generic methods are not supported by Astra".into());
        }
        return Ok(());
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
    let mut state = State {
        templates: Vec::new(),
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
            _ if nested_generic(&item) => {
                return Err("generic methods are not supported by Astra".into())
            }
            _ => items.push(item),
        }
    }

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
        let conflict = match kind {
            ImportKind::Items(names) => names.iter().find(|name| state.names.contains_key(*name)),
            ImportKind::Alias(name) if state.names.contains_key(name) => Some(name),
            _ => None,
        };
        if let Some(name) = conflict {
            return Err(error(
                *span,
                format!("import conflicts with generic function {name}"),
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
        let types: Vec<_> = variables.into_iter().zip(key.types).collect();
        let mut walk = Walk {
            state: &mut state,
            types: &types,
            validate_only: false,
            in_template: true,
        };
        for p in &mut params {
            walk.binding(&p.name, p.span)?;
            if let Some(ty) = &mut p.ty {
                walk.substitute(ty);
            }
        }
        if let Some(ty) = &mut result {
            walk.substitute(ty);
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
    program.items = items;
    Ok(())
}

fn nested_generic(item: &Item) -> bool {
    match item {
        Item::Impl { items, .. } | Item::Trait { items, .. } => items
            .iter()
            .any(|item| matches!(item, Item::GenericFunction { .. }) || nested_generic(item)),
        _ => false,
    }
}

impl State {
    fn instance(
        &mut self,
        template: usize,
        raw: Option<&str>,
        bindings: &[(String, Scalar)],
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
        let types = type_list(raw, span)?
            .map(|s| {
                bindings
                    .iter()
                    .find(|(name, _)| name == s)
                    .map(|(_, ty)| *ty)
                    .or_else(|| Scalar::parse(s))
                    .ok_or_else(|| {
                        error(
                            span,
                            format!(
                                "unsupported generic argument `{s}`; use int, bool, string or void"
                            ),
                        )
                    })
            })
            .collect::<Check<Vec<_>>>()?;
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
    types: &'a [(String, Scalar)],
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
            Item::Function { params, body, .. } => {
                for p in params {
                    self.binding(&p.name, p.span)?;
                }
                self.block(body)
            }
            Item::Stmt(stmt) => self.stmt(stmt),
            Item::Class { members, .. } => {
                for member in members {
                    match member {
                        ClassMember::Method { params, body, .. }
                        | ClassMember::Constructor { params, body, .. } => {
                            for p in params {
                                self.binding(&p.name, p.span)?;
                            }
                            self.block(body)?;
                        }
                        ClassMember::Field(_) => {}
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
                    self.substitute(ty);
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
            Stmt::Break { .. } | Stmt::Continue { .. } => Ok(()),
        }
    }

    fn expr(&mut self, e: &mut Expr) -> Check<()> {
        if let Some(ty) = &mut e.ty {
            self.substitute(ty);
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
                    self.expr(callee)?;
                }
            }
            ExprKind::Cast { expr, ty } => {
                self.substitute(ty);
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
            ExprKind::StructLit { fields, spread, .. } => {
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

    fn substitute(&self, ty: &mut Type) {
        if self.types.is_empty() {
            return;
        }
        match ty {
            Type::Option(ty) | Type::Vec(ty) => self.substitute(ty),
            Type::Fn(args, result) => {
                for arg in args {
                    self.substitute(arg);
                }
                self.substitute(result);
            }
            Type::Named(name, args) => {
                if args.is_empty() {
                    if let Some((_, scalar)) = self.types.iter().find(|(var, _)| var == name) {
                        *ty = scalar.ty();
                        return;
                    }
                    // Type wrappers such as Pure<T>, Vec<T>, and &mut T
                    // preserve their grammar; substitute whole names only.
                    let mut source = String::new();
                    let mut changed = false;
                    for part in
                        name.split_inclusive(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    {
                        let end = part
                            .trim_end_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                            .len();
                        let (word, suffix) = part.split_at(end);
                        if let Some((_, scalar)) = self.types.iter().find(|(var, _)| var == word) {
                            source.push_str(scalar.spelling());
                            changed = true;
                        } else {
                            source.push_str(word);
                        }
                        source.push_str(suffix);
                    }
                    if changed {
                        *ty = type_from_source(&source);
                    }
                } else {
                    for arg in args {
                        self.substitute(arg);
                    }
                }
            }
            _ => {}
        }
    }
}
