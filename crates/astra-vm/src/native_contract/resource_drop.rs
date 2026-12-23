//! Checked lexical destruction of local scalar-field resources.
//! The checked backends see only scalar locals and ordinary function calls.
use super::{error, Check};
use mikasa_syntax::{
    ast::Span,
    expr::{Block, Expr, ExprKind as E, Literal, Stmt, StrPart, Type, UnOp},
    program::{Item, Param, Program, DROP_SELF_MARKER},
};
use std::collections::BTreeMap;

#[derive(Clone)]
struct Spec {
    fields: Vec<(String, Type)>,
    cleanup: String,
}
struct Owner {
    name: String,
    spec: Spec,
    slots: Vec<String>,
    live: bool,
}
struct Lower<'a> {
    specs: &'a BTreeMap<String, Spec>,
    scopes: Vec<Vec<Owner>>,
    loops: Vec<usize>,
    next: usize,
    destructor: bool,
}

pub(super) fn lower(program: &mut Program) -> Check<()> {
    let mut specs = BTreeMap::new();
    let mut helpers = Vec::new();
    for item in &program.items {
        let Item::Impl {
            trait_name: Some(trait_name),
            target,
            items,
            span,
        } = item
        else {
            continue;
        };
        if trait_name != "Drop" {
            continue;
        }
        let defs: Vec<_> = program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Struct {
                    name,
                    generics: None,
                    fields,
                    ..
                } if name == target => Some(fields),
                _ => None,
            })
            .collect();
        let [fields] = defs.as_slice() else {
            return Err(error(
                *span,
                "Drop needs a unique non-generic resource struct",
            ));
        };
        let mut mapped = Vec::new();
        for field in *fields {
            let Some(ty @ (Type::Int | Type::Bool)) = &field.ty else {
                return Err(error(field.span, "checked Drop fields must be int or bool"));
            };
            if mapped.iter().any(|(name, _)| name == &field.name) {
                return Err(error(field.span, "duplicate checked resource field"));
            }
            mapped.push((field.name.clone(), ty.clone()));
        }
        if mapped.is_empty() || mapped.len() > 8 {
            return Err(error(
                *span,
                "a checked resource requires one to eight scalar fields",
            ));
        }
        let [Item::Function {
            name,
            params,
            return_type,
            is_unsafe: false,
            body,
            span: method,
        }] = items.as_slice()
        else {
            return Err(error(
                *span,
                "Drop impl requires exactly one safe drop method",
            ));
        };
        if name != "drop"
            || !matches!(params.as_slice(), [Param { name, ty: Some(Type::Named(marker, args)), .. }] if name == "self" && marker == DROP_SELF_MARKER && args.is_empty())
            || !matches!(return_type, Some(Type::Unit))
        {
            return Err(error(*method, "checked Drop requires a non-generic impl Drop for Resource with func void drop(&mut self)"));
        }
        let spec = Spec {
            fields: mapped,
            cleanup: format!("<resource cleanup {}>", specs.len()),
        };
        if specs.insert(target.clone(), spec.clone()).is_some() {
            return Err(error(*span, "duplicate Drop impl"));
        }
        helpers.push((spec, body.clone(), *method));
    }
    if specs.is_empty() {
        return Ok(());
    }

    for item in &mut program.items {
        match item {
            Item::Function {
                name,
                params,
                return_type,
                body,
                span,
                ..
            } => {
                if name == "drop" {
                    return Err(error(
                        *span,
                        "drop is reserved in a checked resource program",
                    ));
                }
                if return_type
                    .iter()
                    .chain(params.iter().filter_map(|p| p.ty.as_ref()))
                    .any(|t| resource_type(t, &specs))
                {
                    return Err(error(
                        *span,
                        "checked resources cannot cross a function boundary",
                    ));
                }
                Lower::new(&specs, false).block(body)?;
            }
            Item::Trait { name, span, .. } if name == "Drop" => {
                return Err(error(
                    *span,
                    "checked Drop must name the built-in Rust Drop trait",
                ));
            }
            Item::Import { kind, span, .. }
                if matches!(&*kind, mikasa_syntax::program::ImportKind::Alias(name) if name == "Drop" || name == "drop")
                    || matches!(&*kind, mikasa_syntax::program::ImportKind::Items(names) if names.iter().any(|name| matches!(name.as_str(), "Drop" | "drop"))) =>
            {
                return Err(error(
                    *span,
                    "checked Drop cannot shadow the trait or explicit drop function",
                ));
            }
            Item::Stmt(stmt) => {
                let mut block = Block {
                    span: stmt.span(),
                    stmts: vec![stmt.clone()],
                    tail: None,
                };
                let mut lower = Lower::new(&specs, true);
                lower.block(&mut block)?;
                *stmt = block
                    .stmts
                    .pop()
                    .expect("top-level scalar statement was retained");
            }
            Item::Struct {
                name, fields, span, ..
            } if !specs.contains_key(name) => {
                if fields
                    .iter()
                    .filter_map(|f| f.ty.as_ref())
                    .any(|ty| resource_type(ty, &specs))
                {
                    return Err(error(
                        *span,
                        "checked resources cannot be nested in other types",
                    ));
                }
            }
            Item::Impl {
                trait_name,
                target,
                span,
                ..
            } if specs.contains_key(target) && trait_name.as_deref() != Some("Drop") => {
                return Err(error(
                    *span,
                    "checked resources do not support additional impl blocks",
                ));
            }
            _ => {}
        }
    }
    program.items.retain(|item| match item {
        Item::Struct { name, .. } => !specs.contains_key(name),
        Item::Impl {
            trait_name: Some(trait_name),
            target,
            ..
        } => trait_name != "Drop" || !specs.contains_key(target),
        _ => true,
    });

    for (spec, mut body, span) in helpers {
        let mut lower = Lower::new(&specs, true);
        let slots: Vec<_> = spec.fields.iter().map(|_| lower.temp()).collect();
        let params = spec
            .fields
            .iter()
            .zip(&slots)
            .map(|((_, ty), slot)| Param {
                name: slot.clone(),
                ty: Some(ty.clone()),
                span,
            })
            .collect();
        lower.scopes.push(vec![Owner {
            name: "self".into(),
            spec: spec.clone(),
            slots,
            live: true,
        }]);
        lower.block(&mut body)?;
        program.items.push(Item::Function {
            name: spec.cleanup,
            params,
            return_type: None,
            body,
            is_unsafe: false,
            span,
        });
    }
    Ok(())
}

fn resource_type(ty: &Type, specs: &BTreeMap<String, Spec>) -> bool {
    match ty {
        Type::Named(name, args) => {
            specs.contains_key(name) || args.iter().any(|t| resource_type(t, specs))
        }
        Type::Option(t) | Type::Vec(t) => resource_type(t, specs),
        Type::Fn(args, result) => args
            .iter()
            .chain(std::iter::once(result.as_ref()))
            .any(|t| resource_type(t, specs)),
        _ => false,
    }
}

impl<'a> Lower<'a> {
    fn new(specs: &'a BTreeMap<String, Spec>, destructor: bool) -> Self {
        Self {
            specs,
            scopes: Vec::new(),
            loops: Vec::new(),
            next: 0,
            destructor,
        }
    }

    fn temp(&mut self) -> String {
        let id = self.next;
        self.next += 1;
        format!("<resource local {id}>")
    }

    fn owner(&self, name: &str) -> Option<(usize, usize)> {
        self.scopes
            .iter()
            .enumerate()
            .rev()
            .find_map(|(scope, owners)| {
                owners
                    .iter()
                    .position(|o| o.name == name)
                    .map(|i| (scope, i))
            })
    }

    fn cleanup(&self, start: usize, span: Span) -> Vec<Stmt> {
        self.scopes[start..]
            .iter()
            .rev()
            .flatten()
            .filter(|o| o.live && o.name != "self")
            .map(|o| Stmt::Expr(call(o, span)))
            .collect()
    }

    fn block(&mut self, block: &mut Block) -> Check<()> {
        self.scopes.push(Vec::new());
        let mut rewritten = Vec::new();
        for stmt in std::mem::take(&mut block.stmts) {
            self.statement(stmt, &mut rewritten)?;
        }
        if let Some(tail) = &mut block.tail {
            // A standalone final drop call is often represented as a tail.
            if let Some(call) = self.explicit_drop(tail)? {
                **tail = call;
            } else {
                self.expr(tail)?;
            }
        }
        let cleanup = self.cleanup(self.scopes.len() - 1, block.span);
        if let Some(tail) = &mut block.tail {
            if !cleanup.is_empty() {
                let name = self.temp();
                let span = tail.span;
                let value = std::mem::replace(tail, Box::new(ident(name.clone(), span)));
                rewritten.push(bind(name, None, *value));
            }
        }
        rewritten.extend(cleanup);
        block.stmts = rewritten;
        self.scopes.pop();
        Ok(())
    }

    fn loop_block(&mut self, body: &mut Block) -> Check<()> {
        self.loops.push(self.scopes.len());
        self.block(body)?;
        self.loops.pop();
        Ok(())
    }

    fn explicit_drop(&mut self, e: &Expr) -> Check<Option<Expr>> {
        let E::Call {
            callee,
            args,
            turbofish: None,
        } = &e.kind
        else {
            return Ok(None);
        };
        let (
            E::Ident(drop),
            [Expr {
                kind: E::Ident(name),
                ..
            }],
        ) = (&callee.kind, args.as_slice())
        else {
            return Ok(None);
        };
        if drop != "drop" {
            return Ok(None);
        }
        let Some((scope, index)) = self.owner(name) else {
            return Ok(None);
        };
        if self.destructor || scope + 1 != self.scopes.len() {
            return Err(error(
                e.span,
                "drop the resource only in its declaring statement scope",
            ));
        }
        let owner = &mut self.scopes[scope][index];
        if !owner.live {
            return Err(error(e.span, "resource is already dropped"));
        }
        owner.live = false;
        Ok(Some(call(owner, e.span)))
    }

    fn statement(&mut self, mut stmt: Stmt, out: &mut Vec<Stmt>) -> Check<()> {
        let span = stmt.span();
        match &mut stmt {
            Stmt::Let {
                name, ty, value, ..
            } => {
                if self.owner(name).is_some() {
                    return Err(error(span, "cannot shadow or rebind a checked resource"));
                }
                if let Some(Expr {
                    kind:
                        E::StructLit {
                            name: constructor,
                            fields,
                            spread,
                        },
                    ..
                }) = value
                {
                    if let Some(spec) = self.specs.get(constructor) {
                        if self.destructor
                            || spread.is_some()
                            || fields.len() != spec.fields.len()
                            || ty
                                .as_ref()
                                .is_some_and(|t| *t != Type::Named(constructor.clone(), vec![]))
                        {
                            return Err(error(
                                span,
                                "checked resource needs a direct, complete local initializer",
                            ));
                        }
                        let mut slots = vec![String::new(); spec.fields.len()];
                        for (field, expr) in std::mem::take(fields) {
                            let Some(index) = spec.fields.iter().position(|(f, _)| f == &field)
                            else {
                                return Err(error(expr.span, "unknown checked resource field"));
                            };
                            if !slots[index].is_empty() {
                                return Err(error(
                                    expr.span,
                                    "duplicate resource initializer field",
                                ));
                            }
                            let mut expr = expr;
                            self.expr(&mut expr)?;
                            slots[index] = self.temp();
                            out.push(bind(
                                slots[index].clone(),
                                Some(spec.fields[index].1.clone()),
                                expr,
                            ));
                        }
                        self.scopes.last_mut().expect("resource scope").push(Owner {
                            name: name.clone(),
                            spec: spec.clone(),
                            slots,
                            live: true,
                        });
                        return Ok(());
                    }
                }
                if ty.as_ref().is_some_and(|t| resource_type(t, self.specs)) {
                    return Err(error(
                        span,
                        "checked resources require a direct local constructor",
                    ));
                }
                if let Some(e) = value {
                    self.expr(e)?;
                }
            }
            Stmt::Expr(expr) => {
                if let Some(call) = self.explicit_drop(expr)? {
                    *expr = call;
                } else {
                    self.expr(expr)?;
                }
            }
            Stmt::Return { value, .. } => {
                if let Some(e) = value {
                    self.expr(e)?;
                }
                let cleanup = self.cleanup(0, span);
                if !cleanup.is_empty() {
                    if let Some(e) = value.take() {
                        let name = self.temp();
                        out.push(bind(name.clone(), None, e));
                        *value = Some(ident(name, span));
                    }
                    out.extend(cleanup);
                }
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {
                let Some(&start) = self.loops.last() else {
                    return Err(error(span, "loop exit outside loop"));
                };
                out.extend(self.cleanup(start, span));
            }
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                if let_pattern.is_some() {
                    return Err(error(span, "if-let is outside checked resource scope"));
                }
                self.expr(cond)?;
                self.block(then)?;
                if let Some(els) = els {
                    let mut branch = Block {
                        stmts: vec![(**els).clone()],
                        tail: None,
                        span,
                    };
                    self.block(&mut branch)?;
                    **els = Stmt::BlockStmt(branch);
                }
            }
            Stmt::While {
                cond,
                let_pattern,
                body,
                ..
            } => {
                if let_pattern.is_some() {
                    return Err(error(span, "while-let is outside checked resource scope"));
                }
                self.expr(cond)?;
                self.loop_block(body)?;
            }
            Stmt::Loop { body, .. } => self.loop_block(body)?,
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                if !matches!(pattern, mikasa_syntax::expr::Pattern::Ident(name) if self.owner(name).is_none())
                {
                    return Err(error(span, "loop binding cannot shadow a checked resource"));
                }
                self.expr(iter)?;
                self.loop_block(body)?;
            }
            Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => self.block(body)?,
            Stmt::Guard { cond, els, .. } => {
                self.expr(cond)?;
                self.block(els)?;
            }
            Stmt::IncDec { target, .. } => self.target(target)?,
            _ => {
                return Err(error(
                    span,
                    "unsupported statement in checked resource scope",
                ))
            }
        }
        out.push(stmt);
        Ok(())
    }

    fn member(&self, e: &Expr) -> bool {
        matches!(&e.kind, E::Member { base, .. } if matches!(&base.kind, E::Ident(name) if self.owner(name).is_some()))
    }

    fn target(&mut self, e: &mut Expr) -> Check<()> {
        if self.member(e) {
            return Err(error(e.span, "checked resource fields are read-only"));
        }
        self.expr(e)
    }

    fn expr(&mut self, e: &mut Expr) -> Check<()> {
        let span = e.span;
        match &mut e.kind {
            E::Ident(name) if self.owner(name).is_some() => {
                return Err(error(
                    span,
                    "checked resource cannot move, escape, or be borrowed",
                ))
            }
            E::Member {
                base,
                field,
                optional,
            } => {
                if let E::Ident(name) = &base.kind {
                    if let Some((scope, index)) = self.owner(name) {
                        let o = &self.scopes[scope][index];
                        if !o.live {
                            return Err(error(span, "use of dropped resource"));
                        }
                        let index = o
                            .spec
                            .fields
                            .iter()
                            .position(|(f, _)| f == field)
                            .filter(|_| !*optional)
                            .ok_or_else(|| error(span, "unknown checked resource field"))?;
                        *e = ident(o.slots[index].clone(), span);
                        return Ok(());
                    }
                }
                self.expr(base)?;
            }
            E::Call { callee, args, .. } => {
                if self.destructor
                    && !matches!(&callee.kind, E::Ident(n) if matches!(n.as_str(), "print" | "println" | "eprint" | "eprintln"))
                {
                    return Err(error(
                        span,
                        "checked Drop bodies may only call console output builtins",
                    ));
                }
                self.expr(callee)?;
                for a in args {
                    self.expr(a)?;
                }
            }
            E::Unary { op, expr } => {
                if matches!(op, UnOp::Ref | UnOp::RefMut) && self.member(expr) {
                    return Err(error(span, "cannot borrow a checked resource field"));
                }
                self.expr(expr)?;
            }
            E::Assign { target, value, .. } => {
                self.target(target)?;
                self.expr(value)?;
            }
            E::Binary { lhs, rhs, .. } | E::NullCoalesce { lhs, rhs } => {
                self.expr(lhs)?;
                self.expr(rhs)?;
            }
            E::Index { base, index } => {
                self.expr(base)?;
                self.expr(index)?;
            }
            E::Range { start, end, .. } => {
                self.expr(start)?;
                self.expr(end)?;
            }
            E::Cast { expr, ty } => {
                if resource_type(ty, self.specs) {
                    return Err(error(span, "cannot cast to a checked resource"));
                }
                self.expr(expr)?;
            }
            E::Try { expr } => self.expr(expr)?,
            E::Array(items) | E::Tuple(items) => {
                for item in items {
                    self.expr(item)?;
                }
            }
            E::Ternary { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                self.expr(els)?;
            }
            E::If { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                if let Some(els) = els {
                    self.expr(els)?;
                }
            }
            E::Block(block) if block.stmts.is_empty() => {
                if let Some(tail) = &mut block.tail {
                    self.expr(tail)?;
                }
            }
            E::Match { scrutinee, arms } if !self.destructor => {
                use mikasa_syntax::expr::Pattern;
                self.expr(scrutinee)?;
                for arm in arms {
                    let Pattern::TupleStruct { name, elems } = &arm.pattern else {
                        return Err(error(span, "expected qualified variant in resource scope"));
                    };
                    if !name.contains("::")
                        || arm.guard.is_some()
                        || !elems.iter().all(|p| {
                            matches!(p, Pattern::Wildcard)
                                || matches!(p,Pattern::Ident(n) if self.owner(n).is_none())
                        })
                    {
                        return Err(error(
                            span,
                            "unsupported or shadowing variant arm in resource scope",
                        ));
                    }
                    self.expr(&mut arm.body)?;
                }
            }
            E::Block(_) | E::Closure { .. } | E::Match { .. } | E::Raw(_) => {
                return Err(error(
                    span,
                    "unsupported expression in checked resource scope",
                ));
            }
            E::StructLit {
                name,
                fields,
                spread,
            } => {
                if self.specs.contains_key(name) {
                    return Err(error(
                        span,
                        "checked resource construction must initialize a local binding",
                    ));
                }
                for (_, value) in fields {
                    self.expr(value)?;
                }
                if let Some(spread) = spread {
                    self.expr(spread)?;
                }
            }
            E::Literal(Literal::Str(data)) => {
                for p in &mut data.parts {
                    if let StrPart::Expr(inner) = p {
                        self.expr(inner)?;
                    }
                }
            }
            E::Path { .. } | E::Ident(_) | E::Literal(_) => {}
        }
        Ok(())
    }
}

fn ident(name: String, span: Span) -> Expr {
    Expr::new(E::Ident(name), span)
}

fn bind(name: String, ty: Option<Type>, expr: Expr) -> Stmt {
    Stmt::Let {
        name,
        mutable: false,
        ty,
        span: expr.span,
        value: Some(expr),
    }
}

fn call(owner: &Owner, span: Span) -> Expr {
    Expr::new(
        E::Call {
            callee: Box::new(ident(owner.spec.cleanup.clone(), span)),
            args: owner
                .slots
                .iter()
                .cloned()
                .map(|name| ident(name, span))
                .collect(),
            turbofish: None,
        },
        span,
    )
}
