//! Local vectors of two scalar fields. A checked row is stored as two adjacent
//! i64 slots, not a truncated bit-packed integer or a pair of unrelated owners.
//! This source pass never exposes the storage type. The existing vector
//! ownership pass verifies all translated moves, references, and cleanup.
mod map;

use super::{
    error, AssignOp, BinOp, Block, Check, Expr, ExprKind, Item, Literal, Pattern, Program, Span,
    Stmt, StrPart, Type, UnOp,
};
use crate::native_ir::vector::{
    pair::{Lane, Row},
    ELEMENT_BYTES, MAX_VECTOR_BYTES,
};
use std::collections::HashMap;

impl Row {
    fn encode(self, at: Span, fields: [Expr; 2]) -> [Expr; 2] {
        let [a, b] = fields;
        [self.encode_lane(0, a, at), self.encode_lane(1, b, at)]
    }

    fn encode_lane(self, lane: usize, value: Expr, at: Span) -> Expr {
        match self.0[lane] {
            Lane::Int => value,
            Lane::Bool => choice(value, number(1, at), number(0, at), at),
        }
    }

    fn decode(self, lane: usize, value: Expr, at: Span) -> Expr {
        match self.0[lane] {
            Lane::Int => value,
            Lane::Bool => binary(BinOp::Ne, value, number(0, at), at),
        }
    }
}

#[derive(Clone, Copy)]
struct Place {
    row: Row,
    owner: usize,
    borrowed: bool,
}

#[derive(Clone, Copy)]
struct ParamRow {
    row: Row,
    borrow: Option<bool>,
}

impl ParamRow {
    fn parse(ty: &Type) -> Option<Self> {
        if let Some(row) = Row::parse(ty) {
            return Some(Self { row, borrow: None });
        }
        let Type::Named(name, args) = ty else {
            return None;
        };
        if !args.is_empty() {
            return None;
        }
        let name = name.strip_prefix('&')?.trim_start();
        let (exclusive, base) = if let Some(base) = name.strip_prefix("mut ") {
            (true, base.trim_start())
        } else {
            (false, name)
        };
        let row = Row::parse(&mikasa_syntax::expr::type_from_source(base))?;
        Some(Self {
            row,
            borrow: Some(exclusive),
        })
    }

    fn lowered(self) -> Type {
        match self.borrow {
            None => Type::Vec(Box::new(Type::Int)),
            Some(false) => Type::Named("&Vec<int>".into(), Vec::new()),
            Some(true) => Type::Named("&mut Vec<int>".into(), Vec::new()),
        }
    }
}

struct Signature {
    params: Vec<Option<ParamRow>>,
    result: Option<Row>,
}

struct Lower<'a> {
    signatures: &'a HashMap<String, Signature>,
    result: Option<Row>,
    scopes: Vec<HashMap<String, Place>>,
    frozen: Vec<usize>,
    next: usize,
}

fn result_row(ty: Option<&Type>) -> (Option<Row>, Option<super::Effect>) {
    if let Some(ty) = ty {
        if let Some(row) = Row::parse(ty) {
            return (Some(row), None);
        }
        if matches!(ty, Type::Named(name, _) if name.contains("Vec<(")) {
            let mut underlying = Some(ty.clone());
            let effect = super::effect(&mut underlying);
            return (underlying.as_ref().and_then(Row::parse), effect);
        }
    }
    (None, None)
}

pub(super) fn has_signature(program: &Program) -> bool {
    program.items.iter().any(|item| match item {
        Item::Function {
            params,
            return_type,
            ..
        } => {
            result_row(return_type.as_ref()).0.is_some()
                || params
                    .iter()
                    .any(|p| p.ty.as_ref().and_then(ParamRow::parse).is_some())
        }
        _ => false,
    })
}

pub(super) fn lower(program: &mut Program) -> Check<()> {
    // Keep the source ABI until every caller and return has been checked.
    // Once normalized, a scalar Vec<int> and a pair vector necessarily have
    // the same machine type, so that information cannot be recovered later.
    let mut signatures = HashMap::new();
    for item in &mut program.items {
        if let Item::Function {
            name,
            params,
            return_type,
            ..
        } = item
        {
            let (result, effect) = result_row(return_type.as_ref());
            if result.is_none()
                && !params
                    .iter()
                    .any(|p| p.ty.as_ref().and_then(ParamRow::parse).is_some())
            {
                continue;
            }
            let source: Vec<_> = params
                .iter()
                .map(|p| p.ty.as_ref().and_then(ParamRow::parse))
                .collect();
            for (param, row) in params.iter_mut().zip(&source) {
                if let Some(row) = row {
                    param.ty = Some(row.lowered());
                }
            }
            if result.is_some() {
                *return_type = Some(match effect {
                    Some(super::Effect::Io) => Type::Named("IO<Vec<i64>>".into(), vec![]),
                    Some(super::Effect::Pure) => Type::Named("Pure<Vec<i64>>".into(), vec![]),
                    None => Type::Vec(Box::new(Type::Int)),
                });
            }
            signatures.insert(
                name.clone(),
                Signature {
                    params: source,
                    result,
                },
            );
        }
    }

    for item in &mut program.items {
        if let Item::Function {
            name, params, body, ..
        } = item
        {
            let signature = signatures.get(name);
            let result = signature.and_then(|sig| sig.result);
            let mut pass = Lower {
                signatures: &signatures,
                result,
                scopes: vec![HashMap::new()],
                frozen: Vec::new(),
                next: 0,
            };
            if let Some(signature) = signature {
                for (param, row) in params.iter().zip(&signature.params) {
                    if let Some(row) = row {
                        let owner = pass.fresh();
                        pass.bind(
                            param.name.clone(),
                            Place {
                                row: row.row,
                                owner,
                                borrowed: row.borrow.is_some(),
                            },
                        );
                    }
                }
            }
            pass.result_block(body, result)?;
        }
    }
    Ok(())
}

impl Lower<'_> {
    fn binding(&self, name: &str) -> Option<Place> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name))
            .copied()
    }

    fn bind(&mut self, name: String, value: Place) {
        self.scopes
            .last_mut()
            .expect("tuple lowering scope")
            .insert(name, value);
    }

    fn place(&self, e: &Expr) -> Option<Place> {
        match &e.kind {
            ExprKind::Ident(name) => self.binding(name),
            ExprKind::Unary {
                op: UnOp::Deref,
                expr,
            } => match &expr.kind {
                ExprKind::Ident(name) => self.binding(name).filter(|p| p.borrowed),
                _ => None,
            },
            _ => None,
        }
    }

    fn returned(&self, e: &Expr) -> Option<Row> {
        let ExprKind::Call {
            callee,
            turbofish: None,
            ..
        } = &e.kind
        else {
            return None;
        };
        let ExprKind::Ident(name) = &callee.kind else {
            return None;
        };
        self.signatures.get(name)?.result
    }

    fn arguments(&mut self, name: &str, args: &mut [Expr], at: Span) -> Check<()> {
        let Some(signature) = self.signatures.get(name) else {
            return Ok(());
        };
        if signature.params.len() != args.len() {
            return Err(error(
                at,
                "tuple vector boundary has the wrong number of arguments",
            ));
        }
        for (arg, row) in args.iter_mut().zip(&signature.params) {
            if let Some(row) = row {
                if let Some(exclusive) = row.borrow {
                    let source: &Expr = match &arg.kind {
                        ExprKind::Unary {
                            op: UnOp::Ref,
                            expr,
                        } if !exclusive => expr,
                        ExprKind::Unary {
                            op: UnOp::RefMut,
                            expr,
                        } if exclusive => expr,
                        _ => arg,
                    };
                    let place = self
                        .place(source)
                        .filter(|place| place.row == row.row)
                        .ok_or_else(|| {
                            error(at, "borrow requires a tuple vector of the exact row type")
                        })?;
                    if exclusive {
                        self.mutate(place, at)?;
                    }
                    // Preserve the explicit/implicit reference. The physical
                    // vector ownership pass enforces permissions and lowering.
                } else {
                    self.initialize(row.row, arg)?;
                }
            } else {
                self.expr(arg)?;
            }
        }
        Ok(())
    }

    fn mutate(&self, place: Place, at: Span) -> Check<()> {
        if self.frozen.contains(&place.owner) {
            return Err(error(
                at,
                "cannot change tuple vector while evaluating its operands",
            ));
        }
        Ok(())
    }

    fn operands<T>(&mut self, place: Place, f: impl FnOnce(&mut Self) -> Check<T>) -> Check<T> {
        self.frozen.push(place.owner);
        let result = f(self);
        self.frozen.pop();
        result
    }

    fn fresh(&mut self) -> usize {
        let next = self.next;
        self.next += 1;
        next
    }

    fn stash(&mut self, stmts: &mut Vec<Stmt>, value: Expr) -> Expr {
        let name = format!("<tuple vector temporary {}>", self.fresh());
        let at = value.span;
        stmts.push(Stmt::Let {
            name: name.clone(),
            mutable: false,
            ty: None,
            value: Some(value),
            span: at,
        });
        ident(name, at)
    }

    fn block(&mut self, body: &mut Block) -> Check<()> {
        self.result_block(body, None)
    }

    fn result_block(&mut self, body: &mut Block, expected: Option<Row>) -> Check<()> {
        self.scopes.push(HashMap::new());
        for stmt in &mut body.stmts {
            self.stmt(stmt)?;
        }
        if let Some(tail) = &mut body.tail {
            if let Some(row) = expected {
                self.initialize(row, tail)?;
            } else {
                self.expr(tail)?;
            }
        }
        self.scopes.pop();
        Ok(())
    }

    fn stmt(&mut self, stmt: &mut Stmt) -> Check<()> {
        let at = stmt.span();
        match stmt {
            Stmt::Let {
                name, ty, value, ..
            } => {
                let annotated = ty.as_ref().and_then(Row::parse);
                let current = self.binding(name);
                let source = value.as_ref().and_then(|value| self.place(value));
                if let Some(value) = value {
                    if let ExprKind::Unary {
                        op: UnOp::Ref | UnOp::RefMut,
                        expr,
                    } = &value.kind
                    {
                        if let Some(mut borrowed) = self.place(expr) {
                            if ty.is_some() || current.is_some() {
                                return Err(error(
                                    at,
                                    "give a tuple vector loan a fresh untyped binding",
                                ));
                            }
                            borrowed.borrowed = true;
                            self.bind(name.clone(), borrowed);
                            return Ok(());
                        }
                    }
                }
                let returned = value.as_ref().and_then(|value| self.returned(value));
                if let Some(row) = annotated
                    .or(current.map(|p| p.row))
                    .or(source.map(|p| p.row))
                    .or(returned)
                {
                    if (ty.is_some() && annotated != Some(row))
                        || current.is_some_and(|p| p.row != row || p.borrowed)
                    {
                        return Err(error(
                            at,
                            "a tuple vector cannot change its row type or replace a loan",
                        ));
                    }
                    let value = value
                        .as_mut()
                        .ok_or_else(|| error(at, "tuple vector needs an initializer"))?;
                    if let Some(place) = current {
                        self.mutate(place, at)?;
                        // Replacement evaluates the new owner before dropping
                        // the old one. It may consume that owner on the RHS.
                        self.initialize(row, value)?;
                    } else {
                        self.initialize(row, value)?;
                    }
                    if annotated.is_some() {
                        *ty = Some(Type::Vec(Box::new(Type::Int)));
                    }
                    if current.is_none() {
                        let owner = self.fresh();
                        self.bind(
                            name.clone(),
                            Place {
                                row,
                                owner,
                                borrowed: false,
                            },
                        );
                    }
                } else {
                    if let Some(value) = value {
                        self.expr(value)?;
                    }
                }
            }
            Stmt::Return { value, .. } => {
                if let Some(value) = value {
                    if let Some(row) = self.result {
                        self.initialize(row, value)?;
                    } else {
                        self.expr(value)?;
                    }
                }
            }
            Stmt::Yield { value, .. } => {
                if let Some(value) = value {
                    self.expr(value)?;
                }
            }
            Stmt::Expr(e) => {
                if let Some(row) = self.returned(e) {
                    self.initialize(row, e)?;
                } else {
                    self.expr(e)?;
                }
            }
            Stmt::IncDec { target: e, .. } => self.expr(e)?,
            Stmt::If {
                cond, then, els, ..
            } => {
                self.expr(cond)?;
                self.block(then)?;
                if let Some(other) = els {
                    self.stmt(other)?;
                }
            }
            Stmt::While { cond, body, .. } => {
                self.expr(cond)?;
                self.block(body)?;
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                self.expr(iter)?;
                self.scopes.push(HashMap::new());
                if let Pattern::Ident(name) = pattern {
                    if self.binding(name).is_some() {
                        return Err(error(at, "loop binding cannot shadow a tuple vector"));
                    }
                }
                self.block(body)?;
                self.scopes.pop();
            }
            Stmt::Loop { body, .. }
            | Stmt::BlockStmt(body)
            | Stmt::Unsafe { body, .. }
            | Stmt::Defer { body, .. } => self.block(body)?,
            Stmt::Guard { cond, els, .. } => {
                self.expr(cond)?;
                self.block(els)?;
            }
            Stmt::Contracts { span, .. } => {
                return Err(error(
                    *span,
                    "requires/ensures/ghost are not supported in native mode",
                ));
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
        }
        Ok(())
    }

    fn pair(&mut self, value: &mut Expr, row: Row) -> Check<[Expr; 2]> {
        let at = value.span;
        let ExprKind::Tuple(fields) = &mut value.kind else {
            return Err(error(at, "tuple vector elements require a pair literal"));
        };
        let [a, b] = fields.as_mut_slice() else {
            return Err(error(
                at,
                "tuple vector elements require exactly two scalar fields",
            ));
        };
        self.expr(a)?;
        self.expr(b)?;
        Ok(row.encode(at, [take(a), take(b)]))
    }

    fn initialize(&mut self, row: Row, expr: &mut Expr) -> Check<()> {
        let at = expr.span;
        if let Some(place) = self.place(expr) {
            if place.borrowed || place.row != row {
                return Err(error(
                    at,
                    "tuple vector move needs an owner with the same row type",
                ));
            }
            return self.mutate(place, at);
        }
        match &mut expr.kind {
            ExprKind::Array(items) => {
                let mut flat = Vec::with_capacity(items.len().saturating_mul(2));
                for item in items {
                    flat.extend(self.pair(item, row)?);
                }
                expr.kind = ExprKind::Array(flat);
                Ok(())
            }
            ExprKind::Call {
                callee,
                args,
                turbofish: None,
            } if args.is_empty()
                && matches!(&callee.kind, ExprKind::Path { segments } if segments.as_slice() == ["Vec", "new"]) =>
            {
                Ok(())
            }
            ExprKind::Call {
                callee,
                args,
                turbofish: None,
            } => {
                let ExprKind::Ident(name) = &callee.kind else {
                    return Err(error(at, "expected a call returning an owned tuple vector"));
                };
                if self.signatures.get(name).and_then(|sig| sig.result) != Some(row) {
                    return Err(error(
                        at,
                        "tuple vector return requires the exact source row type",
                    ));
                }
                self.arguments(name, args, at)
            }
            ExprKind::Block(block) => self.result_block(block, Some(row)),
            ExprKind::If {
                cond,
                then,
                els: Some(els),
            }
            | ExprKind::Ternary { cond, then, els } => {
                self.expr(cond)?;
                self.initialize(row, then)?;
                self.initialize(row, els)
            }
            _ => Err(error(
                at,
                "initialize a tuple vector with pair literals, Vec::new(), or a move",
            )),
        }
    }

    fn expr(&mut self, e: &mut Expr) -> Check<()> {
        let at = e.span;
        if self.place(e).is_some() || self.returned(e).is_some() {
            return Err(error(
                at,
                "a tuple vector or loan cannot escape its checked local",
            ));
        }
        match &mut e.kind {
            ExprKind::Member {
                base,
                field,
                optional: false,
            } => {
                if let ExprKind::Index {
                    base: receiver,
                    index,
                } = &mut base.kind
                {
                    if let Some(place) = self.place(receiver) {
                        let lane = field_index(field, at)?;
                        self.expr(index)?;
                        let mut stmts = Vec::new();
                        let index = self.stash(&mut stmts, take(index));
                        let get = indexed((**receiver).clone(), checked_index(index, lane, at), at);
                        e.kind = block(stmts, Some(place.row.decode(lane, get, at)), at).kind;
                        return Ok(());
                    }
                }
                if let Some((receiver, place)) = self.pop_value(base) {
                    let lane = field_index(field, at)?;
                    self.mutate(place, at)?;
                    let mut stmts = Vec::new();
                    // Storage order is reversed by pop; evaluate both before
                    // returning the selected field and never leave half a row.
                    let b = self.stash(&mut stmts, pop_unwrapped(receiver.clone(), at));
                    let a = self.stash(&mut stmts, pop_unwrapped(receiver, at));
                    let value = if lane == 0 { a } else { b };
                    e.kind = block(stmts, Some(place.row.decode(lane, value, at)), at).kind;
                    return Ok(());
                }
                self.expr(base)?;
            }
            ExprKind::Assign { target, value, op } => {
                if let Some(place) = self.place(target) {
                    if *op != AssignOp::Plain || place.borrowed {
                        return Err(error(
                            at,
                            "replace a tuple vector owner with plain assignment",
                        ));
                    }
                    self.mutate(place, at)?;
                    self.initialize(place.row, value)?;
                    return Ok(());
                }
                if let ExprKind::Index { base, index } = &mut target.kind {
                    if let Some(place) = self.place(base) {
                        if *op != AssignOp::Plain {
                            return Err(error(at, "assign a complete tuple row with ="));
                        }
                        self.mutate(place, at)?;
                        let (a, b, index) = self.operands(place, |pass| {
                            let [a, b] = pass.pair(value, place.row)?;
                            pass.expr(index)?;
                            Ok((a, b, take(index)))
                        })?;
                        let mut stmts = Vec::new();
                        let a = self.stash(&mut stmts, a);
                        let b = self.stash(&mut stmts, b);
                        let idx = self.stash(&mut stmts, index);
                        let receiver = (**base).clone();
                        stmts.extend([
                            Stmt::Expr(assign(
                                indexed(receiver.clone(), checked_index(idx.clone(), 0, at), at),
                                a,
                                at,
                            )),
                            Stmt::Expr(assign(
                                indexed(receiver, checked_index(idx, 1, at), at),
                                b,
                                at,
                            )),
                        ]);
                        e.kind = block(stmts, None, at).kind;
                        return Ok(());
                    }
                }
                self.expr(value)?;
                self.expr(target)?;
            }
            ExprKind::Call {
                callee,
                args,
                turbofish: None,
            } => {
                if matches!(&callee.kind, ExprKind::Ident(name) if name == "drop") {
                    if let [arg] = args.as_mut_slice() {
                        if let Some(place) = self.place(arg) {
                            self.mutate(place, at)?;
                            return Ok(()); // scalar pass rejects dropping a loan
                        }
                        if let Some(row) = self.returned(arg) {
                            return self.initialize(row, arg);
                        }
                    }
                }
                if let ExprKind::Ident(name) = &callee.kind {
                    if self.signatures.contains_key(name) {
                        return self.arguments(name, args, at);
                    }
                }
                if let ExprKind::Member {
                    base,
                    field,
                    optional: false,
                } = &callee.kind
                {
                    if let Some(place) = self.place(base) {
                        let base = (**base).clone();
                        match (field.as_str(), args.as_mut_slice()) {
                            (name @ ("map_put" | "map_has" | "map_get_or"), args) => {
                                *e = self.map_operation(place, base, name, args, at)?;
                            }
                            ("len", []) => {
                                e.kind = binary(
                                    BinOp::Div,
                                    method(base, "len", vec![], at),
                                    number(2, at),
                                    at,
                                )
                                .kind;
                            }
                            ("is_empty", []) => {}
                            ("push", [arg]) => {
                                self.mutate(place, at)?;
                                let [a, b] =
                                    self.operands(place, |pass| pass.pair(arg, place.row))?;
                                let mut stmts = Vec::new();
                                let a = self.stash(&mut stmts, a);
                                let b = self.stash(&mut stmts, b);
                                stmts.extend([
                                    Stmt::Expr(method(base.clone(), "push", vec![a], at)),
                                    Stmt::Expr(method(base, "push", vec![b], at)),
                                ]);
                                e.kind = block(stmts, None, at).kind;
                            }
                            ("pop", []) => {
                                self.mutate(place, at)?;
                                e.kind = block(
                                    vec![
                                        Stmt::Expr(method(base.clone(), "pop", vec![], at)),
                                        Stmt::Expr(method(base, "pop", vec![], at)),
                                    ],
                                    None,
                                    at,
                                )
                                .kind;
                            }
                            _ => {
                                return Err(error(
                                    at,
                                    "unsupported tuple vector method or arguments",
                                ))
                            }
                        }
                        return Ok(());
                    }
                }
                self.expr(callee)?;
                for arg in args {
                    self.expr(arg)?;
                }
            }
            ExprKind::Index { base, index } => {
                if self.place(base).is_some() {
                    return Err(error(
                        at,
                        "select a tuple vector element field with .0 or .1",
                    ));
                }
                self.expr(base)?;
                self.expr(index)?;
            }
            ExprKind::Call { callee, args, .. } => {
                self.expr(callee)?;
                for arg in args {
                    self.expr(arg)?;
                }
            }
            ExprKind::Member { base, .. }
            | ExprKind::Unary { expr: base, .. }
            | ExprKind::Cast { expr: base, .. }
            | ExprKind::Try { expr: base }
            | ExprKind::Closure { body: base, .. } => self.expr(base)?,
            ExprKind::Binary { lhs, rhs, .. }
            | ExprKind::Range {
                start: lhs,
                end: rhs,
                ..
            }
            | ExprKind::NullCoalesce { lhs, rhs } => {
                self.expr(lhs)?;
                self.expr(rhs)?;
            }
            ExprKind::If { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                if let Some(other) = els {
                    self.expr(other)?;
                }
            }
            ExprKind::Ternary { cond, then, els } => {
                self.expr(cond)?;
                self.expr(then)?;
                self.expr(els)?;
            }
            ExprKind::Array(items) | ExprKind::Tuple(items) => {
                for item in items {
                    self.expr(item)?;
                }
            }
            ExprKind::StructLit { fields, spread, .. } => {
                for (_, value) in fields {
                    self.expr(value)?;
                }
                if let Some(spread) = spread {
                    self.expr(spread)?;
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                self.expr(scrutinee)?;
                for arm in arms {
                    if let Some(guard) = &mut arm.guard {
                        self.expr(guard)?;
                    }
                    self.expr(&mut arm.body)?;
                }
            }
            ExprKind::Literal(Literal::Str(text)) => {
                for part in &mut text.parts {
                    if let StrPart::Expr(expr) = part {
                        self.expr(expr)?;
                    }
                }
            }
            ExprKind::Block(body) => self.block(body)?,
            _ => {}
        }
        Ok(())
    }

    fn pop_value(&self, e: &Expr) -> Option<(Expr, Place)> {
        let before_unwrap = method_with_no_args(e, "unwrap")?;
        let receiver = method_with_no_args(before_unwrap, "pop")?;
        Some((receiver.clone(), self.place(receiver)?))
    }
}

fn field_index(field: &str, at: Span) -> Check<usize> {
    match field {
        "0" => Ok(0),
        "1" => Ok(1),
        _ => Err(error(at, "tuple vector rows have only fields .0 and .1")),
    }
}

fn method_with_no_args<'a>(expr: &'a Expr, name: &str) -> Option<&'a Expr> {
    let ExprKind::Call {
        callee,
        args,
        turbofish: None,
    } = &expr.kind
    else {
        return None;
    };
    let ExprKind::Member {
        base,
        field,
        optional: false,
    } = &callee.kind
    else {
        return None;
    };
    (args.is_empty() && field == name).then_some(base.as_ref())
}

fn take(e: &mut Expr) -> Expr {
    std::mem::replace(e, number(0, e.span))
}
fn number(n: i64, at: Span) -> Expr {
    Expr::new(ExprKind::Literal(Literal::Int(n)), at)
}
fn ident(name: String, at: Span) -> Expr {
    Expr::new(ExprKind::Ident(name), at)
}

fn binary(op: BinOp, lhs: Expr, rhs: Expr, at: Span) -> Expr {
    Expr::new(
        ExprKind::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        },
        at,
    )
}

fn choice(cond: Expr, yes: Expr, no: Expr, at: Span) -> Expr {
    Expr::new(
        ExprKind::If {
            cond: Box::new(cond),
            then: Box::new(yes),
            els: Some(Box::new(no)),
        },
        at,
    )
}

fn assign(target: Expr, value: Expr, at: Span) -> Expr {
    Expr::new(
        ExprKind::Assign {
            op: AssignOp::Plain,
            target: Box::new(target),
            value: Box::new(value),
        },
        at,
    )
}

fn indexed(base: Expr, index: Expr, at: Span) -> Expr {
    Expr::new(
        ExprKind::Index {
            base: Box::new(base),
            index: Box::new(index),
        },
        at,
    )
}

fn checked_index(index: Expr, lane: usize, at: Span) -> Expr {
    // The logical index must fit before multiplying by the row width.
    // Map invalid indices to the existing vector bounds diagnostic, even
    // for i64::MIN/MAX, rather than overflowing the address calculation.
    let upper = i64::from(MAX_VECTOR_BYTES / (2 * ELEMENT_BYTES));
    let too_low = binary(BinOp::Lt, index.clone(), number(0, at), at);
    let too_high = binary(BinOp::Ge, index.clone(), number(upper, at), at);
    let invalid = binary(BinOp::Or, too_low, too_high, at);
    let offset = binary(BinOp::Mul, index, number(2, at), at);
    let physical = binary(BinOp::Add, offset, number(lane as i64, at), at);
    choice(invalid, number(-1, at), physical, at)
}

fn method(base: Expr, field: &str, args: Vec<Expr>, at: Span) -> Expr {
    let member = Expr::new(
        ExprKind::Member {
            base: Box::new(base),
            field: field.into(),
            optional: false,
        },
        at,
    );
    Expr::new(
        ExprKind::Call {
            callee: Box::new(member),
            args,
            turbofish: None,
        },
        at,
    )
}

fn pop_unwrapped(base: Expr, at: Span) -> Expr {
    method(method(base, "pop", vec![], at), "unwrap", vec![], at)
}

fn block(stmts: Vec<Stmt>, tail: Option<Expr>, at: Span) -> Expr {
    Expr::new(
        ExprKind::Block(Block {
            stmts,
            tail: tail.map(Box::new),
            span: at,
        }),
        at,
    )
}
