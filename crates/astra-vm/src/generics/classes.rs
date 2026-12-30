//! Monomorphization of `class Name<A, B>`.
//!
//! Each distinct list of type arguments becomes an ordinary class. The
//! arguments come from an annotation such as `Name<int, string>`, from
//! `Name::new::<int, string>(...)`, or from the constructor's arguments.
//! Later passes check every instance like a hand-written class.
use super::{error, type_list, type_params, types, Check, MAX_INSTANCES};
use crate::native_contract::ast_walk::{self, children_mut};
use mikasa_syntax::{
    ast::Span,
    expr::{
        type_from_source, BinOp, Block, Expr, ExprKind as E, Literal, Pattern, Stmt, Type, UnOp,
    },
    program::{ClassMember, Item, Param, Program, CLASS_GENERICS_MARKER},
};
use std::collections::{HashMap, HashSet};

const INSTANCE: &str = "__generic_class_";

fn marker(members: &[ClassMember]) -> Option<(&str, Span)> {
    match members.first()? {
        ClassMember::Field(field) => field
            .name
            .strip_prefix(CLASS_GENERICS_MARKER)
            .map(|raw| (raw, field.span)),
        _ => None,
    }
}

#[derive(Clone)]
struct Template {
    variables: Vec<String>,
    members: Vec<ClassMember>,
    span: Span,
}

impl Template {
    /// Parameters of the constructor or of a static method.
    fn entry(&self, method: &str) -> Option<(&[Param], Option<&Type>)> {
        self.members.iter().find_map(|member| match member {
            ClassMember::Constructor { params, .. } if method == "new" => {
                Some((params.as_slice(), None))
            }
            ClassMember::Method {
                name,
                params,
                return_type,
                ..
            } if name == method => Some((params.as_slice(), return_type.as_ref())),
            _ => None,
        })
    }
}

#[derive(Default)]
struct Shape {
    fields: HashMap<String, Type>,
    /// Parameters and result of each method.
    methods: HashMap<String, (Vec<Option<Type>>, Option<Type>)>,
}

/// Template, instance name and the type bound to each parameter.
type Pending = (String, String, Vec<(String, Type)>);

#[derive(Default)]
struct State {
    templates: HashMap<String, Template>,
    instances: HashMap<String, String>,
    pending: Vec<Pending>,
    done: Vec<Item>,
    shapes: HashMap<String, Shape>,
    functions: HashMap<String, (Vec<Option<Type>>, Option<Type>)>,
    records: HashSet<String>,
}

fn named(name: &str) -> Type {
    Type::Named(name.into(), Vec::new())
}

fn signature(params: &[Param], result: Option<&Type>) -> (Vec<Option<Type>>, Option<Type>) {
    (
        params
            .iter()
            .filter(|p| p.name != "self")
            .map(|p| p.ty.clone())
            .collect(),
        result.cloned(),
    )
}

/// Split `&mut T` into its prefix and the inner spelling.
fn split_ref(name: &str) -> (&str, &str) {
    if let Some(inner) = name.strip_prefix("&mut ") {
        ("&mut ", inner.trim())
    } else if let Some(inner) = name.strip_prefix('&') {
        ("&", inner.trim())
    } else {
        ("", name)
    }
}

fn plain(ty: &Type) -> Type {
    match ty {
        Type::Named(name, args) if args.is_empty() && name.starts_with('&') => {
            type_from_source(split_ref(name).1)
        }
        other => other.clone(),
    }
}

fn spelling(ty: &Type) -> String {
    match ty {
        Type::Int => "int".into(),
        Type::Bool => "bool".into(),
        Type::Str => "string".into(),
        Type::Float => "float".into(),
        Type::Named(name, _) => name.clone(),
        other => format!("{other:?}"),
    }
}

fn mentions(ty: &Type, word: &str) -> bool {
    match ty {
        Type::Named(name, args) => {
            name.split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .any(|part| part == word)
                || args.iter().any(|arg| mentions(arg, word))
        }
        Type::Vec(inner) | Type::Option(inner) => mentions(inner, word),
        Type::Fn(args, result) => {
            args.iter().any(|arg| mentions(arg, word)) || mentions(result, word)
        }
        _ => false,
    }
}

pub(crate) fn expand(program: &mut Program) -> Check<()> {
    if !program
        .items
        .iter()
        .any(|item| matches!(item, Item::Class { members, .. } if marker(members).is_some()))
    {
        return Ok(());
    }
    let mut state = State::default();
    let mut declared = HashSet::new();
    let mut items = Vec::with_capacity(program.items.len());
    for item in std::mem::take(&mut program.items) {
        let name = match &item {
            Item::Class { name, .. } | Item::Struct { name, .. } | Item::Enum { name, .. } => {
                Some(name.clone())
            }
            Item::InvariantStruct(spec) => Some(spec.name.clone()),
            _ => None,
        };
        if let Some(name) = name {
            if name.starts_with(INSTANCE) || !declared.insert(name.clone()) {
                return Err(error(
                    Span::default(),
                    format!("reserved or duplicate type name `{name}`"),
                ));
            }
        }
        match item {
            Item::Class {
                name,
                mut members,
                span,
            } if marker(&members).is_some() => {
                let (raw, at) = marker(&members).unwrap();
                let variables = type_params(raw, at)?;
                members.remove(0);
                state.templates.insert(
                    name,
                    Template {
                        variables,
                        members,
                        span,
                    },
                );
            }
            other => items.push(other),
        }
    }
    for item in &items {
        match item {
            Item::Struct {
                name,
                generics: None,
                ..
            }
            | Item::Class { name, .. } => {
                state.records.insert(name.clone());
            }
            Item::Impl { target, span, .. } if state.templates.contains_key(target) => {
                return Err(error(
                    *span,
                    format!("declare the methods of generic class `{target}` inside its body"),
                ));
            }
            Item::Enum { variants, span, .. } => {
                for variant in variants {
                    let words = Type::Named(variant.clone(), Vec::new());
                    state.refuse_mention(&words, *span)?;
                }
            }
            Item::GenericFunction { span, .. } | Item::TypeAlias { span, .. } => {
                let text = format!("{item:?}");
                for name in state.templates.keys() {
                    if text
                        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                        .any(|word| word == name)
                    {
                        return Err(error(
                            *span,
                            format!("generic class `{name}` cannot be used in a generic function or type alias"),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    // Signatures first, so that calls in any order see concrete types.
    for item in &mut items {
        state.signatures(item, &[])?;
        state.record(item);
    }
    for item in &mut items {
        state.body(item, &[], None)?;
    }
    let mut i = 0;
    while i < state.pending.len() {
        let (template, instance, bindings) = state.pending[i].clone();
        let mut item = state.done[i].clone();
        state.body(&mut item, &bindings, Some((&template, &instance)))?;
        state.done[i] = item;
        i += 1;
    }
    items.extend(state.done);
    program.items = items;
    Ok(())
}

impl State {
    fn refuse_mention(&self, ty: &Type, span: Span) -> Check<()> {
        let mut names: Vec<_> = self.templates.keys().collect();
        names.sort();
        for name in names {
            if mentions(ty, name) {
                return Err(error(
                    span,
                    format!("generic class `{name}` is supported here only as a direct type or a reference to one"),
                ));
            }
        }
        Ok(())
    }

    fn ground(&self, ty: &Type, span: Span) -> Check<Type> {
        match ty {
            Type::Int | Type::Bool | Type::Str | Type::Float => Ok(ty.clone()),
            Type::Named(name, args)
                if args.is_empty()
                    && (self.records.contains(name) || name.starts_with(INSTANCE)) =>
            {
                Ok(ty.clone())
            }
            other => Err(error(
                span,
                format!(
                    "unsupported type argument `{}` for a generic class; use int, bool, string, float or a record",
                    spelling(other)
                ),
            )),
        }
    }

    fn instance(&mut self, template: &str, args: Vec<Type>, span: Span) -> Check<String> {
        let def = self.templates[template].clone();
        if args.len() != def.variables.len() {
            return Err(error(
                span,
                format!(
                    "`{template}` expects {} type arguments, got {}",
                    def.variables.len(),
                    args.len()
                ),
            ));
        }
        let args = args
            .iter()
            .map(|ty| self.ground(ty, span))
            .collect::<Check<Vec<_>>>()?;
        let key = format!(
            "{template}<{}>",
            args.iter().map(spelling).collect::<Vec<_>>().join(",")
        );
        if let Some(name) = self.instances.get(&key) {
            return Ok(name.clone());
        }
        if self.pending.len() >= MAX_INSTANCES {
            return Err(error(
                span,
                format!("generic class specialization limit ({MAX_INSTANCES}) exceeded"),
            ));
        }
        let name = format!("{INSTANCE}{}_{template}", self.pending.len());
        self.instances.insert(key, name.clone());
        let bindings: Vec<_> = def.variables.iter().cloned().zip(args).collect();
        let slot = self.pending.len();
        self.pending
            .push((template.to_owned(), name.clone(), bindings.clone()));
        let mut item = Item::Class {
            name: name.clone(),
            members: def.members,
            span: def.span,
        };
        self.done.push(item.clone());
        self.signatures(&mut item, &bindings)?;
        self.record(&item);
        self.done[slot] = item;
        Ok(name)
    }

    fn arguments(
        &mut self,
        raw: &str,
        bindings: &[(String, Type)],
        span: Span,
    ) -> Check<Vec<Type>> {
        type_list(raw, span)?
            .into_iter()
            .map(|arg| {
                let mut ty = type_from_source(arg);
                self.ty(&mut ty, bindings, span)?;
                Ok(ty)
            })
            .collect()
    }

    fn ty(&mut self, ty: &mut Type, bindings: &[(String, Type)], span: Span) -> Check<()> {
        if !bindings.is_empty() {
            *ty = types::resolve(ty, &types::Aliases::new(), bindings, span)?;
        }
        match ty {
            Type::Named(name, args) if args.is_empty() => {
                let (prefix, inner) = split_ref(name);
                let (prefix, inner) = (prefix.to_owned(), inner.to_owned());
                if self.templates.contains_key(&inner) {
                    return Err(error(
                        span,
                        format!(
                            "generic class `{inner}` needs type arguments, such as `{inner}<int>`"
                        ),
                    ));
                }
                if let Some((head, _)) = inner.split_once('<') {
                    let head = head.trim().to_owned();
                    if self.templates.contains_key(&head) {
                        let raw = &inner[inner.find('<').unwrap()..];
                        let args = self.arguments(raw, bindings, span)?;
                        let instance = self.instance(&head, args, span)?;
                        *ty = named(&format!("{prefix}{instance}"));
                        return Ok(());
                    }
                }
            }
            Type::Vec(inner) | Type::Option(inner) => return self.ty(inner, bindings, span),
            _ => {}
        }
        self.refuse_mention(ty, span)
    }

    fn optional(
        &mut self,
        ty: &mut Option<Type>,
        bindings: &[(String, Type)],
        span: Span,
    ) -> Check<()> {
        match ty {
            Some(ty) => self.ty(ty, bindings, span),
            None => Ok(()),
        }
    }

    fn params(&mut self, params: &mut [Param], bindings: &[(String, Type)]) -> Check<()> {
        for param in params {
            self.optional(&mut param.ty, bindings, param.span)?;
        }
        Ok(())
    }

    fn signatures(&mut self, item: &mut Item, bindings: &[(String, Type)]) -> Check<()> {
        match item {
            Item::Function {
                params,
                return_type,
                span,
                ..
            } => {
                self.params(params, bindings)?;
                self.optional(return_type, bindings, *span)
            }
            Item::Struct { fields, .. } => {
                for field in fields {
                    self.optional(&mut field.ty, bindings, field.span)?;
                }
                Ok(())
            }
            Item::Class { members, .. } => {
                for member in members {
                    match member {
                        ClassMember::Field(field) => {
                            self.optional(&mut field.ty, bindings, field.span)?
                        }
                        ClassMember::Constructor { params, .. } => self.params(params, bindings)?,
                        ClassMember::Method {
                            params,
                            return_type,
                            span,
                            ..
                        } => {
                            self.params(params, bindings)?;
                            self.optional(return_type, bindings, *span)?;
                        }
                    }
                }
                Ok(())
            }
            Item::Impl { items, .. } => {
                for item in items {
                    self.signatures(item, bindings)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn record(&mut self, item: &Item) {
        match item {
            Item::Function {
                name,
                params,
                return_type,
                ..
            } => {
                self.functions
                    .insert(name.clone(), signature(params, return_type.as_ref()));
            }
            Item::Struct { name, fields, .. } => {
                let shape = self.shapes.entry(name.clone()).or_default();
                for field in fields {
                    if let Some(ty) = &field.ty {
                        shape.fields.insert(field.name.clone(), ty.clone());
                    }
                }
            }
            Item::Class { name, members, .. } => {
                let shape = self.shapes.entry(name.clone()).or_default();
                for member in members {
                    match member {
                        ClassMember::Field(field) => {
                            if let Some(ty) = &field.ty {
                                shape.fields.insert(field.name.clone(), ty.clone());
                            }
                        }
                        ClassMember::Constructor { params, .. } => {
                            shape
                                .methods
                                .insert("new".into(), signature(params, Some(&named(name))));
                        }
                        ClassMember::Method {
                            name,
                            params,
                            return_type,
                            ..
                        } => {
                            shape
                                .methods
                                .insert(name.clone(), signature(params, return_type.as_ref()));
                        }
                    }
                }
            }
            Item::Impl { target, items, .. } => {
                let shape = self.shapes.entry(target.clone()).or_default();
                for item in items {
                    if let Item::Function {
                        name,
                        params,
                        return_type,
                        ..
                    } = item
                    {
                        shape
                            .methods
                            .insert(name.clone(), signature(params, return_type.as_ref()));
                    }
                }
            }
            _ => {}
        }
    }

    fn body(
        &mut self,
        item: &mut Item,
        bindings: &[(String, Type)],
        own: Option<(&str, &str)>,
    ) -> Check<()> {
        let walk = |state: &mut State,
                    owner: Option<&str>,
                    params: &[Param],
                    result: Option<&Type>,
                    body: &mut Block| {
            let mut locals = HashMap::new();
            if let Some(owner) = owner {
                locals.insert("self".to_owned(), named(owner));
            }
            for param in params {
                if let Some(ty) = &param.ty {
                    locals.insert(param.name.clone(), plain(ty));
                }
            }
            Walk {
                state,
                bindings,
                own,
                locals,
                result: result.cloned(),
            }
            .function(body)
        };
        match item {
            Item::Function {
                params,
                return_type,
                body,
                ..
            } => walk(self, None, params, return_type.as_ref(), body),
            Item::Stmt(stmt) => Walk {
                state: self,
                bindings,
                own,
                locals: HashMap::new(),
                result: None,
            }
            .stmt(stmt),
            Item::Class { name, members, .. } => {
                for member in members {
                    match member {
                        ClassMember::Field(_) => {}
                        ClassMember::Constructor { params, body, .. } => {
                            walk(self, Some(name), params, None, body)?
                        }
                        ClassMember::Method {
                            params,
                            return_type,
                            body,
                            ..
                        } => walk(self, Some(name), params, return_type.as_ref(), body)?,
                    }
                }
                Ok(())
            }
            Item::Impl { target, items, .. } => {
                for item in items {
                    if let Item::Function {
                        params,
                        return_type,
                        body,
                        ..
                    } = item
                    {
                        walk(self, Some(target), params, return_type.as_ref(), body)?;
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Bind the type variables that `declared` mentions to `actual`.
    fn unify(
        &self,
        def: &Template,
        declared: &Type,
        actual: &Type,
        found: &mut HashMap<String, Type>,
        span: Span,
    ) -> Check<()> {
        match (&plain(declared), actual) {
            (Type::Named(var, args), _) if args.is_empty() && def.variables.contains(var) => {
                match found.get(var) {
                    Some(known) if known != actual => Err(error(
                        span,
                        format!(
                            "type parameter `{var}` is both `{}` and `{}`",
                            spelling(known),
                            spelling(actual)
                        ),
                    )),
                    _ => {
                        found.insert(var.clone(), actual.clone());
                        Ok(())
                    }
                }
            }
            (Type::Vec(a), Type::Vec(b)) | (Type::Option(a), Type::Option(b)) => {
                self.unify(def, a, b, found, span)
            }
            (Type::Named(a, _), Type::Named(b, _)) => {
                let Some((head, _)) = a.split_once('<') else {
                    return Ok(());
                };
                let Some((_, template, bindings)) =
                    self.pending.iter().find(|(_, name, _)| name == b)
                else {
                    return Ok(());
                };
                if head.trim() != template {
                    return Ok(());
                }
                let raw = &a[a.find('<').unwrap()..];
                for (part, (_, value)) in type_list(raw, span)?.into_iter().zip(bindings) {
                    self.unify(def, &type_from_source(part), value, found, span)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

struct Walk<'a> {
    state: &'a mut State,
    bindings: &'a [(String, Type)],
    /// Template and instance whose body this is.
    own: Option<(&'a str, &'a str)>,
    locals: HashMap<String, Type>,
    result: Option<Type>,
}

impl Walk<'_> {
    fn function(&mut self, body: &mut Block) -> Check<()> {
        for stmt in &mut body.stmts {
            self.stmt(stmt)?;
        }
        if let Some(tail) = &mut body.tail {
            let expected = self.result.clone();
            self.expr(tail, expected.as_ref())?;
        }
        Ok(())
    }

    fn block(&mut self, body: &mut Block) -> Check<()> {
        let saved = self.locals.clone();
        for stmt in &mut body.stmts {
            self.stmt(stmt)?;
        }
        if let Some(tail) = &mut body.tail {
            self.expr(tail, None)?;
        }
        self.locals = saved;
        Ok(())
    }

    fn forget(&mut self, pattern: &Pattern) {
        match pattern {
            Pattern::Ident(name) => {
                self.locals.remove(name);
            }
            Pattern::Bind(name, inner) => {
                self.locals.remove(name);
                self.forget(inner);
            }
            Pattern::TupleStruct { elems, .. } | Pattern::Or(elems) | Pattern::Tuple(elems) => {
                elems.iter().for_each(|p| self.forget(p))
            }
            Pattern::Fields { fields, .. } => fields.iter().for_each(|(_, p)| self.forget(p)),
            _ => {}
        }
    }

    fn stmt(&mut self, stmt: &mut Stmt) -> Check<()> {
        let span = stmt.span();
        match stmt {
            Stmt::Let {
                name, ty, value, ..
            } => {
                self.state.optional(ty, self.bindings, span)?;
                let declared = ty.clone().filter(|t| *t != Type::Unknown);
                let expected = declared.clone().or_else(|| self.locals.get(name).cloned());
                if let Some(value) = value {
                    self.expr(value, expected.as_ref())?;
                }
                match declared.or_else(|| value.as_ref().and_then(|v| self.infer(v))) {
                    Some(found) => {
                        self.locals.insert(name.clone(), found);
                    }
                    None => {
                        self.locals.remove(name);
                    }
                }
                Ok(())
            }
            Stmt::Return {
                value: Some(value), ..
            } => {
                let expected = self.result.clone();
                self.expr(value, expected.as_ref())
            }
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                self.expr(cond, None)?;
                let saved = self.locals.clone();
                if let Some(p) = let_pattern {
                    self.forget(p);
                }
                self.block(then)?;
                self.locals = saved;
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
                self.expr(cond, None)?;
                let saved = self.locals.clone();
                if let Some(p) = let_pattern {
                    self.forget(p);
                }
                self.block(body)?;
                self.locals = saved;
                Ok(())
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                self.expr(iter, None)?;
                let saved = self.locals.clone();
                self.forget(pattern);
                if let Pattern::Ident(name) = pattern {
                    let item = match (&iter.kind, self.infer(iter)) {
                        (E::Range { .. }, _) => Some(Type::Int),
                        (_, Some(Type::Vec(item))) => Some(*item),
                        _ => None,
                    };
                    if let Some(item) = item {
                        self.locals.insert(name.clone(), item);
                    }
                }
                self.block(body)?;
                self.locals = saved;
                Ok(())
            }
            Stmt::Guard {
                cond,
                let_pattern,
                els,
                ..
            } => {
                self.expr(cond, None)?;
                self.block(els)?;
                if let Some(p) = let_pattern {
                    self.forget(p);
                }
                Ok(())
            }
            Stmt::Loop { body, .. }
            | Stmt::Defer { body, .. }
            | Stmt::Unsafe { body, .. }
            | Stmt::BlockStmt(body) => self.block(body),
            other => ast_walk::stmt_children_mut(other, &mut |e| self.expr(e, None)),
        }
    }

    fn shape(&self, ty: &Type) -> Option<&Shape> {
        match plain(ty) {
            Type::Named(name, args) if args.is_empty() => self.state.shapes.get(&name),
            _ => None,
        }
    }

    fn infer(&self, expr: &Expr) -> Option<Type> {
        Some(match &expr.kind {
            E::Literal(Literal::Int(_)) => Type::Int,
            E::Literal(Literal::Bool(_)) => Type::Bool,
            E::Literal(Literal::Str(_)) => Type::Str,
            E::Literal(Literal::Float(_)) => Type::Float,
            E::Ident(name) => self.locals.get(name)?.clone(),
            E::Cast { ty, .. } => ty.clone(),
            E::StructLit { name, .. } => named(name),
            E::Unary { op: UnOp::Not, .. } => Type::Bool,
            E::Unary { expr, .. } => self.infer(expr)?,
            E::Binary { op, lhs, rhs } => match op {
                BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
                | BinOp::And
                | BinOp::Or => Type::Bool,
                _ => self.infer(lhs).or_else(|| self.infer(rhs))?,
            },
            E::Array(items) => Type::Vec(Box::new(self.infer(items.first()?)?)),
            E::Index { base, .. } => match self.infer(base)? {
                Type::Vec(item) => *item,
                _ => return None,
            },
            E::Member {
                base,
                field,
                optional: false,
            } => self.shape(&self.infer(base)?)?.fields.get(field)?.clone(),
            E::Call { callee, .. } => match &callee.kind {
                E::Ident(name) => self.state.functions.get(name)?.1.clone()?,
                E::Path { segments } if segments.len() == 2 => self
                    .state
                    .shapes
                    .get(&segments[0])?
                    .methods
                    .get(&segments[1])?
                    .1
                    .clone()?,
                E::Member {
                    base,
                    field,
                    optional: false,
                } => {
                    let owner = self.infer(base)?;
                    if let Some(shape) = self.shape(&owner) {
                        return shape.methods.get(field)?.1.clone();
                    }
                    match (&owner, field.as_str()) {
                        (_, "to_string" | "to_owned") => Type::Str,
                        (Type::Str | Type::Vec(_), "len" | "byte_len" | "byte_at") => Type::Int,
                        (_, "clone") => owner,
                        _ => return None,
                    }
                }
                _ => return None,
            },
            E::Ternary { then, els, .. } => self.infer(then).or_else(|| self.infer(els))?,
            E::If { then, .. } => self.infer(then)?,
            E::Block(body) => self.infer(body.tail.as_ref()?)?,
            _ => return None,
        })
    }

    fn expected_instance(&self, template: &str, expected: Option<&Type>) -> Option<String> {
        let Type::Named(name, _) = plain(expected?) else {
            return None;
        };
        self.state
            .pending
            .iter()
            .any(|(t, instance, _)| t == template && *instance == name)
            .then_some(name)
    }

    fn construct(
        &mut self,
        template: &str,
        method: &str,
        args: &[Expr],
        explicit: Option<&str>,
        expected: Option<&Type>,
        span: Span,
    ) -> Check<String> {
        if let Some(raw) = explicit {
            let types = self.state.arguments(raw, self.bindings, span)?;
            return self.state.instance(template, types, span);
        }
        if let Some(instance) = self.expected_instance(template, expected) {
            return Ok(instance);
        }
        let def = self.state.templates[template].clone();
        let Some((params, _)) = def.entry(method) else {
            return Err(error(
                span,
                format!(
                    "generic class `{template}` has no constructor or static method `{method}`"
                ),
            ));
        };
        if params.len() != args.len() {
            return Err(error(
                span,
                format!(
                    "`{template}::{method}` expects {} arguments, got {}",
                    params.len(),
                    args.len()
                ),
            ));
        }
        let mut found = HashMap::new();
        for (param, arg) in params.iter().zip(args) {
            if let (Some(declared), Some(actual)) = (&param.ty, self.infer(arg)) {
                self.state
                    .unify(&def, declared, &actual, &mut found, arg.span)?;
            }
        }
        if let Some((own, instance)) = self.own {
            if own == template && found.len() < def.variables.len() {
                return Ok(instance.to_owned());
            }
        }
        let types = def
            .variables
            .iter()
            .map(|var| {
                found.get(var).cloned().ok_or_else(|| {
                    error(
                        span,
                        format!("cannot infer type parameter `{var}` of `{template}`; annotate the binding, as in `value: {template}<int> = ...`"),
                    )
                })
            })
            .collect::<Check<Vec<_>>>()?;
        self.state.instance(template, types, span)
    }

    fn expr(&mut self, expr: &mut Expr, expected: Option<&Type>) -> Check<()> {
        let span = expr.span;
        match &mut expr.kind {
            E::Call {
                callee,
                args,
                turbofish,
            } => {
                if let E::Path { segments } = &mut callee.kind {
                    if segments.len() == 2 && self.state.templates.contains_key(&segments[0]) {
                        for arg in args.iter_mut() {
                            self.expr(arg, None)?;
                        }
                        let instance = self.construct(
                            &segments[0],
                            &segments[1],
                            args,
                            turbofish.as_deref(),
                            expected,
                            span,
                        )?;
                        segments[0] = instance;
                        *turbofish = None;
                        return Ok(());
                    }
                }
                self.expr(callee, None)?;
                let params = match &callee.kind {
                    E::Ident(name) => self.state.functions.get(name).map(|s| s.0.clone()),
                    E::Path { segments } if segments.len() == 2 => self
                        .state
                        .shapes
                        .get(&segments[0])
                        .and_then(|s| s.methods.get(&segments[1]))
                        .map(|s| s.0.clone()),
                    E::Member { base, field, .. } => self
                        .infer(base)
                        .and_then(|owner| Some(self.shape(&owner)?.methods.get(field)?.0.clone())),
                    _ => None,
                }
                .unwrap_or_default();
                for (i, arg) in args.iter_mut().enumerate() {
                    self.expr(arg, params.get(i).and_then(Option::as_ref))?;
                }
                Ok(())
            }
            E::Path { segments } => match segments.first() {
                Some(head) if self.state.templates.contains_key(head) => Err(error(
                    span,
                    format!("generic class `{head}` must be constructed with a call"),
                )),
                _ => Ok(()),
            },
            E::StructLit {
                name,
                fields,
                spread,
            } => {
                let head = name.split("::<").next().unwrap_or(name).to_owned();
                if self.state.templates.contains_key(&head) {
                    return Err(error(
                        span,
                        format!("construct generic class `{head}` with `{head}::new(...)`"),
                    ));
                }
                for (field, value) in fields {
                    let ty = self
                        .state
                        .shapes
                        .get(name.as_str())
                        .and_then(|s| s.fields.get(field))
                        .cloned();
                    self.expr(value, ty.as_ref())?;
                }
                if let Some(spread) = spread {
                    self.expr(spread, None)?;
                }
                Ok(())
            }
            E::Assign { target, value, .. } => {
                self.expr(target, None)?;
                let ty = self.infer(target);
                self.expr(value, ty.as_ref())
            }
            E::Cast { expr, ty } => {
                self.state.ty(ty, self.bindings, span)?;
                self.expr(expr, None)
            }
            E::Block(body) => self.block(body),
            E::Match { scrutinee, arms } => {
                self.expr(scrutinee, None)?;
                for arm in arms {
                    let saved = self.locals.clone();
                    self.forget(&arm.pattern);
                    if let Some(guard) = &mut arm.guard {
                        self.expr(guard, None)?;
                    }
                    self.expr(&mut arm.body, expected)?;
                    self.locals = saved;
                }
                Ok(())
            }
            E::Closure { params, body } => {
                let saved = self.locals.clone();
                for param in params.iter() {
                    self.locals.remove(param);
                }
                self.expr(body, None)?;
                self.locals = saved;
                Ok(())
            }
            E::Ternary { cond, then, els } => {
                self.expr(cond, None)?;
                self.expr(then, expected)?;
                self.expr(els, expected)
            }
            E::If { cond, then, els } => {
                self.expr(cond, None)?;
                self.expr(then, expected)?;
                if let Some(els) = els {
                    self.expr(els, expected)?;
                }
                Ok(())
            }
            _ => children_mut(expr, &mut |child| self.expr(child, None)),
        }
    }
}
