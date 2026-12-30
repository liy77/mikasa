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
mod reflect;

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
                    Type::Int | Type::Bool | Type::Str | Type::Float => lanes.push(ty.clone()),
                    Type::Named(n, args)
                        if args.is_empty() && matches!(defs.get(n), Some(Def::Record(_))) =>
                    {
                        flatten(n, defs, stack, lanes, span)?;
                    }
                    _ => {
                        return Err(error(
                            span,
                            "checked record fields must be int, bool, str, f64 or a checked record",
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
            for (_, ty) in variants {
                match ty {
                    Some(Type::Named(n, args))
                        if args.is_empty() && matches!(defs.get(n), Some(Def::Record(_))) =>
                    {
                        flatten(n, defs, stack, lanes, span)?;
                    }
                    Some(other) => lanes.push(other.clone()),
                    None => {}
                }
            }
        }
    }
    stack.pop();
    Ok(())
}
fn encode_lane(ty: &Type, value: Expr, span: Span) -> Expr {
    if *ty == Type::Bool {
        Expr::new(
            E::Ternary {
                cond: Box::new(value),
                then: Box::new(lit(Literal::Int(1), span)),
                els: Box::new(lit(Literal::Int(0), span)),
            },
            span,
        )
    } else if *ty == Type::Str {
        // Only reached when `lower` admitted text lanes for direct codegen.
        super::ast_walk::call(super::NATIVE_TEXT_PACK, vec![value], span)
    } else {
        value
    }
}
fn decode_lane(ty: &Type, loaded: Expr, span: Span) -> Expr {
    match ty {
        Type::Bool => super::ast_walk::binary(BinOp::Ne, loaded, lit(Literal::Int(0), span), span),
        Type::Str => super::ast_walk::call(super::NATIVE_TEXT_UNPACK, vec![loaded], span),
        _ => loaded,
    }
}
/// Filler for the lanes of an inactive variant.
fn empty_lane(ty: &Type, span: Span) -> Expr {
    match ty {
        Type::Bool => lit(Literal::Bool(false), span),
        Type::Str => super::ast_walk::text("", span),
        _ => lit(Literal::Int(0), span),
    }
}

// A single integer lane already fits the scalar return ABI. Keep nominal
// checks in this pass but avoid allocating a vector just to read slot zero.
// Enums retain their tagged representation, even with no payload.
fn scalar_result(def: &Def, layout: &[Type]) -> bool {
    matches!(def, Def::Record(_)) && layout == [Type::Int]
}
fn result_type(def: &Def, layout: &[Type]) -> Type {
    if scalar_result(def, layout) {
        Type::Int
    } else {
        Type::Vec(Box::new(Type::Int))
    }
}

fn index_of(owner: &str, index: i64, span: Span) -> Expr {
    Expr::new(
        E::Index {
            base: Box::new(var(owner, span)),
            index: Box::new(lit(Literal::Int(index), span)),
        },
        span,
    )
}

struct Hoist<'a> {
    signatures: &'a HashMap<String, Signature>,
    scalars: super::order::Scalars,
    next: usize,
}

impl Hoist<'_> {
    fn fresh(&mut self) -> String {
        self.next += 1;
        format!("__named_call_{}", self.next - 1)
    }

    fn block(&mut self, block: &mut Block) {
        let mut stmts = Vec::new();
        for mut stmt in std::mem::take(&mut block.stmts) {
            self.stmt(&mut stmt, &mut stmts);
            stmts.push(stmt);
        }
        if let Some(tail) = &mut block.tail {
            self.expr(tail, &mut stmts, false);
        }
        block.stmts = stmts;
    }

    fn stmt(&mut self, stmt: &mut Stmt, prefix: &mut Vec<Stmt>) {
        let span = stmt.span();
        match stmt {
            Stmt::Let {
                value: Some(value), ..
            } => self.expr(value, prefix, true),
            Stmt::Expr(value)
            | Stmt::Return {
                value: Some(value), ..
            } => self.expr(value, prefix, false),
            Stmt::If {
                cond, then, els, ..
            } => {
                self.expr(cond, prefix, false);
                self.block(then);
                if let Some(els) = els {
                    // Calls of an `else if` run only when that branch is reached.
                    let mut inner = Vec::new();
                    self.stmt(els, &mut inner);
                    if !inner.is_empty() {
                        inner.push((**els).clone());
                        **els = super::order::single(inner, span);
                    }
                }
            }
            Stmt::While {
                cond,
                let_pattern,
                body,
                ..
            } => {
                self.block(body);
                if let_pattern.is_some() {
                    self.expr(cond, prefix, false);
                    return;
                }
                let mut head = Vec::new();
                self.expr(cond, &mut head, false);
                if !head.is_empty() {
                    *stmt = super::order::retested_loop(head, cond.clone(), body.clone(), span);
                }
            }
            Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
                self.block(body);
            }
            Stmt::For { iter, body, .. }
            | Stmt::Guard {
                cond: iter,
                els: body,
                ..
            } => {
                self.expr(iter, prefix, false);
                self.block(body);
            }
            _ => {}
        }
    }

    fn sequence(&mut self, mut operands: Vec<&mut Expr>, prefix: &mut Vec<Stmt>) {
        let mut order = super::order::Sequence::default();
        for operand in operands.iter_mut() {
            let mut moved = Vec::new();
            self.expr(operand, &mut moved, false);
            order.push(moved);
        }
        let next = &mut self.next;
        order.finish(
            operands,
            prefix,
            &mut || {
                *next += 1;
                format!("__named_call_{}", *next - 1)
            },
            &self.scalars,
        );
    }

    fn expr(&mut self, expr: &mut Expr, prefix: &mut Vec<Stmt>, root: bool) {
        let span = expr.span;
        match &mut expr.kind {
            E::Call { callee, args, .. } => {
                self.expr(callee, prefix, false);
                self.sequence(args.iter_mut().collect(), prefix);
                if root {
                    return;
                }
                let E::Ident(name) = &callee.kind else {
                    return;
                };
                if self
                    .signatures
                    .get(name)
                    .and_then(|sig| sig.result.as_ref())
                    .is_some()
                {
                    let temp = self.fresh();
                    prefix.push(Stmt::Let {
                        name: temp.clone(),
                        mutable: false,
                        ty: None,
                        value: Some(expr.clone()),
                        span,
                    });
                    *expr = var(&temp, span);
                }
            }
            E::Member { base, .. } => self.expr(base, prefix, false),
            E::Unary { expr, .. } | E::Cast { expr, .. } | E::Try { expr } => {
                self.expr(expr, prefix, false)
            }
            E::Binary {
                op: op @ (BinOp::And | BinOp::Or),
                lhs,
                rhs,
            } => {
                self.expr(lhs, prefix, false);
                let mut moved = Vec::new();
                self.expr(rhs, &mut moved, false);
                if !moved.is_empty() {
                    let slot = self.fresh();
                    *expr = super::order::short_circuit(
                        *op,
                        (**lhs).clone(),
                        moved,
                        (**rhs).clone(),
                        &slot,
                        prefix,
                        span,
                    );
                }
            }
            E::Binary { lhs, rhs, .. }
            | E::Index {
                base: lhs,
                index: rhs,
            } => self.sequence(vec![lhs, rhs], prefix),
            E::Assign { target, value, .. } => {
                self.expr(target, prefix, false);
                self.expr(value, prefix, true);
            }
            E::Match { scrutinee, arms } => {
                self.expr(scrutinee, prefix, true);
                for arm in arms {
                    // An arm runs only when chosen, so its calls stay inside it.
                    let mut inner = Vec::new();
                    self.expr(&mut arm.body, &mut inner, false);
                    if !inner.is_empty() {
                        let span = arm.body.span;
                        let tail = std::mem::replace(&mut arm.body, var("", span));
                        arm.body = Expr::new(
                            E::Block(Block {
                                stmts: inner,
                                tail: Some(Box::new(tail)),
                                span,
                            }),
                            span,
                        );
                    }
                }
            }
            E::Literal(Literal::Str(text)) => {
                let parts = text
                    .parts
                    .iter_mut()
                    .filter_map(|part| match part {
                        expr::StrPart::Expr(inner) => Some(inner.as_mut()),
                        _ => None,
                    })
                    .collect();
                self.sequence(parts, prefix);
            }
            E::StructLit { fields, .. } => {
                self.sequence(fields.iter_mut().map(|(_, v)| v).collect(), prefix);
            }
            E::Block(block) => self.block(block),
            _ => {}
        }
    }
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
/// `&Shape`: a record that is only read travels as its lanes, like a copy.
fn borrowed(ty: Option<&Type>, defs: &HashMap<String, Def>) -> Option<Type> {
    let Some(Type::Named(name, args)) = ty else {
        return None;
    };
    let mut name = name.strip_prefix('&')?.trim_start();
    if name.starts_with('\'') {
        name = name.split_once(' ')?.1.trim_start();
    }
    (args.is_empty() && defs.contains_key(name)).then(|| Type::Named(name.to_owned(), Vec::new()))
}
#[derive(Clone)]
struct Signature {
    /// Which parameters were written with `&`.
    borrowed: Vec<bool>,
    params: Vec<Option<String>>,
    result: Option<String>,
}

struct Pass<'a> {
    layouts: &'a HashMap<String, Vec<Type>>,
    defs: &'a HashMap<String, Def>,
    signatures: &'a HashMap<String, Signature>,
    debug_locations: &'a crate::debug_location::DebugLocations,
    // None denotes an ordinary scalar; bindings never escape their block.
    env: HashMap<String, Option<(String, Vec<String>)>>,
    mutable: HashSet<String>,
    reflect_enabled: bool,
    snapshots: HashMap<String, reflect::Snapshot>,
    next: usize,
    result: Option<String>,
}
pub(super) fn lower(p: &mut Program, native_text: bool) -> Check<bool> {
    let reflect_enabled = reflect::imports(p)?;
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
                        if !matches!(
                            t,
                            Some(Type::Int | Type::Bool | Type::Str | Type::Named(_, _)) | None
                        ) {
                            return Err(error(
                                *span,
                                "checked variants accept one int, bool, str, or checked record",
                            ));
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
        if reflect_enabled {
            return Err("checked reflection currently requires a concrete record".into());
        }
        return Ok(false);
    }
    let mut layouts = HashMap::new();
    for (name, span) in &declarations {
        let mut lanes = vec![];
        flatten(name, &defs, &mut vec![], &mut lanes, *span)?;
        if matches!(defs.get(name), Some(Def::Sum(_))) && lanes.contains(&Type::Float) {
            return Err(error(
                *span,
                "floating record fields cannot enter a checked packed enum",
            ));
        }
        layouts.insert(name.clone(), lanes);
    }
    let mut signatures = HashMap::new();
    for it in &mut p.items {
        if let Item::Function {
            name,
            params,
            return_type,
            ..
        } = it
        {
            let borrowed = params
                .iter_mut()
                .map(|p| {
                    let record = borrowed(p.ty.as_ref(), &defs);
                    let found = record.is_some();
                    if found {
                        p.ty = record;
                    }
                    found
                })
                .collect();
            signatures.insert(
                name.clone(),
                Signature {
                    borrowed,
                    params: params
                        .iter()
                        .map(|p| named(p.ty.as_ref(), &defs).map(str::to_owned))
                        .collect(),
                    result: named(return_type.as_ref(), &defs).map(str::to_owned),
                },
            );
        }
    }
    let debug_locations = crate::debug_location::DebugLocations::from_source(&p.source);
    let mut hoist = Hoist {
        signatures: &signatures,
        scalars: super::order::Scalars::of(&p.items),
        next: 0,
    };
    for item in &mut p.items {
        if let Item::Function { body, .. } = item {
            hoist.block(body);
        }
    }
    for it in &mut p.items {
        match it {
            Item::Function {
                params,
                body,
                return_type,
                name,
                ..
            } => {
                let returns = signatures.get(name).and_then(|sig| sig.result.clone());
                if returns.is_some() && name == "main" {
                    return Err(error(
                        body.span,
                        "main cannot return a checked record or enum",
                    ));
                }
                if let Some(result) = &returns {
                    if layouts[result].contains(&Type::Float) {
                        return Err(error(body.span, "packed record returns with f64 fields are not supported; keep the record local or pass it by value"));
                    }
                    if !native_text && layouts[result].contains(&Type::Str) {
                        return Err(error(
                            body.span,
                            "packed record returns with text fields need direct native codegen",
                        ));
                    }
                    *return_type = Some(result_type(&defs[result], &layouts[result]));
                }
                let mut pass = Pass {
                    layouts: &layouts,
                    defs: &defs,
                    signatures: &signatures,
                    debug_locations: &debug_locations,
                    env: HashMap::new(),
                    mutable: HashSet::new(),
                    reflect_enabled,
                    snapshots: HashMap::new(),
                    next: 0,
                    result: returns.clone(),
                };
                let lent = signatures[name.as_str()].borrowed.clone();
                for (index, p) in std::mem::take(params).into_iter().enumerate() {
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
                        let mut copies = Vec::new();
                        let mut prefix = Vec::new();
                        for slot in &slots {
                            let copy = pass.fresh();
                            prefix.push(Stmt::Let {
                                name: copy.clone(),
                                mutable: true,
                                ty: None,
                                value: Some(var(slot, p.span)),
                                span: p.span,
                            });
                            copies.push(copy);
                        }
                        body.stmts.splice(0..0, prefix);
                        if !lent[index] {
                            pass.mutable.insert(p.name.clone());
                        }
                        pass.env.insert(p.name, Some((n.to_owned(), copies)));
                    } else {
                        pass.env.insert(p.name.clone(), None);
                        params.push(p)
                    }
                }
                if returns.is_some() {
                    if let Some(tail) = body.tail.take() {
                        let span = tail.span;
                        body.stmts.push(Stmt::Return {
                            value: Some(*tail),
                            span,
                        });
                    }
                }
                pass.block(body)?;
            }
            // The first value of a changing static is a constant scalar store.
            Item::Stmt(Stmt::Expr(Expr {
                kind: E::Call { callee, .. },
                ..
            })) if matches!(&callee.kind, E::Ident(name) if name == mikasa_syntax::rust_forms::statics::STORE) =>
                {}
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
    fn pack_return(&mut self, value: Option<Expr>, result: &str, span: Span) -> Check<Expr> {
        let value = value.ok_or_else(|| error(span, "checked record return needs a value"))?;
        let lanes = self.expand(value, result)?;
        let types = self.layouts[result].clone();
        let mut fields = vec![Expr::new(E::Literal(Literal::Int(0)), span); types.len()];
        for (index, lane) in lanes {
            fields[index] = encode_lane(&types[index], lane, span);
        }
        if scalar_result(&self.defs[result], &types) {
            return Ok(fields.remove(0));
        }
        Ok(Expr::new(E::Array(fields), span))
    }

    fn result_lane(&self, record: &str, packed: &str, index: usize, span: Span) -> Expr {
        if scalar_result(&self.defs[record], &self.layouts[record]) {
            var(packed, span)
        } else {
            index_of(packed, index as i64, span)
        }
    }
    fn width(&self, ty: &Type) -> usize {
        named(Some(ty), self.defs).map_or(1, |n| self.layouts[n].len())
    }
    fn match_enum(&self, expr: &Expr) -> Option<String> {
        let E::Match { arms, .. } = &expr.kind else {
            return None;
        };
        let mut found = None;
        for arm in arms {
            let name = self.kind(&arm.body)?;
            if !matches!(self.defs.get(&name), Some(Def::Sum(_))) {
                return None;
            }
            if found.as_ref().is_some_and(|known| known != &name) {
                return None;
            }
            found = Some(name);
        }
        found
    }
    fn payload_width(&self, ty: &Option<Type>) -> usize {
        ty.as_ref().map_or(0, |ty| self.width(ty))
    }
    fn payload_start(&self, variants: &[(String, Option<Type>)], tag: usize) -> usize {
        1 + variants[..tag]
            .iter()
            .map(|(_, ty)| self.payload_width(ty))
            .sum::<usize>()
    }
    fn bind_payload(
        &mut self,
        id: &str,
        ty: &Type,
        slots: &[String],
        start: usize,
        span: Span,
        stmts: &mut Vec<Stmt>,
    ) -> Check<()> {
        if self.env.contains_key(id) || id.contains("::") {
            return Err(error(span, "expected fresh binding or _ for payload"));
        }
        if let Some(record) = named(Some(ty), self.defs) {
            let width = self.layouts[record].len();
            self.env.insert(
                id.to_string(),
                Some((record.to_string(), slots[start..start + width].to_vec())),
            );
            return Ok(());
        }
        stmts.push(Stmt::Let {
            name: id.to_string(),
            ty: Some(ty.clone()),
            mutable: false,
            value: Some(var(&slots[start], span)),
            span,
        });
        Ok(())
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
                if let E::Ident(name) = &callee.kind {
                    return self.signatures.get(name).and_then(|sig| sig.result.clone());
                }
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
    /// Resolve only a compiler-generated derive operation on its nominal receiver.
    /// Unlike the early inherent-method pass, this knows the actual record type,
    /// so many records may derive Clone, Eq, etc. in the same program.
    fn derive_call(&self, expr: &mut Expr, discard: bool) -> Check<()> {
        use crate::native_derives::symbol;
        let span = expr.span;
        let E::Call {
            callee,
            args,
            turbofish,
        } = &mut expr.kind
        else {
            return Ok(());
        };
        let (owner, method, receiver, debug) = match &mut callee.kind {
            E::Ident(name) if name == "dbg" && args.len() == 1 => {
                self.derive_call(&mut args[0], false)?;
                let Some(owner) = self.kind(&args[0]) else {
                    return Ok(());
                };
                (
                    owner,
                    if discard { "debug_site" } else { "dbg" }.to_string(),
                    None,
                    true,
                )
            }
            E::Member {
                base,
                field,
                optional: false,
            } if matches!(
                field.as_str(),
                "clone" | "copy" | "eq" | "ne" | "cmp" | "partial_cmp" | "hash" | "debug"
            ) =>
            {
                self.derive_call(base, false)?;
                let Some(owner) = self.kind(base) else {
                    return Ok(());
                };
                (owner, field.clone(), Some((**base).clone()), false)
            }
            E::Path { segments }
                if segments.len() == 2
                    && self.defs.contains_key(&segments[0])
                    && matches!(
                        segments[1].as_str(),
                        "clone" | "copy" | "eq" | "ne" | "cmp" | "partial_cmp" | "hash" | "debug"
                    ) =>
            {
                (segments[0].clone(), segments[1].clone(), None, false)
            }
            _ => return Ok(()),
        };
        if turbofish.is_some() {
            return Err(error(
                span,
                "native derived operations do not take type arguments",
            ));
        }
        if let Some(receiver) = receiver {
            args.insert(0, receiver);
        }
        let helper = symbol(&owner, if method == "ne" { "eq" } else { &method });
        if !self.signatures.contains_key(&helper) {
            return Err(error(
                span,
                format!("type {owner} has no native derive for {method}"),
            ));
        }
        for argument in args.iter_mut() {
            self.derive_call(argument, false)?;
        }
        let expected = if matches!(method.as_str(), "eq" | "ne" | "cmp" | "partial_cmp") {
            2
        } else {
            1
        };
        if args.len() != expected
            || args
                .iter()
                .any(|a| self.kind(a).as_deref() != Some(owner.as_str()))
        {
            return Err(error(
                span,
                format!("native derived {method} needs {expected} {owner} value(s)"),
            ));
        }
        if matches!(method.as_str(), "clone" | "copy") {
            // All verified fields are int/bool value lanes. The checked ADT
            // ABI already copies a lane by value; identity here is an exact
            // clone/copy, not an alias or a skipped user destructor.
            *expr = args.remove(0);
            return Ok(());
        }
        if debug {
            let label = self.debug_locations.site(callee.span);
            args.push(Expr::new(
                E::Literal(Literal::Str(expr::StrTemplate {
                    parts: vec![expr::StrPart::Lit(label)],
                })),
                span,
            ));
        }
        let call = Expr::new(
            E::Call {
                callee: Box::new(var(&helper, span)),
                args: std::mem::take(args),
                turbofish: None,
            },
            span,
        );
        *expr = if method == "ne" {
            Expr::new(
                E::Unary {
                    op: expr::UnOp::Not,
                    expr: Box::new(call),
                },
                span,
            )
        } else {
            call
        };
        Ok(())
    }

    fn derive_comparison(&self, expr: &mut Expr) -> Check<()> {
        use crate::native_derives::symbol;
        let E::Binary { op, lhs, rhs } = &mut expr.kind else {
            return Ok(());
        };
        if !matches!(
            op,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
        ) {
            return Ok(());
        }
        self.derive_call(lhs, false)?;
        self.derive_call(rhs, false)?;
        let (left, right) = (self.kind(lhs), self.kind(rhs));
        let owner = match (left, right) {
            (None, None) => return Ok(()),
            (Some(a), Some(b)) if a == b => a,
            _ => {
                return Err(error(
                    expr.span,
                    "native derived comparison requires matching nominal types",
                ))
            }
        };
        let equality = matches!(op, BinOp::Eq | BinOp::Ne);
        let helper = symbol(&owner, if equality { "eq" } else { "partial_cmp" });
        if !self.signatures.contains_key(&helper) {
            return Err(error(
                expr.span,
                format!("type {owner} has no required native comparison derive"),
            ));
        }
        let span = expr.span;
        let call = Expr::new(
            E::Call {
                callee: Box::new(var(&helper, span)),
                args: vec![(**lhs).clone(), (**rhs).clone()],
                turbofish: None,
            },
            span,
        );
        *expr = if equality {
            if *op == BinOp::Ne {
                Expr::new(
                    E::Unary {
                        op: expr::UnOp::Not,
                        expr: Box::new(call),
                    },
                    span,
                )
            } else {
                call
            }
        } else {
            Expr::new(
                E::Binary {
                    op: *op,
                    lhs: Box::new(call),
                    rhs: Box::new(lit(Literal::Int(0), span)),
                },
                span,
            )
        };
        Ok(())
    }

    // Pairs (lane index, value) remain in source evaluation order.
    fn expand(&mut self, mut e: Expr, want: &str) -> Check<Vec<(usize, Expr)>> {
        self.derive_call(&mut e, false)?;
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
                let payload = args.pop();
                let mut vals = vec![(0, lit(Literal::Int(tag as i64), s))];
                for (i, (_, t)) in vs.iter().enumerate() {
                    let Some(t) = t else { continue };
                    if i == tag {
                        let value = payload.clone().unwrap();
                        if let Some(child) = named(Some(t), self.defs) {
                            for (_, lane) in self.expand(value, child)? {
                                vals.push((vals.len(), lane));
                            }
                        } else {
                            let mut value = value;
                            self.expr(&mut value)?;
                            vals.push((vals.len(), value));
                        }
                    } else if let Some(child) = named(Some(t), self.defs) {
                        for ty in &self.layouts[child] {
                            vals.push((vals.len(), empty_lane(ty, s)));
                        }
                    } else {
                        vals.push((vals.len(), empty_lane(t, s)));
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
        let saved_snapshots = self.snapshots.clone();
        for mut st in std::mem::take(&mut b.stmts) {
            if self.snapshot(&st, &mut b.stmts)? {
                continue;
            }
            if matches!(&st, Stmt::Let { name, .. } if self.snapshots.contains_key(name)) {
                return Err(error(
                    st.span(),
                    "cannot shadow a checked reflection snapshot",
                ));
            }
            match &mut st {
                Stmt::Let {
                    value: Some(value), ..
                }
                | Stmt::Return {
                    value: Some(value), ..
                } => {
                    self.derive_call(value, false)?;
                }
                Stmt::Expr(expr) => {
                    if let E::Assign { value, .. } = &mut expr.kind {
                        self.derive_call(value, false)?;
                    } else {
                        self.derive_call(expr, true)?;
                    }
                }
                _ => {}
            }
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
            if let Stmt::Expr(expr) = &st {
                if let E::Assign {
                    target,
                    op: mikasa_syntax::expr::AssignOp::Plain,
                    value,
                } = &expr.kind
                {
                    if let E::Ident(name) = &target.kind {
                        if let Some(Some((record, slots))) = self.env.get(name).cloned() {
                            if !self.mutable.contains(name) {
                                return Err(error(
                                    expr.span,
                                    "cannot assign to an immutable record",
                                ));
                            }
                            let span = expr.span;
                            if self.kind(value).as_deref() != Some(record.as_str()) {
                                return Err(error(
                                    span,
                                    "assignment requires the same nominal record type",
                                ));
                            }
                            let lanes = if matches!(
                                &value.kind,
                                E::Call { callee, .. } if matches!(callee.kind, E::Ident(_))
                            ) {
                                let packed = self.fresh();
                                let mut call = (**value).clone();
                                self.rewrite_call(&mut call)?;
                                b.stmts.push(Stmt::Let {
                                    name: packed.clone(),
                                    mutable: false,
                                    ty: Some(result_type(
                                        &self.defs[&record],
                                        &self.layouts[&record],
                                    )),
                                    value: Some(call),
                                    span,
                                });
                                self.layouts[&record]
                                    .iter()
                                    .enumerate()
                                    .map(|(index, ty)| {
                                        let loaded =
                                            self.result_lane(&record, &packed, index, span);
                                        decode_lane(ty, loaded, span)
                                    })
                                    .collect::<Vec<_>>()
                            } else {
                                self.expand((**value).clone(), &record)?
                                    .into_iter()
                                    .map(|(_, lane)| lane)
                                    .collect()
                            };
                            for (slot, lane) in slots.into_iter().zip(lanes) {
                                b.stmts.push(Stmt::Expr(Expr::new(
                                    E::Assign {
                                        target: Box::new(var(&slot, span)),
                                        op: mikasa_syntax::expr::AssignOp::Plain,
                                        value: Box::new(lane),
                                    },
                                    span,
                                )));
                            }
                            continue;
                        }
                    }
                }
            }
            if let Stmt::Let {
                name,
                mutable,
                value,
                ty,
                span,
            } = &mut st
            {
                if let Some(n) = value
                    .as_ref()
                    .and_then(|e| self.kind(e).or_else(|| self.match_enum(e)))
                {
                    if matches!(&value.as_ref().unwrap().kind, E::Match { .. }) {
                        let mut matched = value.take().unwrap();
                        self.expr(&mut matched)?;
                        *value = Some(matched);
                    }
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
                    let packed_source = match &value.as_ref().unwrap().kind {
                        E::Call { callee, .. } => matches!(callee.kind, E::Ident(_)),
                        E::Block(_) | E::Ternary { .. } => true,
                        _ => false,
                    };
                    if packed_source {
                        let packed = self.fresh();
                        let mut call = value.take().unwrap();
                        if matches!(&call.kind, E::Call { .. }) {
                            self.rewrite_call(&mut call)?;
                        }
                        b.stmts.push(Stmt::Let {
                            name: packed.clone(),
                            mutable: false,
                            ty: Some(result_type(&self.defs[&n], &self.layouts[&n])),
                            value: Some(call),
                            span: *span,
                        });
                        let types = self.layouts[&n].clone();
                        let mut slots = vec![String::new(); types.len()];
                        for (index, ty) in types.iter().enumerate() {
                            let slot = self.fresh();
                            let loaded = self.result_lane(&n, &packed, index, *span);
                            let decoded = decode_lane(ty, loaded, *span);
                            b.stmts.push(Stmt::Let {
                                name: slot.clone(),
                                mutable: *mutable,
                                ty: Some(ty.clone()),
                                value: Some(decoded),
                                span: *span,
                            });
                            slots[index] = slot;
                        }
                        if *mutable {
                            self.mutable.insert(name.clone());
                        }
                        self.env.insert(name.clone(), Some((n, slots)));
                        continue;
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
        self.snapshots = saved_snapshots;
        Ok(())
    }
    fn stmt(&mut self, s: &mut Stmt) -> Check<()> {
        match s {
            Stmt::Expr(e) => {
                self.derive_call(e, true)?;
                self.expr(e)
            }
            Stmt::IncDec { target: e, .. } => self.expr(e),
            Stmt::Return { value, span } => {
                if let Some(result) = self.result.clone() {
                    let packed = self.pack_return(value.take(), &result, *span)?;
                    *value = Some(packed);
                } else if let Some(e) = value {
                    self.expr(e)?;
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
            let payload = self.payload_start(&vs, tag);
            let ty = vs[tag]
                .1
                .clone()
                .ok_or_else(|| error(span, "guard let variant has no payload"))?;
            self.bind_payload(id, &ty, &slots, payload, span, &mut stmts)?;
            if named(Some(&ty), self.defs).is_none() {
                self.env.insert(id.clone(), None);
            }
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
        let record_payload = elems.iter().any(
            |pat| matches!(pat, Pattern::Ident(id) if matches!(self.env.get(id), Some(Some(_)))),
        );
        let binding = if matches!(elems.as_slice(), [Pattern::Ident(_)]) && !record_payload {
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
    fn rewrite_call(&mut self, e: &mut Expr) -> Check<()> {
        let s = e.span;
        let E::Call {
            callee,
            args,
            turbofish,
        } = &mut e.kind
        else {
            return self.expr(e);
        };
        let sig = if let E::Ident(n) = &callee.kind {
            self.signatures.get(n).cloned()
        } else {
            None
        };
        let Some(sig) = sig else {
            return self.expr(e);
        };
        if sig.params.len() != args.len() || turbofish.is_some() {
            return Err(error(s, "wrong call arity or type arguments"));
        }
        for (index, (mut a, want)) in std::mem::take(args)
            .into_iter()
            .zip(&sig.params)
            .enumerate()
        {
            if let Some(n) = want {
                if let E::Unary {
                    op: expr::UnOp::Ref,
                    expr,
                } = &mut a.kind
                {
                    if sig.borrowed[index] {
                        a = (**expr).clone();
                    }
                }
                let lanes = self.expand(a, n)?;
                if !lanes.iter().enumerate().all(|(i, (j, _))| i == *j) {
                    return Err(error(
                        s,
                        "bind reordered record literals to a local before passing them",
                    ));
                }
                args.extend(lanes.into_iter().map(|(_, v)| v));
            } else {
                self.expr(&mut a)?;
                args.push(a);
            }
        }
        Ok(())
    }
    fn expr(&mut self, e: &mut Expr) -> Check<()> {
        if self.reflect_expr(e)? {
            return Ok(());
        }
        self.derive_call(e, false)?;
        self.derive_comparison(e)?;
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
                let Def::Sum(vs) = self.defs[&n].clone() else {
                    return Err(error(s, "expected enum in match"));
                };
                let mut slots = vec![];
                let mut stmts = vec![];
                let types = self.layouts[&n].clone();
                let lanes = if matches!(
                    &scrutinee.kind,
                    E::Call { callee, .. } if matches!(callee.kind, E::Ident(_))
                ) {
                    let packed = self.fresh();
                    let mut call = *scrutinee.clone();
                    self.rewrite_call(&mut call)?;
                    stmts.push(Stmt::Let {
                        name: packed.clone(),
                        mutable: false,
                        ty: Some(Type::Vec(Box::new(Type::Int))),
                        value: Some(call),
                        span: s,
                    });
                    types
                        .iter()
                        .enumerate()
                        .map(|(index, ty)| {
                            let loaded = index_of(&packed, index as i64, s);
                            let decoded = decode_lane(ty, loaded, s);
                            (index, decoded)
                        })
                        .collect()
                } else {
                    self.expand(*scrutinee.clone(), &n)?
                };
                for (i, v) in lanes {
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
                                let i = self.payload_start(&vs, tag);
                                let ty = vs[tag].1.clone().ok_or_else(|| {
                                    error(a.span, "expected fresh binding or _ for payload")
                                })?;
                                self.bind_payload(id, &ty, &slots, i, s, &mut bindings)?;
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
                    let mut arm_body = a.body.clone();
                    if let Some(result) = self.kind(&arm_body) {
                        if matches!(self.defs.get(&result), Some(Def::Sum(_))) {
                            arm_body = self.pack_return(Some(arm_body), &result, a.span)?;
                        }
                    }
                    let mut arm = Block {
                        stmts: bindings,
                        tail: Some(Box::new(arm_body)),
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
            E::Call { callee, args, .. } => {
                let sig = if let E::Ident(n) = &callee.kind {
                    self.signatures.get(n)
                } else {
                    None
                };
                if sig.is_some() {
                    self.rewrite_call(e)?;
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
