//! Nominal scalar records and tagged sums. Expand only after checking the
//! source-level names and arities. No packing, pointers, or host allocations
//! are part of the generated ABI.
use super::{error, Check};
use mikasa_syntax::{
    ast::Span,
    expr::{self, BinOp, Block, Expr, ExprKind as E, Literal, Pattern, Stmt, Type},
    program::{Item, Param, Program},
};
use std::collections::{HashMap, HashSet};

#[derive(Clone)]
enum Def {
    Record(Vec<(String, Type)>),
    Sum(Vec<(String, Option<Type>)>),
}
const MAX_LANES: usize = 65;
const MAX_DEPTH: usize = 32;

// Walk each declaration using its own bounded budget: do not construct a
// potentially exponential intermediate layout before testing its size.
fn flatten<'a>(
    name: &'a str,
    defs: &'a HashMap<String, Def>,
    stack: &mut Vec<&'a str>,
    lanes: &mut Vec<Type>,
    span: Span,
) -> Check<()> {
    if stack.contains(&name) {
        return Err(error(span, "recursive checked record layout"));
    }
    if stack.len() == MAX_DEPTH {
        return Err(error(span, "checked record nesting exceeds 32 levels"));
    }
    stack.push(name);
    match &defs[name] {
        Def::Record(fields) => {
            for (_, ty) in fields {
                match ty {
                    Type::Int | Type::Bool => lanes.push(ty.clone()),
                    Type::Named(n, args)
                        if args.is_empty() && matches!(defs.get(n), Some(Def::Record(_))) =>
                    {
                        flatten(n, defs, stack, lanes, span)?;
                    }
                    _ => {
                        return Err(error(
                            span,
                            "checked record fields must be int, bool or a checked record",
                        ))
                    }
                }
                if lanes.len() > MAX_LANES {
                    return Err(error(span, "checked record layout exceeds 65 scalar lanes"));
                }
            }
        }
        Def::Sum(variants) => {
            lanes.push(Type::Int);
            lanes.extend(variants.iter().filter_map(|(_, ty)| ty.clone()));
        }
    }
    stack.pop();
    Ok(())
}
fn lit(v: Literal, s: Span) -> Expr {
    Expr::new(E::Literal(v), s)
}
fn var(n: &str, s: Span) -> Expr {
    Expr::new(E::Ident(n.to_owned()), s)
}
fn named<'a>(t: Option<&'a Type>, defs: &HashMap<String, Def>) -> Option<&'a str> {
    if let Some(Type::Named(n, args)) = t {
        if args.is_empty() && defs.contains_key(n) {
            return Some(n);
        }
    }
    None
}
struct Pass<'a> {
    layouts: &'a HashMap<String, Vec<Type>>,
    defs: &'a HashMap<String, Def>,
    signatures: &'a HashMap<String, Vec<Option<String>>>,
    // None denotes an ordinary scalar; bindings never escape their block.
    env: HashMap<String, Option<(String, Vec<String>)>>,
    mutable: HashSet<String>,
    next: usize,
}
pub(super) fn lower(p: &mut Program) -> Check<bool> {
    let mut defs = HashMap::new();
    let mut declarations = Vec::new();
    for item in &p.items {
        let (n, d, s) = match item {
            Item::Struct {
                name,
                fields,
                generics: None,
                span,
            } => {
                let mut fs = vec![];
                for f in fields {
                    let Some(t) = &f.ty else {
                        return Err(error(f.span, "checked record fields require a type"));
                    };
                    if fs.iter().any(|(n, _)| n == &f.name) {
                        return Err(error(f.span, "duplicate record field"));
                    }
                    fs.push((f.name.clone(), t.clone()));
                }
                (name, Def::Record(fs), span)
            }
            Item::Enum {
                name,
                variants,
                span,
            } => {
                let mut vs = vec![];
                for v in variants {
                    let (id, ty) = if let Some((id, tail)) = v.split_once('(') {
                        let t = tail.strip_suffix(')').map(expr::type_from_source);
                        if !matches!(t, Some(Type::Int | Type::Bool)) {
                            return Err(error(*span, "checked variants accept one int or bool"));
                        }
                        (id, t)
                    } else if !v.contains('{') {
                        (v.as_str(), None)
                    } else {
                        return Err(error(*span, "named variant fields are not supported"));
                    };
                    if vs.iter().any(|(n, _)| n == id) {
                        return Err(error(*span, "duplicate enum variant"));
                    }
                    vs.push((id.to_string(), ty));
                }
                (name, Def::Sum(vs), span)
            }
            _ => continue,
        };
        if match &d {
            Def::Record(fields) => fields.is_empty() || fields.len() > MAX_LANES,
            Def::Sum(variants) => variants.is_empty() || variants.len() > 64,
        } {
            return Err(error(*s, "empty or oversized scalar ADT"));
        }
        declarations.push((n.clone(), *s));
        if defs.insert(n.clone(), d).is_some() {
            return Err(error(*s, "duplicate scalar ADT name"));
        }
    }
    if defs.is_empty() {
        return Ok(false);
    }
    let mut layouts = HashMap::new();
    for (name, span) in &declarations {
        let mut lanes = vec![];
        flatten(name, &defs, &mut vec![], &mut lanes, *span)?;
        layouts.insert(name.clone(), lanes);
    }
    let mut signatures = HashMap::new();
    for it in &p.items {
        if let Item::Function {
            name,
            params,
            return_type,
            span,
            ..
        } = it
        {
            if named(return_type.as_ref(), &defs).is_some() {
                return Err(error(*span, "returning named ADTs is not supported"));
            }
            signatures.insert(
                name.clone(),
                params
                    .iter()
                    .map(|p| named(p.ty.as_ref(), &defs).map(str::to_owned))
                    .collect(),
            );
        }
    }
    for it in &mut p.items {
        match it {
            Item::Function { params, body, .. } => {
                let mut pass = Pass {
                    layouts: &layouts,
                    defs: &defs,
                    signatures: &signatures,
                    env: HashMap::new(),
                    mutable: HashSet::new(),
                    next: 0,
                };
                for p in std::mem::take(params) {
                    if pass.env.contains_key(&p.name) {
                        return Err(error(p.span, "duplicate parameter"));
                    }
                    if let Some(n) = named(p.ty.as_ref(), &defs) {
                        let mut slots = vec![];
                        for ty in layouts[n].iter().cloned() {
                            let name = pass.fresh();
                            params.push(Param {
                                name: name.clone(),
                                ty: Some(ty),
                                span: p.span,
                            });
                            slots.push(name);
                        }
                        pass.env.insert(p.name, Some((n.to_owned(), slots)));
                    } else {
                        pass.env.insert(p.name.clone(), None);
                        params.push(p)
                    }
                }
                pass.block(body)?;
            }
            Item::Stmt(s) => return Err(error(s.span(), "use a function for checked ADT code")),
            _ => {}
        }
    }
    p.items.retain(
        |i| !matches!(i,Item::Struct{name,..}|Item::Enum{name,..} if defs.contains_key(name)),
    );
    Ok(true)
}

impl Pass<'_> {
    fn fresh(&mut self) -> String {
        self.next += 1;
        format!("<adt lane {}>", self.next)
    }
    fn width(&self, ty: &Type) -> usize {
        named(Some(ty), self.defs).map_or(1, |n| self.layouts[n].len())
    }
    // Project only from already evaluated locals or parameters; projecting
    // from an arbitrary constructor could discard sibling side effects.
    fn mutable_field(&self, e: &Expr) -> bool {
        let mut root = e;
        while let E::Member { base, .. } = &root.kind {
            root = base;
        }
        matches!(&root.kind, E::Ident(name) if self.mutable.contains(name))
    }
    fn projection<'a>(&'a self, e: &Expr) -> Option<(Option<&'a str>, &'a [String])> {
        let mut fields = vec![];
        let mut root = e;
        while let E::Member {
            base,
            field,
            optional: false,
        } = &root.kind
        {
            fields.push(field);
            root = base;
        }
        let E::Ident(id) = &root.kind else {
            return None;
        };
        let (n, slots) = self.env.get(id)?.as_ref()?;
        let mut name = Some(n.as_str());
        let mut slots = slots.as_slice();
        for f in fields.into_iter().rev() {
            let Def::Record(fs) = self.defs.get(name?)? else {
                return None;
            };
            let i = fs.iter().position(|(key, _)| key == f)?;
            let start: usize = fs[..i].iter().map(|(_, t)| self.width(t)).sum();
            let ty = &fs[i].1;
            slots = &slots[start..start + self.width(ty)];
            name = named(Some(ty), self.defs);
        }
        Some((name, slots))
    }
    fn kind(&self, e: &Expr) -> Option<String> {
        let n = match &e.kind {
            E::Ident(_) | E::Member { .. } => return self.projection(e)?.0.map(str::to_owned),
            E::StructLit { name, .. } => name,
            E::Call { callee, .. } => {
                if let E::Path { segments } = &callee.kind {
                    segments.first()?
                } else {
                    return None;
                }
            }
            E::Path { segments } => segments.first()?,
            _ => return None,
        };
        self.defs.contains_key(n).then(|| n.clone())
    }
    // Pairs (lane index, value) remain in source evaluation order.
    fn expand(&mut self, e: Expr, want: &str) -> Check<Vec<(usize, Expr)>> {
        let s = e.span;
        if self.kind(&e).as_deref() != Some(want) {
            return Err(error(s, format!("expected named value of type {want}")));
        }
        if let Some((_, slots)) = self.projection(&e) {
            return Ok(slots
                .iter()
                .enumerate()
                .map(|(i, n)| (i, var(n, s)))
                .collect());
        }
        match (&self.defs[want], e.kind) {
            (
                Def::Record(fs),
                E::StructLit {
                    fields,
                    spread: None,
                    ..
                },
            ) => {
                if fs.len() != fields.len() {
                    return Err(error(s, "incomplete record initializer"));
                }
                let mut seen = HashSet::new();
                let mut result = vec![];
                for (n, mut v) in fields {
                    let i = fs
                        .iter()
                        .position(|(f, _)| f == &n)
                        .ok_or_else(|| error(s, "unknown record field"))?;
                    if !seen.insert(i) {
                        return Err(error(s, "duplicate record field"));
                    }
                    let start: usize = fs[..i].iter().map(|(_, t)| self.width(t)).sum();
                    if let Some(child) = named(Some(&fs[i].1), self.defs) {
                        result.extend(
                            self.expand(v, child)?
                                .into_iter()
                                .map(|(j, v)| (start + j, v)),
                        );
                    } else {
                        self.expr(&mut v)?;
                        result.push((start, v));
                    }
                }
                Ok(result)
            }
            (Def::Sum(vs), k) => {
                let (path, mut args) = match k {
                    E::Call {
                        callee,
                        args,
                        turbofish: None,
                    } => (callee.kind, args),
                    k @ E::Path { .. } => (k, vec![]),
                    _ => return Err(error(s, "expected qualified enum constructor")),
                };
                let E::Path { segments } = path else {
                    return Err(error(s, "invalid variant"));
                };
                let [_, v] = segments.as_slice() else {
                    return Err(error(s, "invalid variant path"));
                };
                let tag = vs
                    .iter()
                    .position(|(n, _)| n == v)
                    .ok_or_else(|| error(s, "unknown enum variant"))?;
                if args.len() != usize::from(vs[tag].1.is_some()) {
                    return Err(error(s, "wrong variant payload arity"));
                }
                if let Some(e) = args.first_mut() {
                    self.expr(e)?
                }
                let mut vals = vec![(0, lit(Literal::Int(tag as i64), s))];
                for (i, (_, t)) in vs.iter().enumerate() {
                    if let Some(t) = t {
                        let val = if i == tag {
                            args.pop().unwrap()
                        } else {
                            lit(
                                if *t == Type::Bool {
                                    Literal::Bool(false)
                                } else {
                                    Literal::Int(0)
                                },
                                s,
                            )
                        };
                        vals.push((vals.len(), val));
                    }
                }
                Ok(vals)
            }
            _ => Err(error(s, "unsupported ADT constructor")),
        }
    }
    fn block(&mut self, b: &mut Block) -> Check<()> {
        let saved = self.env.clone();
        let saved_mutable = self.mutable.clone();
        for mut st in std::mem::take(&mut b.stmts) {
            if let Stmt::Guard {
                cond,
                let_pattern: Some(pattern),
                els,
                span,
            } = &mut st
            {
                let expanded = self.guard_let(cond, pattern, els, *span)?;
                b.stmts.extend(expanded);
                continue;
            }
            if let Stmt::Let {
                name,
                mutable,
                value,
                ty,
                span,
            } = &mut st
            {
                if let Some(n) = value.as_ref().and_then(|e| self.kind(e)) {
                    if self.env.contains_key(name)
                        || ty
                            .as_ref()
                            .is_some_and(|t| named(Some(t), self.defs) != Some(n.as_str()))
                    {
                        return Err(error(
                            *span,
                            "named binding must be fresh and of the constructed type",
                        ));
                    }
                    if *mutable {
                        self.mutable.insert(name.clone());
                    }
                    let types = self.layouts[&n].clone();
                    let mut slots = vec![String::new(); types.len()];
                    for (i, val) in self.expand(value.take().unwrap(), &n)? {
                        let slot = self.fresh();
                        b.stmts.push(Stmt::Let {
                            name: slot.clone(),
                            mutable: *mutable,
                            ty: Some(types[i].clone()),
                            value: Some(val),
                            span: *span,
                        });
                        slots[i] = slot;
                    }
                    self.env.insert(name.clone(), Some((n, slots)));
                    continue;
                }
                if matches!(self.env.get(name), Some(Some(_)))
                    || named(ty.as_ref(), self.defs).is_some()
                {
                    return Err(error(*span, "named binding requires matching initializer"));
                }
                if let Some(e) = value {
                    self.expr(e)?
                }
                self.env.insert(name.clone(), None);
            } else {
                self.stmt(&mut st)?
            }
            b.stmts.push(st);
        }
        if let Some(e) = &mut b.tail {
            self.expr(e)?
        }
        self.env = saved;
        self.mutable = saved_mutable;
        Ok(())
    }
    fn stmt(&mut self, s: &mut Stmt) -> Check<()> {
        match s {
            Stmt::Expr(e) | Stmt::IncDec { target: e, .. } => self.expr(e),
            Stmt::Return { value, .. } => {
                if let Some(e) = value {
                    self.expr(e)?
                }
                Ok(())
            }
            Stmt::If {
                cond,
                then,
                els,
                let_pattern: None,
                ..
            } => {
                self.expr(cond)?;
                self.block(then)?;
                if let Some(s) = els {
                    self.stmt(s)?
                }
                Ok(())
            }
            Stmt::Loop { body, .. } | Stmt::BlockStmt(body) => self.block(body),
            Stmt::While {
                cond,
                body,
                let_pattern: None,
                ..
            } => {
                self.expr(cond)?;
                self.block(body)
            }
            Stmt::For {
                pattern: Pattern::Ident(id),
                iter,
                body,
                span,
            } => {
                self.expr(iter)?;
                if self.env.contains_key(id) {
                    return Err(error(*span, "expected fresh loop binding"));
                }
                self.env.insert(id.clone(), None);
                self.block(body)?;
                self.env.remove(id);
                Ok(())
            }
            Stmt::Continue { .. } | Stmt::Break { .. } => Ok(()),
            Stmt::Defer { body, .. } => self.block(body),
            Stmt::Guard {
                cond,
                let_pattern: None,
                els,
                ..
            } => {
                self.expr(cond)?;
                self.block(els)
            }
            Stmt::Contracts { .. } => Ok(()),
            _ => Err(error(
                s.span(),
                "unsupported statement in checked named ADT program",
            )),
        }
    }
    fn guard_let(
        &mut self,
        cond: &Expr,
        pattern: &Pattern,
        els: &mut Block,
        span: Span,
    ) -> Check<Vec<Stmt>> {
        let n = self
            .kind(cond)
            .ok_or_else(|| error(span, "guard let needs a named enum scrutinee"))?;
        let Def::Sum(vs) = self.defs[&n].clone() else {
            return Err(error(span, "guard let needs an enum scrutinee"));
        };
        let Pattern::TupleStruct { name, elems } = pattern else {
            return Err(error(span, "guard let needs a variant pattern"));
        };
        let (owner, variant) = name
            .split_once("::")
            .ok_or_else(|| error(span, "qualify enum variant"))?;
        let tag = vs
            .iter()
            .position(|(k, _)| owner == n && k == variant)
            .ok_or_else(|| error(span, "wrong enum or unknown variant"))?;
        let mut slots = vec![];
        let mut stmts = vec![];
        let types = self.layouts[&n].clone();
        for (i, v) in self.expand(cond.clone(), &n)? {
            let slot = self.fresh();
            stmts.push(Stmt::Let {
                name: slot.clone(),
                mutable: false,
                ty: Some(types[i].clone()),
                value: Some(v),
                span,
            });
            slots.push(slot);
        }
        if let [Pattern::Ident(id)] = elems.as_slice() {
            if self.env.contains_key(id) || id.contains("::") {
                return Err(error(span, "guard let binding must be fresh"));
            }
            let payload = 1 + vs[..tag].iter().filter(|(_, t)| t.is_some()).count();
            let ty = vs[tag]
                .1
                .clone()
                .ok_or_else(|| error(span, "guard let variant has no payload"))?;
            stmts.push(Stmt::Let {
                name: id.clone(),
                mutable: false,
                ty: Some(ty),
                value: Some(var(&slots[payload], span)),
                span,
            });
            self.env.insert(id.clone(), None);
        } else if !elems.is_empty() {
            return Err(error(span, "guard let payload must be a name"));
        }
        self.block(els)?;
        let matches = Expr::new(
            E::Binary {
                op: BinOp::Eq,
                lhs: Box::new(var(&slots[0], span)),
                rhs: Box::new(lit(Literal::Int(tag as i64), span)),
            },
            span,
        );
        // Bind the payload only on the matching path by guarding the else first.
        // The payload load above is harmless for a scalar lane; the else exits.
        let binding = if matches!(elems.as_slice(), [Pattern::Ident(_)]) {
            stmts.pop()
        } else {
            None
        };
        let mut kept = stmts;
        kept.push(Stmt::If {
            cond: Expr::new(
                E::Unary {
                    op: expr::UnOp::Not,
                    expr: Box::new(matches),
                },
                span,
            ),
            let_pattern: None,
            then: els.clone(),
            els: None,
            span,
        });
        if let Some(binding) = binding {
            kept.push(binding);
        }
        Ok(kept)
    }
    fn expr(&mut self, e: &mut Expr) -> Check<()> {
        let s = e.span;
        if self.kind(e).is_some() {
            return Err(error(
                s,
                "named value requires a matching parameter, local or match",
            ));
        }
        if let Some((None, slots)) = self.projection(e) {
            *e = var(&slots[0], s);
            return Ok(());
        }
        match &mut e.kind {
            E::Member {
                base,
                optional: false,
                ..
            } => {
                if self.projection(base).is_some() {
                    return Err(error(s, "unknown record field"));
                }
                self.expr(base)
            }
            E::Match { scrutinee, arms } => {
                let n = self
                    .kind(scrutinee)
                    .ok_or_else(|| error(s, "expected named enum in match"))?;
                let Def::Sum(vs) = &self.defs[&n] else {
                    return Err(error(s, "expected enum in match"));
                };
                let mut slots = vec![];
                let mut stmts = vec![];
                let types = self.layouts[&n].clone();
                for (i, v) in self.expand(*scrutinee.clone(), &n)? {
                    let name = self.fresh();
                    stmts.push(Stmt::Let {
                        name: name.clone(),
                        mutable: false,
                        ty: Some(types[i].clone()),
                        value: Some(v),
                        span: s,
                    });
                    slots.push(name);
                }
                let mut choices = vec![];
                let mut seen = HashSet::new();
                for a in arms {
                    let Pattern::TupleStruct { name, elems } = &a.pattern else {
                        return Err(error(a.span, "use qualified variant arms"));
                    };
                    let (owner, variant) = name
                        .split_once("::")
                        .ok_or_else(|| error(a.span, "qualify enum variant"))?;
                    let tag = vs
                        .iter()
                        .position(|(k, _)| owner == n && k == variant)
                        .ok_or_else(|| error(a.span, "wrong enum or unknown variant"))?;
                    if !seen.insert(tag)
                        || a.guard.is_some()
                        || elems.len() != usize::from(vs[tag].1.is_some())
                    {
                        return Err(error(
                            a.span,
                            "duplicate, guarded, or wrong-arity variant arm",
                        ));
                    }
                    let mut bindings = vec![];
                    if let [pat] = elems.as_slice() {
                        match pat {
                            Pattern::Ident(id)
                                if !self.env.contains_key(id) && !id.contains("::") =>
                            {
                                let i = 1 + vs[..tag].iter().filter(|(_, t)| t.is_some()).count();
                                bindings.push(Stmt::Let {
                                    name: id.clone(),
                                    ty: vs[tag].1.clone(),
                                    mutable: false,
                                    value: Some(var(&slots[i], s)),
                                    span: s,
                                });
                            }
                            Pattern::Wildcard => {}
                            _ => {
                                return Err(error(
                                    a.span,
                                    "expected fresh binding or _ for payload",
                                ))
                            }
                        }
                    }
                    let mut arm = Block {
                        stmts: bindings,
                        tail: Some(Box::new(a.body.clone())),
                        span: a.span,
                    };
                    self.block(&mut arm)?;
                    choices.push((tag, Expr::new(E::Block(arm), a.span)));
                }
                if seen.len() != vs.len() {
                    return Err(error(s, "non-exhaustive enum match"));
                }
                let (_, mut value) = choices.pop().ok_or_else(|| error(s, "empty match"))?;
                while let Some((tag, body)) = choices.pop() {
                    let cond = Expr::new(
                        E::Binary {
                            op: BinOp::Eq,
                            lhs: Box::new(var(&slots[0], s)),
                            rhs: Box::new(lit(Literal::Int(tag as i64), s)),
                        },
                        s,
                    );
                    value = Expr::new(
                        E::Ternary {
                            cond: Box::new(cond),
                            then: Box::new(body),
                            els: Box::new(value),
                        },
                        s,
                    );
                }
                *e = Expr::new(
                    E::Block(Block {
                        stmts,
                        tail: Some(Box::new(value)),
                        span: s,
                    }),
                    s,
                );
                Ok(())
            }
            E::Call {
                callee,
                args,
                turbofish,
            } => {
                let sig = if let E::Ident(n) = &callee.kind {
                    self.signatures.get(n)
                } else {
                    None
                };
                if let Some(sig) = sig {
                    if sig.len() != args.len() || turbofish.is_some() {
                        return Err(error(s, "wrong call arity or type arguments"));
                    }
                    for (a, want) in std::mem::take(args).into_iter().zip(sig) {
                        if let Some(n) = want {
                            let lanes = self.expand(a, n)?;
                            if !lanes.iter().enumerate().all(|(i, (j, _))| i == *j) {
                                return Err(error(
                                    s,
                                    "bind reordered record literals to a local before passing them",
                                ));
                            }
                            args.extend(lanes.into_iter().map(|(_, v)| v));
                        } else {
                            let mut a = a;
                            self.expr(&mut a)?;
                            args.push(a)
                        }
                    }
                } else {
                    self.expr(callee)?;
                    for a in args {
                        self.expr(a)?
                    }
                }
                Ok(())
            }
            E::Binary { lhs, rhs, .. }
            | E::Range {
                start: lhs,
                end: rhs,
                ..
            } => {
                self.expr(lhs)?;
                self.expr(rhs)
            }
            E::Assign { target, value, op } => {
                if matches!(op, expr::AssignOp::Plain)
                    && self.mutable_field(target)
                    && matches!(self.projection(target), Some((None, slots)) if slots.len() == 1)
                {
                    let slot = self.projection(target).unwrap().1[0].clone();
                    **target = var(&slot, s);
                    return self.expr(value);
                }
                self.expr(target)?;
                self.expr(value)
            }
            E::Index {
                base: lhs,
                index: rhs,
            } => {
                self.expr(lhs)?;
                self.expr(rhs)
            }
            E::Unary { expr, .. } | E::Cast { expr, .. } => self.expr(expr),
            E::If { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                if let Some(e) = els {
                    self.expr(e)?
                }
                Ok(())
            }
            E::Ternary { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                self.expr(els)
            }
            E::Block(b) => self.block(b),
            E::Literal(Literal::Str(t)) => {
                for p in &mut t.parts {
                    if let expr::StrPart::Expr(e) = p {
                        self.expr(e)?
                    }
                }
                Ok(())
            }
            E::Literal(_) | E::Ident(_) | E::Path { .. } => Ok(()),
            E::Array(es) | E::Tuple(es) => {
                for e in es {
                    self.expr(e)?
                }
                Ok(())
            }
            _ => Err(error(
                s,
                "unsupported expression in checked named ADT program",
            )),
        }
    }
}
