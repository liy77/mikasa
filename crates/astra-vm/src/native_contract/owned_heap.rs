//! Ownership for homogeneous heap vectors and by-value calls.
//!
//! Owners are tracked separately from the machine representation. Only a
//! local owner or vector-producing expression may be consumed. A move
//! clears its slot to the empty handle; partially moved paths must be
//! reinitialized before access.
//! Runtime drops run in reverse scope order, including control-flow exits.
//! The ordinary contract checker then checks the normalized borrow places.

use super::{
    effect, error, type_from_source, AssignOp, BinOp, Block, Check, Expr, ExprKind, Item, Literal,
    Pattern, Program, Span, Stmt, StrPart, Type, UnOp,
};
use std::collections::HashMap;

mod nested;
mod slices;

pub(crate) const PREFIX: &str = "__astra_vec_";
const TEMPORARY_PREFIX: &str = "<heap temporary ";

fn reserved(name: &str) -> bool {
    name.starts_with(PREFIX) || name.starts_with(TEMPORARY_PREFIX)
}

pub(crate) use crate::native_ir::vector::VecOp as Op;

impl Op {
    fn name(self) -> &'static str {
        match self {
            Self::NewInt => "__astra_vec_int_new",
            Self::NewBool => "__astra_vec_bool_new",
            Self::Len => "__astra_vec_len",
            Self::IsEmpty => "__astra_vec_is_empty",
            Self::Push => "__astra_vec_push",
            Self::Get => "__astra_vec_get",
            Self::Set => "__astra_vec_set",
            Self::Pop => "__astra_vec_pop",
            Self::PopUnwrap => "__astra_vec_pop_unwrap",
            Self::Drop => "__astra_vec_drop",
            Self::Clear => "__astra_vec_clear",
            Self::Truncate => "__astra_vec_truncate",
            Self::SwapRemove => "__astra_vec_swap_remove",
            Self::NewVecInt => "__astra_vec_nested_int_new",
            Self::NewVecBool => "__astra_vec_nested_bool_new",
            Self::NestedPush => "__astra_vec_nested_push",
            Self::ChildGet => "__astra_vec_child_get",
            Self::ChildLen => "__astra_vec_child_len",
            Self::NestedSet => "__astra_vec_nested_set",
            Self::NestedPop => "__astra_vec_nested_pop",
            Self::NestedTake => "__astra_vec_nested_take",
            Self::NestedSwap => "__astra_vec_nested_swap",
            Self::NestedClear => "__astra_vec_nested_clear",
            Self::NestedTruncate => "__astra_vec_nested_truncate",
            Self::NestedDrop => "__astra_vec_nested_drop",
        }
    }

    pub(crate) fn writes(self) -> bool {
        matches!(
            self,
            Self::Push
                | Self::Set
                | Self::Pop
                | Self::PopUnwrap
                | Self::Drop
                | Self::Clear
                | Self::Truncate
                | Self::SwapRemove
                | Self::NestedPush
                | Self::NestedSet
                | Self::NestedPop
                | Self::NestedTake
                | Self::NestedSwap
                | Self::NestedClear
                | Self::NestedTruncate
                | Self::NestedDrop
        )
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Int,
    Bool,
    VecInt,
    VecBool,
}

impl Kind {
    fn optional(ty: Option<&Type>, at: Span) -> Check<Option<Self>> {
        ty.map(|ty| Self::of(ty, at))
            .transpose()
            .map(Option::flatten)
    }

    fn of(ty: &Type, at: Span) -> Check<Option<Self>> {
        use Type as T;
        let T::Vec(item) = ty else { return Ok(None) };
        match &**item {
            T::Int => Ok(Some(Self::Int)),
            T::Bool => Ok(Some(Self::Bool)),
            T::Vec(child) if **child == T::Int => Ok(Some(Self::VecInt)),
            T::Vec(child) if **child == T::Bool => Ok(Some(Self::VecBool)),
            _ => Err(error(
                at,
                "heap ownership supports int or bool elements and a maximum vector depth of two",
            )),
        }
    }

    fn new_op(self) -> Op {
        match self {
            Self::Int => Op::NewInt,
            Self::Bool => Op::NewBool,
            Self::VecInt => Op::NewVecInt,
            Self::VecBool => Op::NewVecBool,
        }
    }

    fn native(self) -> Type {
        Type::Vec(Box::new(match self {
            Self::Int => Type::Int,
            Self::Bool => Type::Bool,
            Self::VecInt => Type::Vec(Box::new(Type::Int)),
            Self::VecBool => Type::Vec(Box::new(Type::Bool)),
        }))
    }

    fn reference_kind(self) -> bool {
        matches!(self, Self::Int | Self::Bool)
    }

    fn with_effect(self, output: Option<super::Effect>) -> Type {
        let wrapper = match output {
            Some(super::Effect::Pure) => "Pure",
            Some(super::Effect::Io) => "IO",
            None => return self.native(),
        };
        debug_assert!(self.reference_kind());
        let element = if self == Self::Int { "i64" } else { "bool" };
        Type::Named(format!("{wrapper}<Vec<{element}>>"), vec![])
    }
}

#[derive(Clone, Copy)]
enum Parameter {
    Scalar,
    Owned(Kind),
    Shared(Kind),
    Exclusive(Kind),
}

impl Parameter {
    fn vector_type(ty: Option<&Type>) -> bool {
        matches!(ty, Some(Type::Vec(_)))
            || matches!(ty, Some(Type::Named(name, _)) if name.starts_with('&') && name.contains("Vec<"))
    }

    fn parse(ty: Option<&Type>, at: Span) -> Check<Self> {
        if let Some(kind) = Kind::optional(ty, at)? {
            return Ok(Self::Owned(kind));
        }
        let Some(Type::Named(name, _)) = ty else {
            return Ok(Self::Scalar);
        };
        let Some(reference) = name.strip_prefix('&') else {
            return Ok(Self::Scalar);
        };
        let reference = reference.trim_start();
        let readonly = reference
            .strip_prefix("mut ")
            .unwrap_or(reference)
            .trim_start();
        if !readonly.starts_with("Vec<") {
            return Ok(Self::Scalar);
        }
        let kind = Kind::of(&type_from_source(readonly), at)?
            .ok_or_else(|| error(at, "invalid vector reference type"))?;
        if !kind.reference_kind() {
            return Err(error(
                at,
                "vector references support only Vec<int> and Vec<bool>",
            ));
        }
        Ok(if readonly == reference {
            Self::Shared(kind)
        } else {
            Self::Exclusive(kind)
        })
    }
}

#[derive(Clone, Copy)]
enum Binding {
    Slice(usize),
    Scalar,
    Owner(usize),
    Loan(usize),
    SharedParameter(usize),
    ExclusiveParameter(usize),
}

struct Owner {
    name: String,
    mutable: bool,
    kind: Kind,
}

#[derive(Default)]
struct Scope {
    names: HashMap<String, Binding>,
    owners: Vec<usize>,
}

struct Loop {
    first_scope: usize,
    again: Vec<bool>,
    breaks: Vec<Vec<bool>>,
}

struct Boundary {
    projection: Option<crate::lifetimes::Projection>,
    params: Vec<Parameter>,
    result: Option<Kind>,
    borrows: bool,
}

struct Lower<'a> {
    boundaries: &'a HashMap<String, Boundary>,
    result: Option<Kind>,
    writeback: Option<String>,
    scopes: Vec<Scope>,
    owners: Vec<Owner>,
    slices: Vec<slices::View>,
    live: Vec<bool>,
    loops: Vec<Loop>,
    frozen: Vec<usize>,
    next: usize,
    reachable: bool,
    value_depth: usize,
}

pub(super) fn lower(program: &mut Program) -> Check<bool> {
    let local_vectors = program.items.iter().any(|item| match item {
        Item::Function { body, .. } => has_vector(body),
        Item::Stmt(s) => stmt_has_vector(s),
        _ => false,
    });
    if local_vectors || super::tuple_vector::has_signature(program) {
        super::tuple_vector::lower(program)?;
    }
    let mut boundaries = HashMap::new();
    for item in &program.items {
        if let Item::Function {
            name,
            params,
            return_type,
            span,
            ..
        } = item
        {
            // Return effects are checked later, but ownership must see the
            // actual ABI type before any body is normalized.
            let mut actual = return_type.clone();
            effect(&mut actual);
            let projection = if matches!(&actual,Some(Type::Named(n,_)) if n==crate::lifetimes::PROJECTION)
            {
                let Item::Function { body, .. } = item else {
                    unreachable!()
                };
                Some(
                    crate::lifetimes::projection_bounds(body, params)
                        .ok_or_else(|| error(*span, "invalid slice projection body"))?,
                )
            } else {
                None
            };
            let result = match Parameter::parse(actual.as_ref(), *span)? {
                Parameter::Scalar => None,
                Parameter::Owned(kind) => Some(kind),
                Parameter::Shared(_) | Parameter::Exclusive(_) => {
                    return Err(error(*span, "a vector reference cannot be returned"))
                }
            };
            if result.is_none() && !params.iter().any(|p| Parameter::vector_type(p.ty.as_ref())) {
                continue;
            }
            let kinds = params
                .iter()
                .map(|p| Parameter::parse(p.ty.as_ref(), p.span))
                .collect::<Check<Vec<_>>>()?;
            if result.is_none() && kinds.iter().all(|p| matches!(p, Parameter::Scalar)) {
                continue;
            }
            if name == "main" {
                return Err(error(
                    *span,
                    "checked main cannot accept or return a heap vector",
                ));
            }
            let borrows = kinds
                .iter()
                .any(|p| matches!(p, Parameter::Shared(_) | Parameter::Exclusive(_)));
            let exclusive = kinds
                .iter()
                .filter(|p| matches!(p, Parameter::Exclusive(_)))
                .count();
            if exclusive > 1 {
                return Err(error(
                    *span,
                    "a helper can borrow at most one vector exclusively",
                ));
            }
            if exclusive == 1 && actual.is_some_and(|ty| ty != Type::Unit) {
                return Err(error(
                    *span,
                    "a helper with an exclusive vector parameter must return void",
                ));
            }
            if borrows
                && params.iter().zip(&kinds).any(|(p, k)| {
                    matches!(k, Parameter::Scalar)
                        && matches!(&p.ty, Some(Type::Named(name, _)) if name.starts_with('&'))
                })
            {
                return Err(error(
                    *span,
                    "vector and scalar reference parameters cannot be mixed yet",
                ));
            }
            boundaries.insert(
                name.clone(),
                Boundary {
                    projection,
                    params: kinds,
                    result,
                    borrows,
                },
            );
        }
    }
    if boundaries.is_empty() && !local_vectors {
        return Ok(false);
    }
    for item in &mut program.items {
        match item {
            Item::Function {
                name,
                params,
                return_type,
                body,
                ..
            } => {
                if boundaries.get(name).is_some_and(|b| b.projection.is_some()) {
                    // The validated pure projection is inlined at its binding.
                    // Retain a private-to-this-pass unit body for duplicate name
                    // and reserved-name checking; source cannot call it as a scalar.
                    *return_type = None;
                    body.stmts.clear();
                    body.tail = None;
                }
                let result = boundaries.get(name).and_then(|signature| signature.result);
                let mut lower = Lower::new(&boundaries, result);
                let mut setup = Vec::new();
                for p in params {
                    if reserved(&p.name) || lower.lookup(&p.name).is_some() {
                        return Err(error(
                            p.span,
                            format!("reserved or duplicate parameter `{}`", p.name),
                        ));
                    }
                    match Parameter::parse(p.ty.as_ref(), p.span)? {
                        Parameter::Owned(kind) => {
                            let original = std::mem::replace(&mut p.name, lower.temporary());
                            lower.bind_owner(original.clone(), false, kind);
                            // A by-value ingress slot is never visible to source.
                            setup.push(binding(original, true, ident(&p.name, p.span)));
                        }
                        Parameter::Shared(kind) => {
                            lower.bind_reference_parameter(p.name.clone(), kind, false);
                            // This slot is an opaque, non-owning handle. The
                            // source checker rejects any attempt to move or
                            // mutate it before exposing the existing ABI.
                            p.ty = Some(kind.native());
                        }
                        Parameter::Exclusive(kind) => {
                            let original = std::mem::replace(&mut p.name, lower.temporary());
                            lower.bind_reference_parameter(original.clone(), kind, true);
                            setup.push(binding(original.clone(), true, ident(&p.name, p.span)));
                            lower.writeback = Some(original);
                            p.ty = Some(kind.native());
                            let function_effect = effect(return_type);
                            *return_type = Some(kind.with_effect(function_effect));
                        }
                        Parameter::Scalar => lower.bind(p.name.clone(), Binding::Scalar),
                    }
                }
                lower.block_value(body, result, true)?;
                if let Some(slot) = &lower.writeback {
                    let value = ident(slot, body.span);
                    if let Some(tail) = body.tail.take() {
                        body.stmts.push(lower.unit_guard(*tail));
                    }
                    body.tail = Some(Box::new(value));
                }
                if !setup.is_empty() {
                    setup.append(&mut body.stmts);
                    body.stmts = setup;
                }
            }
            Item::Stmt(s) if stmt_has_vector(s) => {
                return Err(error(s.span(), "declare heap vectors inside a function"))
            }
            Item::Stmt(s) => {
                // Inspect even a scalar top-level statement for forged ops.
                let mut lower = Lower::new(&boundaries, None);
                lower.stmt(s)?;
                if !lower.scopes[0].owners.is_empty() {
                    return Err(error(s.span(), "declare heap vectors inside a function"));
                }
            }
            _ => {}
        }
    }
    Ok(true)
}

fn has_vector(b: &Block) -> bool {
    b.stmts.iter().any(stmt_has_vector) || b.tail.as_deref().is_some_and(expr_has_vector)
}

fn stmt_has_vector(s: &Stmt) -> bool {
    match s {
        Stmt::Let {
            ty: Some(Type::Vec(_)),
            ..
        } => true,
        Stmt::Let { value, .. } | Stmt::Return { value, .. } => {
            value.as_ref().is_some_and(expr_has_vector)
        }
        Stmt::Expr(e) | Stmt::IncDec { target: e, .. } => expr_has_vector(e),
        Stmt::If {
            cond, then, els, ..
        } => {
            expr_has_vector(cond) || has_vector(then) || els.as_deref().is_some_and(stmt_has_vector)
        }
        Stmt::While { cond, body, .. }
        | Stmt::For {
            iter: cond, body, ..
        } => expr_has_vector(cond) || has_vector(body),
        Stmt::BlockStmt(body) | Stmt::Loop { body, .. } => has_vector(body),
        _ => false,
    }
}

fn expr_has_vector(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Block(b) => has_vector(b),
        ExprKind::Unary { expr, .. } => expr_has_vector(expr),
        ExprKind::Binary { lhs, rhs, .. }
        | ExprKind::Range {
            start: lhs,
            end: rhs,
            ..
        }
        | ExprKind::Assign {
            target: lhs,
            value: rhs,
            ..
        }
        | ExprKind::Index {
            base: lhs,
            index: rhs,
        } => expr_has_vector(lhs) || expr_has_vector(rhs),
        ExprKind::Call { callee, args, .. } => {
            expr_has_vector(callee) || args.iter().any(expr_has_vector)
        }
        ExprKind::Member { base, .. } => expr_has_vector(base),
        ExprKind::Array(es) => es.iter().any(expr_has_vector),
        ExprKind::Literal(Literal::Str(t)) => t.parts.iter().any(|p| match p {
            StrPart::Expr(e) => expr_has_vector(e),
            _ => false,
        }),
        ExprKind::If { cond, then, els } => {
            expr_has_vector(cond)
                || expr_has_vector(then)
                || els.as_deref().is_some_and(expr_has_vector)
        }
        ExprKind::Ternary { cond, then, els } => {
            expr_has_vector(cond) || expr_has_vector(then) || expr_has_vector(els)
        }
        _ => false,
    }
}

impl<'a> Lower<'a> {
    fn new(boundaries: &'a HashMap<String, Boundary>, result: Option<Kind>) -> Self {
        Self {
            boundaries,
            result,
            writeback: None,
            scopes: vec![Scope::default()],
            owners: vec![],
            slices: vec![],
            live: vec![],
            loops: vec![],
            frozen: vec![],
            next: 0,
            reachable: true,
            value_depth: 0,
        }
    }

    fn bind(&mut self, name: String, binding: Binding) {
        self.scopes.last_mut().unwrap().names.insert(name, binding);
    }

    fn bind_owner(&mut self, name: String, mutable: bool, kind: Kind) {
        let id = self.owners.len();
        self.owners.push(Owner {
            name: name.clone(),
            mutable,
            kind,
        });
        self.live.push(true);
        self.bind(name, Binding::Owner(id));
        self.scopes.last_mut().unwrap().owners.push(id);
    }

    fn bind_reference_parameter(&mut self, name: String, kind: Kind, exclusive: bool) {
        let id = self.owners.len();
        self.owners.push(Owner {
            name: name.clone(),
            mutable: exclusive,
            kind,
        });
        self.live.push(true);
        self.bind(
            name,
            if exclusive {
                Binding::ExclusiveParameter(id)
            } else {
                Binding::SharedParameter(id)
            },
        );
        // Unlike an owner, a borrowed parameter is never in a drop list.
    }

    fn lookup(&self, name: &str) -> Option<Binding> {
        self.scopes
            .iter()
            .rev()
            .find_map(|s| s.names.get(name).copied())
    }

    fn owner(&self, e: &Expr) -> Option<usize> {
        let name = match &e.kind {
            ExprKind::Ident(name) => name,
            ExprKind::Unary {
                op: UnOp::Deref,
                expr,
            } => {
                if let ExprKind::Ident(name) = &expr.kind {
                    match self.lookup(name) {
                        Some(
                            Binding::Loan(id)
                            | Binding::SharedParameter(id)
                            | Binding::ExclusiveParameter(id),
                        ) => return Some(id),
                        _ => return None,
                    }
                }
                return None;
            }
            _ => return None,
        };
        match self.lookup(name) {
            Some(
                Binding::Owner(id)
                | Binding::Loan(id)
                | Binding::SharedParameter(id)
                | Binding::ExclusiveParameter(id),
            ) => Some(id),
            _ => None,
        }
    }

    fn place(&self, e: &Expr) -> Expr {
        if let ExprKind::Unary {
            op: UnOp::Deref,
            expr,
        } = &e.kind
        {
            if let ExprKind::Ident(name) = &expr.kind {
                if matches!(
                    self.lookup(name),
                    Some(Binding::SharedParameter(_) | Binding::ExclusiveParameter(_))
                ) {
                    return *expr.clone();
                }
            }
        }
        if let ExprKind::Ident(name) = &e.kind {
            if matches!(self.lookup(name), Some(Binding::Loan(_))) {
                return Expr::new(
                    ExprKind::Unary {
                        op: UnOp::Deref,
                        expr: Box::new(e.clone()),
                    },
                    e.span,
                );
            }
        }
        e.clone()
    }

    fn is_read_parameter(&self, e: &Expr) -> bool {
        let place = match &e.kind {
            ExprKind::Unary {
                op: UnOp::Deref,
                expr,
            } => expr,
            _ => e,
        };
        matches!(&place.kind, ExprKind::Ident(name)
            if matches!(self.lookup(name), Some(Binding::SharedParameter(_))))
    }

    fn is_reference_binding(&self, e: &Expr) -> bool {
        matches!(&e.kind, ExprKind::Ident(name)
            if matches!(self.lookup(name), Some(Binding::Loan(_) | Binding::SharedParameter(_) | Binding::ExclusiveParameter(_))))
    }

    fn named_owner(&self, e: &Expr) -> Option<usize> {
        if let ExprKind::Ident(name) = &e.kind {
            if let Some(Binding::Owner(id)) = self.lookup(name) {
                return Some(id);
            }
        }
        None
    }

    fn vector_kind(&self, e: &Expr) -> Option<Kind> {
        if let Some(id) = self.named_owner(e) {
            return Some(self.owners[id].kind);
        }
        if let Some((child, ..)) = self.nested_take(e) {
            return Some(child);
        }
        match &e.kind {
            ExprKind::Call {
                callee,
                turbofish: None,
                ..
            } => {
                let ExprKind::Ident(name) = &callee.kind else {
                    return None;
                };
                self.boundaries.get(name)?.result
            }
            ExprKind::Block(b) => self.vector_kind(b.tail.as_deref()?),
            ExprKind::If {
                then,
                els: Some(els),
                ..
            }
            | ExprKind::Ternary { then, els, .. } => {
                let kind = self.vector_kind(then)?;
                (self.vector_kind(els) == Some(kind)).then_some(kind)
            }
            _ => None,
        }
    }

    fn boundary_call(&mut self, callee: Box<Expr>, args: Vec<Expr>, at: Span) -> Check<Expr> {
        let ExprKind::Ident(name) = &callee.kind else {
            unreachable!()
        };
        let signature = &self.boundaries[name];
        if signature.projection.is_some() {
            return Err(error(
                at,
                "bind the returned slice to a fresh local before reading it",
            ));
        }
        if args.len() != signature.params.len() {
            return Err(error(
                at,
                format!(
                    "`{name}` expects {} arguments, got {}",
                    signature.params.len(),
                    args.len()
                ),
            ));
        }
        let mut setup = Vec::new();
        let mut actual = Vec::with_capacity(args.len());
        let mut writeback = None;
        // Calls evaluate left to right. Each loan must stay live
        // through every later argument and the call. The contract checker
        // sees that lifetime in the dereference of the final argument.
        for (mut arg, parameter) in args.into_iter().zip(&signature.params) {
            let span = arg.span;
            let evaluated = match *parameter {
                Parameter::Scalar => {
                    self.expr(&mut arg)?;
                    arg
                }
                Parameter::Owned(kind) => self.initialize(kind, arg)?,
                Parameter::Shared(kind) => self.borrow_argument(kind, arg, false)?,
                Parameter::Exclusive(kind) => self.borrow_argument(kind, arg, true)?,
            };
            if signature.borrows {
                let tmp = self.temporary();
                setup.push(binding(tmp.clone(), false, evaluated));
                let slot = ident(&tmp, span);
                actual.push(match *parameter {
                    Parameter::Shared(_) => unary(UnOp::Deref, slot),
                    Parameter::Exclusive(kind) => {
                        let moved = self.temporary();
                        writeback = Some((unary(UnOp::Deref, slot), moved.clone(), kind));
                        ident(&moved, span)
                    }
                    _ => slot,
                });
            } else {
                actual.push(evaluated);
            }
        }
        let mut call = Expr::new(
            ExprKind::Call {
                callee,
                args: actual,
                turbofish: None,
            },
            at,
        );
        if let Some((place, moved, kind)) = writeback {
            // Capture only after all argument expressions have run, while
            // the exclusive loan still protects this place. Transfer the
            // sole live handle and do not leave a stale owner during growth.
            setup.push(binding(moved, false, place.clone()));
            setup.push(Stmt::Expr(assign(
                place.clone(),
                operation(kind.new_op(), vec![], at),
            )));
            call = assign(place, call);
        }
        Ok(if setup.is_empty() {
            call
        } else {
            block(setup, Some(call), at)
        })
    }

    fn borrow_argument(&self, kind: Kind, arg: Expr, exclusive: bool) -> Check<Expr> {
        let expected = if exclusive { UnOp::RefMut } else { UnOp::Ref };
        let source: &Expr = match &arg.kind {
            ExprKind::Unary { op, expr } if *op == expected && !self.is_reference_binding(expr) => {
                expr
            }
            _ if self.is_reference_binding(&arg) || self.named_owner(&arg).is_some() => &arg,
            _ => {
                return Err(error(
                    arg.span,
                    if exclusive {
                        "an exclusive vector parameter needs &mut owner, &mut *loan, or an existing exclusive reference"
                    } else {
                        "a shared vector parameter needs &owner, &*loan, or an existing reference"
                    },
                ))
            }
        };
        let id = self
            .owner(source)
            .ok_or_else(|| error(arg.span, "expected a local vector to borrow"))?;
        self.access(source, id, exclusive)?;
        if self.owners[id].kind != kind {
            return Err(error(
                arg.span,
                "borrowed vector requires the same element type",
            ));
        }
        Ok(unary(expected, self.place(source)))
    }

    fn temporary(&mut self) -> String {
        let n = self.next;
        self.next += 1;
        format!("{TEMPORARY_PREFIX}{n}>")
    }

    fn available(&self, id: usize, at: Span) -> Check<()> {
        if self.live[id] {
            Ok(())
        } else {
            Err(error(
                at,
                format!("use of moved or dropped vector `{}`", self.owners[id].name),
            ))
        }
    }

    fn may_change(&self, id: usize, at: Span) -> Check<()> {
        if self.frozen.contains(&id) {
            return Err(error(
                at,
                format!(
                    "cannot change vector `{}` while evaluating its operands",
                    self.owners[id].name
                ),
            ));
        }
        Ok(())
    }

    fn access(&self, e: &Expr, id: usize, write: bool) -> Check<()> {
        self.available(id, e.span)?;
        if write {
            self.may_change(id, e.span)?;
            if self.is_read_parameter(e) {
                return Err(error(e.span, "cannot change a shared vector parameter"));
            }
            if self.named_owner(e).is_some() && !self.owners[id].mutable {
                return Err(error(
                    e.span,
                    format!("cannot change immutable vector `{}`", self.owners[id].name),
                ));
            }
        }
        Ok(())
    }

    fn state(&self) -> Vec<bool> {
        self.live.clone()
    }

    fn restore(&mut self, previous: &[bool]) {
        self.live[..previous.len()].copy_from_slice(previous);
    }

    fn join(&mut self, a: &[bool], b: &[bool]) {
        for (slot, (a, b)) in self.live.iter_mut().zip(a.iter().zip(b)) {
            *slot = *a && *b;
        }
    }

    fn drops(&self, first_scope: usize, at: Span) -> Vec<Stmt> {
        self.scopes[first_scope..]
            .iter()
            .rev()
            .flat_map(|s| s.owners.iter().rev().copied())
            .map(|id| Stmt::Expr(self.drop_value(id, at)))
            .collect()
    }

    fn drop_value(&self, id: usize, at: Span) -> Expr {
        let owner = &self.owners[id];
        operation(owner.kind.drop_op(), vec![ident(&owner.name, at)], at)
    }

    fn stash_then(
        &mut self,
        value: Option<Expr>,
        mut cleanup: Vec<Stmt>,
        at: Span,
    ) -> Option<Expr> {
        if cleanup.is_empty() {
            return value;
        }
        let tail = value.map(|value| {
            let tmp = self.temporary();
            cleanup.insert(0, binding(tmp.clone(), false, value));
            ident(&tmp, at)
        });
        Some(block(cleanup, tail, at))
    }

    fn unit_guard(&mut self, value: Expr) -> Stmt {
        let mut guard = binding(self.temporary(), false, value);
        if let Stmt::Let { ty, .. } = &mut guard {
            *ty = Some(Type::Unit);
        }
        guard
    }

    fn block(&mut self, b: &mut Block) -> Check<bool> {
        self.block_value(b, None, false)
    }

    fn block_value(&mut self, b: &mut Block, result: Option<Kind>, function: bool) -> Check<bool> {
        let was_reachable = self.reachable;
        self.scopes.push(Scope::default());
        let mut falls = true;
        if b.stmts.iter().any(|s| self.slice_declaration(s)) {
            for mut stmt in std::mem::take(&mut b.stmts) {
                self.reachable = was_reachable && falls;
                if self.slice_declaration(&stmt) {
                    self.declare_slice(stmt, &mut b.stmts)?;
                } else {
                    falls &= self.stmt(&mut stmt)?;
                    b.stmts.push(stmt);
                }
            }
        } else {
            for stmt in &mut b.stmts {
                self.reachable = was_reachable && falls;
                falls &= self.stmt(stmt)?;
            }
        }
        self.reachable = was_reachable && falls;
        match (result, &mut b.tail) {
            (Some(kind), Some(tail)) => {
                let source = std::mem::replace(tail.as_mut(), unit(b.span));
                **tail = self.initialize(kind, source)?;
            }
            (Some(_), None) if falls => {
                return Err(error(b.span, "a vector result requires an owned value"));
            }
            (None, Some(tail)) => self.expr(tail)?,
            _ => {}
        }
        let cleanup = self.drops(if function { 0 } else { self.scopes.len() - 1 }, b.span);
        if falls && !cleanup.is_empty() {
            if let Some(value) = b.tail.take() {
                b.tail = self.stash_then(Some(*value), cleanup, b.span).map(Box::new);
            } else {
                b.stmts.extend(cleanup);
            }
        }
        self.scopes.pop();
        self.reachable = was_reachable;
        Ok(falls)
    }

    fn stmt(&mut self, stmt: &mut Stmt) -> Check<bool> {
        let at = stmt.span();
        match stmt {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                ..
            } => {
                if reserved(name) {
                    return Err(error(at, "reserved compiler vector binding"));
                }
                if matches!(self.lookup(name), Some(Binding::Slice(_))) {
                    return Err(error(at, "cannot reassign a slice"));
                }
                let kind = Kind::optional(ty.as_ref(), at)?;
                let existing = match self.lookup(name) {
                    Some(Binding::Owner(id)) => Some(id),
                    _ => None,
                };
                let from = value.as_ref().and_then(|e| self.vector_kind(e));
                if kind.is_some() || existing.is_some() || from.is_some() {
                    if kind.is_none() && ty.is_some() {
                        return Err(error(
                            at,
                            "cannot bind an owned vector to a non-vector type",
                        ));
                    }
                    let source = value
                        .take()
                        .ok_or_else(|| error(at, "heap vectors need an initializer"))?;
                    let kind = kind
                        .or_else(|| existing.map(|id| self.owners[id].kind))
                        .or(from)
                        .unwrap();
                    if let Some(id) = existing {
                        if *mutable || ty.is_some() {
                            return Err(error(at, "a vector declaration cannot shadow a visible owner; use a bare assignment to replace it"));
                        }
                        if !self.owners[id].mutable || self.owners[id].kind != kind {
                            return Err(error(
                                at,
                                "cannot replace an immutable vector or change its element type",
                            ));
                        }
                        *stmt = Stmt::Expr(self.replace(id, source, at)?);
                    } else {
                        if self.lookup(name).is_some() {
                            return Err(error(at, "a new vector needs a fresh binding"));
                        }
                        let source = self.initialize(kind, source)?;
                        self.bind_owner(name.clone(), *mutable, kind);
                        // User immutability is checked here; the physical slot
                        // must be writable even for moves of immutable values.
                        *mutable = true;
                        *ty = None;
                        *value = Some(source);
                    }
                } else if let Some(Expr {
                    kind:
                        ExprKind::Unary {
                            op: op @ (UnOp::Ref | UnOp::RefMut),
                            expr,
                        },
                    ..
                }) = value
                {
                    if let Some(id) = self.owner(expr) {
                        self.access(expr, id, *op == UnOp::RefMut)?;
                        if self.lookup(name).is_some() {
                            return Err(error(at, "a vector loan needs a fresh binding"));
                        }
                        if self.is_reference_binding(expr) {
                            return Err(error(
                                at,
                                "reborrow a vector loan explicitly with &* or &mut *",
                            ));
                        }
                        **expr = self.place(expr);
                        self.bind(name.clone(), Binding::Loan(id));
                    } else if self.lookup(name).is_none() {
                        self.bind(name.clone(), Binding::Scalar);
                    }
                } else {
                    if let Some(value) = value {
                        self.expr(value)?;
                    }
                    if matches!(
                        self.lookup(name),
                        Some(
                            Binding::Loan(_)
                                | Binding::SharedParameter(_)
                                | Binding::ExclusiveParameter(_)
                        )
                    ) {
                        return Err(error(at, "a vector loan cannot be reassigned or escape"));
                    }
                    if self.lookup(name).is_none() {
                        self.bind(name.clone(), Binding::Scalar);
                    }
                }
            }
            Stmt::Return { value, .. } => {
                if self.value_depth != 0 {
                    return Err(error(at, "return inside a checked value block"));
                }
                match (self.result, value.as_mut()) {
                    (Some(kind), Some(value)) => {
                        let source = std::mem::replace(value, unit(at));
                        *value = self.initialize(kind, source)?;
                    }
                    (Some(_), None) => return Err(error(at, "return requires an owned vector")),
                    (None, Some(value)) => self.expr(value)?,
                    (None, None) => {}
                }
                let mut drops = self.drops(0, at);
                if let Some(slot) = &self.writeback {
                    let updated = ident(slot, at);
                    if let Some(value) = value.take() {
                        drops.insert(0, self.unit_guard(value));
                    }
                    *value = Some(block(drops, Some(updated), at));
                } else {
                    *value = self.stash_then(value.take(), drops, at);
                }
                return Ok(false);
            }
            Stmt::Expr(expr) => {
                if let Some(base) = Self::vec_pop(expr) {
                    if let Some(id) = self.owner(base) {
                        expr.kind = self.operands(id, base, Op::Pop, &mut [], at)?;
                        return Ok(true);
                    }
                }
                if let Some(kind) = self
                    .vector_kind(expr)
                    .filter(|_| self.named_owner(expr).is_none())
                {
                    let source = std::mem::replace(expr, unit(at));
                    *expr = self.dispose(kind, source, at)?;
                    return Ok(true);
                }
                self.expr(expr)?;
            }
            Stmt::IncDec { target, .. } => self.expr(target)?,
            Stmt::BlockStmt(b) => return self.block(b),
            Stmt::If {
                cond, then, els, ..
            } => {
                self.expr(cond)?;
                let before = self.state();
                let yes = self.block(then)?;
                let yes_state = self.live[..before.len()].to_vec();
                self.restore(&before);
                let no = if let Some(other) = els {
                    self.stmt(other)?
                } else {
                    true
                };
                if yes && no {
                    let no_state = self.live[..before.len()].to_vec();
                    self.join(&yes_state, &no_state);
                } else if yes {
                    self.restore(&yes_state);
                }
                return Ok(yes || no);
            }
            Stmt::While { cond, body, .. } => {
                let header = self.state();
                self.expr(cond)?;
                let skip = self.live[..header.len()].to_vec();
                self.loop_body(body, header, Some(skip), at)?;
            }
            Stmt::Loop { body, .. } => {
                let before = self.state();
                return self.loop_body(body, before, None, at);
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                self.expr(iter)?;
                let before = self.state();
                self.scopes.push(Scope::default());
                if let Pattern::Ident(name) = pattern {
                    if reserved(name)
                        || self.lookup(name).is_some_and(|b| {
                            matches!(
                                b,
                                Binding::Owner(_)
                                    | Binding::Loan(_)
                                    | Binding::SharedParameter(_)
                                    | Binding::ExclusiveParameter(_)
                            )
                        })
                    {
                        return Err(error(
                            at,
                            "loop binding cannot shadow a vector owner or loan",
                        ));
                    }
                    self.bind(name.clone(), Binding::Scalar);
                }
                self.loop_body(body, before.clone(), Some(before), at)?;
                self.scopes.pop();
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {
                if self.value_depth != 0 {
                    return Err(error(at, "loop exit inside a checked value block"));
                }
                let is_break = matches!(stmt, Stmt::Break { .. });
                if let Some(edge) = self.loops.last_mut() {
                    if self.reachable {
                        let current = &self.live[..edge.again.len()];
                        if is_break {
                            edge.breaks.push(current.to_vec());
                        } else if current != edge.again {
                            return Err(error(
                                at,
                                "a loop backedge must preserve which outer vectors are live",
                            ));
                        }
                    }
                    let first_scope = edge.first_scope;
                    let drops = self.drops(first_scope, at);
                    if !drops.is_empty() {
                        let jump = if is_break {
                            Stmt::Break { span: at }
                        } else {
                            Stmt::Continue { span: at }
                        };
                        *stmt = Stmt::BlockStmt(Block {
                            stmts: drops.into_iter().chain([jump]).collect(),
                            tail: None,
                            span: at,
                        });
                    }
                }
                return Ok(false);
            }
            _ => {}
        }
        Ok(true)
    }

    fn loop_body(
        &mut self,
        body: &mut Block,
        again: Vec<bool>,
        exit: Option<Vec<bool>>,
        at: Span,
    ) -> Check<bool> {
        self.loops.push(Loop {
            first_scope: self.scopes.len(),
            again,
            breaks: exit.into_iter().collect(),
        });
        let falls = self.block(body)?;
        let frame = self.loops.pop().unwrap();
        if self.reachable && falls && self.live[..frame.again.len()] != frame.again {
            return Err(error(
                at,
                "a loop backedge must preserve which outer vectors are live",
            ));
        }
        let mut exits = frame.breaks.into_iter();
        let Some(mut state) = exits.next() else {
            self.restore(&frame.again);
            return Ok(false);
        };
        for exit in exits {
            for (slot, live) in state.iter_mut().zip(exit) {
                *slot &= live;
            }
        }
        self.restore(&state);
        Ok(true)
    }

    fn initialize(&mut self, kind: Kind, source: Expr) -> Check<Expr> {
        let at = source.span;
        if let Some((child, id, receiver, args, op)) = self.nested_take(&source) {
            if child != kind {
                return Err(error(
                    at,
                    "extracted child has a different vector element type",
                ));
            }
            let kind = self.operands(id, receiver, op, &mut args.to_vec(), at)?;
            return Ok(Expr::new(kind, at));
        }
        if let Some(id) = self.named_owner(&source) {
            if self.owners[id].kind != kind {
                return Err(error(at, "vector move requires the same element type"));
            }
            self.available(id, at)?;
            self.may_change(id, at)?;
            self.live[id] = false;
            let tmp = self.temporary();
            let original = self.owners[id].name.clone();
            return Ok(block(
                vec![
                    binding(tmp.clone(), false, source),
                    Stmt::Expr(assign(
                        ident(&original, at),
                        operation(kind.new_op(), vec![], at),
                    )),
                ],
                Some(ident(&tmp, at)),
                at,
            ));
        }
        match source.kind {
            ExprKind::Array(items) => {
                let tmp = self.temporary();
                let mut stmts = Vec::with_capacity(items.len().saturating_mul(2).saturating_add(1));
                let mut values = Vec::with_capacity(items.len());
                // No temporary owner exists while arbitrary user operands run.
                // In particular, a nested control exit cannot leak an
                // incompletely initialized vector.
                for mut x in items {
                    if let Some(child) = kind.child() {
                        x = self.initialize(child, x)?;
                    } else {
                        self.expr(&mut x)?;
                    }
                    let value = self.temporary();
                    stmts.push(binding(value.clone(), false, x));
                    values.push(value);
                }
                stmts.push(binding(
                    tmp.clone(),
                    true,
                    operation(kind.new_op(), vec![], at),
                ));
                for value in values {
                    stmts.push(Stmt::Expr(assign(
                        ident(&tmp, at),
                        operation(kind.push_op(), vec![ident(&tmp, at), ident(&value, at)], at),
                    )));
                }
                Ok(block(stmts, Some(ident(&tmp, at)), at))
            }
            ExprKind::Call {
                callee,
                args,
                turbofish: None,
            } if args.is_empty()
                && matches!(callee.kind, ExprKind::Path { ref segments }
                    if segments.as_slice() == ["Vec", "new"]) =>
            {
                Ok(operation(kind.new_op(), vec![], at))
            }
            ExprKind::Call { callee, args, turbofish: None } => {
                let ExprKind::Ident(name) = &callee.kind else {
                    return Err(error(at, "expected a call returning an owned vector"));
                };
                if self.boundaries.get(name).and_then(|sig| sig.result) != Some(kind) {
                    return Err(error(at, format!("`{name}` does not return a vector of the required element type")));
                }
                self.boundary_call(callee, args, at)
            }
            ExprKind::Block(mut body) => {
                self.value_depth += 1;
                let checked = self.block_value(&mut body, Some(kind), false);
                self.value_depth -= 1;
                checked?;
                Ok(Expr::new(ExprKind::Block(body), at))
            }
            ExprKind::If { mut cond, then, els: Some(els) } => {
                self.expr(&mut cond)?;
                let (then, els) = self.vector_choice(kind, *then, *els)?;
                Ok(Expr::new(ExprKind::If { cond, then, els: Some(els) }, at))
            }
            ExprKind::Ternary { mut cond, then, els } => {
                self.expr(&mut cond)?;
                let (then, els) = self.vector_choice(kind, *then, *els)?;
                Ok(Expr::new(ExprKind::Ternary { cond, then, els }, at))
            }
            _ => Err(error(
                at,
                "expected an owned vector: use a literal, Vec::new(), an owner move, or a vector-returning call; a loan cannot escape",
            )),
        }
    }

    fn vector_choice(&mut self, kind: Kind, yes: Expr, no: Expr) -> Check<(Box<Expr>, Box<Expr>)> {
        let before = self.state();
        let yes = self.initialize(kind, yes)?;
        let yes_state = self.live[..before.len()].to_vec();
        self.restore(&before);
        let no = self.initialize(kind, no)?;
        let no_state = self.live[..before.len()].to_vec();
        self.join(&yes_state, &no_state);
        Ok((Box::new(yes), Box::new(no)))
    }

    fn dispose(&mut self, kind: Kind, source: Expr, at: Span) -> Check<Expr> {
        let value = self.initialize(kind, source)?;
        let tmp = self.temporary();
        Ok(block(
            vec![
                binding(tmp.clone(), true, value),
                Stmt::Expr(operation(kind.drop_op(), vec![ident(&tmp, at)], at)),
            ],
            None,
            at,
        ))
    }

    fn replace(&mut self, id: usize, value: Expr, at: Span) -> Check<Expr> {
        self.replace_place(id, ident(&self.owners[id].name, at), value, at)
    }

    fn replace_place(&mut self, id: usize, place: Expr, value: Expr, at: Span) -> Check<Expr> {
        self.may_change(id, at)?;
        let kind = self.owners[id].kind;
        let value = self.initialize(kind, value)?;
        let tmp = self.temporary();
        self.live[id] = true;
        Ok(block(
            vec![
                binding(tmp.clone(), false, value),
                Stmt::Expr(operation(kind.drop_op(), vec![place.clone()], at)),
                Stmt::Expr(assign(place, ident(&tmp, at))),
            ],
            None,
            at,
        ))
    }

    fn operands(
        &mut self,
        id: usize,
        e: &Expr,
        op: Op,
        args: &mut [Expr],
        at: Span,
    ) -> Check<ExprKind> {
        let kind = self.owners[id].kind;
        let op = kind.vector_op(op, at)?;
        if args.len() + 1 != op.arity() {
            return Err(error(at, "wrong number of vector operation arguments"));
        }
        self.access(e, id, op.writes())?;
        let base = self.place(e);
        self.frozen.push(id);
        let mut stmts = Vec::with_capacity(args.len());
        let mut actual = vec![base.clone()];
        for arg in args {
            // Evaluate operands before acquiring the handle. An operand may
            // inspect this vector, but cannot resize, drop, or move it.
            let arg = if op == Op::NestedPush {
                let moved = std::mem::replace(arg, unit(at));
                self.initialize(
                    kind.child()
                        .ok_or_else(|| error(at, "child vector required"))?,
                    moved,
                )?
            } else {
                self.expr(arg)?;
                std::mem::replace(arg, unit(at))
            };
            let tmp = self.temporary();
            stmts.push(binding(tmp.clone(), false, arg));
            actual.push(ident(&tmp, at));
        }
        self.frozen.pop();
        let call = operation(op, actual, at);
        let result = if matches!(op, Op::Push | Op::NestedPush) {
            assign(base, call)
        } else {
            call
        };
        Ok(if stmts.is_empty() {
            result.kind
        } else {
            block(stmts, Some(result), at).kind
        })
    }

    fn vec_pop(e: &Expr) -> Option<&Expr> {
        if let ExprKind::Call {
            callee,
            args,
            turbofish: None,
        } = &e.kind
        {
            if let ExprKind::Member {
                base,
                field,
                optional: false,
            } = &callee.kind
            {
                if field == "pop" && args.is_empty() {
                    return Some(base);
                }
            }
        }
        None
    }

    fn expr(&mut self, expr: &mut Expr) -> Check<()> {
        let at = expr.span;
        if let Some(value) = self.slice_read(expr)? {
            *expr = value;
            return Ok(());
        }
        if self.owner(expr).is_some() || self.vector_kind(expr).is_some() {
            return Err(error(
                at,
                "a vector or its loan cannot escape; use indexing, methods, an owned binding or parameter, or drop",
            ));
        }
        match &mut expr.kind {
            ExprKind::Ident(name) if reserved(name) => {
                return Err(error(at, "reserved compiler vector operation"));
            }
            ExprKind::Unary { expr, .. } => self.expr(expr)?,
            ExprKind::Binary { lhs, rhs, op } => {
                self.expr(lhs)?;
                let before = self.state();
                self.expr(rhs)?;
                if matches!(op, BinOp::And | BinOp::Or) {
                    let now = self.live[..before.len()].to_vec();
                    self.join(&before, &now);
                }
            }
            ExprKind::Range { start, end, .. } => {
                self.expr(start)?;
                self.expr(end)?;
            }
            ExprKind::Assign { target, value, op } => {
                if let Some(id) = self.named_owner(target) {
                    if *op != AssignOp::Plain || !self.owners[id].mutable {
                        return Err(error(at, "only a mutable vector may be replaced"));
                    }
                    let source = std::mem::replace(value.as_mut(), unit(at));
                    expr.kind = self.replace(id, source, at)?.kind;
                } else if matches!(
                    target.kind,
                    ExprKind::Unary {
                        op: UnOp::Deref,
                        ..
                    }
                ) && self.owner(target).is_some()
                {
                    let id = self.owner(target).unwrap();
                    if *op != AssignOp::Plain {
                        return Err(error(
                            at,
                            "use plain assignment to replace a vector through a loan",
                        ));
                    }
                    self.access(target, id, true)?;
                    let source = std::mem::replace(value.as_mut(), unit(at));
                    expr.kind = self.replace_place(id, self.place(target), source, at)?.kind;
                } else if let ExprKind::Index { base, index } = &mut target.kind {
                    if let Some(id) = self.owner(base) {
                        if *op != AssignOp::Plain {
                            return Err(error(at, "use plain assignment for a vector element"));
                        }
                        self.access(base, id, true)?;
                        let vector = self.owners[id].kind;
                        let op = vector.vector_op(Op::Set, at)?;
                        // Assignment evaluates the value first, then the
                        // index. Keep the vector valid through both operands.
                        self.frozen.push(id);
                        if let Some(child) = vector.child() {
                            let moved = std::mem::replace(value.as_mut(), unit(at));
                            **value = self.initialize(child, moved)?;
                        } else {
                            self.expr(value)?;
                        }
                        self.expr(index)?;
                        self.frozen.pop();
                        let first = self.temporary();
                        let second = self.temporary();
                        let stmts = vec![
                            binding(
                                first.clone(),
                                false,
                                std::mem::replace(value.as_mut(), unit(at)),
                            ),
                            binding(
                                second.clone(),
                                false,
                                std::mem::replace(index.as_mut(), unit(at)),
                            ),
                        ];
                        expr.kind = block(
                            stmts,
                            Some(operation(
                                op,
                                vec![self.place(base), ident(&second, at), ident(&first, at)],
                                at,
                            )),
                            at,
                        )
                        .kind;
                    } else {
                        self.expr(value)?;
                        self.expr(target)?;
                    }
                } else {
                    self.expr(value)?;
                    self.expr(target)?;
                }
            }
            ExprKind::Index { base, index } => {
                if let Some((id, parent, outer_index)) = self.nested_index(base) {
                    let args = &mut [outer_index.clone(), index.as_ref().clone()];
                    expr.kind = self.operands(id, parent, Op::ChildGet, args, at)?;
                } else if let Some(id) = self.owner(base) {
                    expr.kind =
                        self.operands(id, base, Op::Get, std::slice::from_mut(index.as_mut()), at)?;
                } else {
                    self.expr(base)?;
                    self.expr(index)?;
                }
            }
            ExprKind::Call {
                callee,
                args,
                turbofish: None,
            } => {
                if let ExprKind::Ident(name) = &callee.kind {
                    if reserved(name) {
                        return Err(error(at, "reserved compiler vector operation"));
                    }
                    // The sealed Arc registry store consumes the sole vector owner.
                    // Unlike a borrow, transfer clears the source slot and leaves
                    // no lexical destructor holding the allocation.
                    if matches!(
                        name.as_str(),
                        crate::native_sync::VEC_INT_STORE | crate::native_sync::VEC_BOOL_STORE
                    ) {
                        let kind = if name == crate::native_sync::VEC_INT_STORE {
                            Kind::Int
                        } else {
                            Kind::Bool
                        };
                        let [slot, value] = args.as_mut_slice() else {
                            return Err(error(at, "invalid private native Arc vector store arity"));
                        };
                        self.expr(slot)?;
                        *value = self.initialize(kind, std::mem::replace(value, unit(at)))?;
                        return Ok(());
                    }
                    if matches!(
                        name.as_str(),
                        super::NATIVE_TEXT_FROM_BYTES
                            | super::NATIVE_CSV_FROM_BYTES
                            | super::NATIVE_TEXT_JOIN_BYTES
                    ) {
                        let [input] = args.as_mut_slice() else {
                            return Err(error(at, "invalid private native byte conversion arity"));
                        };
                        let id = self.named_owner(input).ok_or_else(|| {
                            error(
                                at,
                                "private native byte conversion needs a live vector owner",
                            )
                        })?;
                        if self.owners[id].kind != Kind::Int {
                            return Err(error(
                                at,
                                "private native byte conversion requires Vec<int>",
                            ));
                        }
                        self.access(input, id, false)?;
                        *input = self.place(input);
                        return Ok(());
                    }
                    if name == "drop" && args.len() == 1 {
                        if let Some(id) = self.named_owner(&args[0]) {
                            self.available(id, at)?;
                            self.may_change(id, at)?;
                            self.live[id] = false;
                            let owner = &self.owners[id];
                            expr.kind = block(
                                vec![
                                    Stmt::Expr(self.drop_value(id, at)),
                                    Stmt::Expr(assign(
                                        ident(&owner.name, at),
                                        operation(owner.kind.new_op(), vec![], at),
                                    )),
                                ],
                                None,
                                at,
                            )
                            .kind;
                            return Ok(());
                        }
                        if let Some(kind) = self.vector_kind(&args[0]) {
                            let source = args.pop().unwrap();
                            *expr = self.dispose(kind, source, at)?;
                            return Ok(());
                        }
                    }
                    if self.boundaries.contains_key(name) {
                        let callee = std::mem::replace(callee, Box::new(unit(at)));
                        *expr = self.boundary_call(callee, std::mem::take(args), at)?;
                        return Ok(());
                    }
                }
                if let ExprKind::Member {
                    base,
                    field,
                    optional: false,
                } = &callee.kind
                {
                    if let Some((id, parent, index)) = self.nested_index(base) {
                        if !args.is_empty() || field != "len" {
                            return Err(error(
                                at,
                                "only len() or a second index can inspect a nested child in place",
                            ));
                        }
                        expr.kind =
                            self.operands(id, parent, Op::ChildLen, &mut [index.clone()], at)?;
                        return Ok(());
                    }
                    if field == "unwrap" && args.is_empty() {
                        if let Some(base) = Self::vec_pop(base) {
                            if let Some(id) = self.owner(base) {
                                expr.kind = self.operands(id, base, Op::PopUnwrap, &mut [], at)?;
                                return Ok(());
                            }
                        }
                    }
                    if let Some(id) = self.owner(base) {
                        let op = match field.as_str() {
                            "len" => Op::Len,
                            "is_empty" => Op::IsEmpty,
                            "push" => Op::Push,
                            "clear" => Op::Clear,
                            "truncate" => Op::Truncate,
                            "swap_remove" => Op::SwapRemove,
                            "pop" => {
                                return Err(error(
                                    at,
                                    "use pop() as a statement or pop().unwrap() for its value",
                                ))
                            }
                            _ => {
                                return Err(error(
                                    at,
                                    format!("unsupported heap vector method `{field}`"),
                                ))
                            }
                        };
                        expr.kind = self.operands(id, base, op, args, at)?;
                        return Ok(());
                    }
                }
                self.expr(callee)?;
                for arg in args {
                    self.expr(arg)?;
                }
            }
            ExprKind::Literal(Literal::Str(text)) => {
                for p in &mut text.parts {
                    if let StrPart::Expr(e) = p {
                        self.expr(e)?;
                    }
                }
            }
            ExprKind::If { cond, then, els } => self.choice(cond, then, els.as_deref_mut())?,
            ExprKind::Ternary { cond, then, els } => self.choice(cond, then, Some(els))?,
            ExprKind::Block(b) => {
                self.value_depth += 1;
                let checked = self.block(b);
                self.value_depth -= 1;
                checked?;
            }
            _ => {}
        }
        Ok(())
    }

    fn choice(&mut self, cond: &mut Expr, yes: &mut Expr, no: Option<&mut Expr>) -> Check<()> {
        self.expr(cond)?;
        let before = self.state();
        self.expr(yes)?;
        let yes_state = self.live[..before.len()].to_vec();
        self.restore(&before);
        if let Some(no) = no {
            self.expr(no)?;
        }
        let no_state = self.live[..before.len()].to_vec();
        self.join(&yes_state, &no_state);
        Ok(())
    }
}

fn ident(name: &str, at: Span) -> Expr {
    Expr::new(ExprKind::Ident(name.into()), at)
}

fn unary(op: UnOp, expr: Expr) -> Expr {
    let span = expr.span;
    Expr::new(
        ExprKind::Unary {
            op,
            expr: Box::new(expr),
        },
        span,
    )
}

fn binding(name: String, mutable: bool, value: Expr) -> Stmt {
    Stmt::Let {
        name,
        mutable,
        ty: None,
        span: value.span,
        value: Some(value),
    }
}

fn assign(target: Expr, value: Expr) -> Expr {
    let at = target.span;
    Expr::new(
        ExprKind::Assign {
            target: Box::new(target),
            op: AssignOp::Plain,
            value: Box::new(value),
        },
        at,
    )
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

fn unit(at: Span) -> Expr {
    block(vec![], None, at)
}

fn operation(op: Op, args: Vec<Expr>, at: Span) -> Expr {
    Expr::new(
        ExprKind::Call {
            callee: Box::new(ident(op.name(), at)),
            args,
            turbofish: None,
        },
        at,
    )
}

#[cfg(test)]
mod tests {
    use crate::native_contract::{prepare_with_cache, ProofCache, ProofStats};
    use mikasa_syntax::program::parse_program;

    #[test]
    fn watch_proofs_do_not_authorize_replayed_private_operations() {
        let original = parse_program("func main() { v: Vec<int> = []; println(v.len()) }");
        let mut cache = ProofCache::default();
        let mut stats = ProofStats::default();
        let lowered = prepare_with_cache(original, Some(&mut cache), &mut stats).unwrap();
        assert_eq!(stats.checked, 1);
        // Supply the same operations without a source owner declaration.
        // Matching shape and spans do not grant permission to execute them.
        let mut stats = ProofStats::default();
        let error = prepare_with_cache(lowered, Some(&mut cache), &mut stats).unwrap_err();
        assert!(error.contains("unknown native function"), "{error}");
        assert_eq!(stats.reused, 0);
    }

    #[test]
    fn watch_rechecks_ownership_before_replaying_a_changed_callee_signature() {
        let initial = r#"
            func Vec<int> relay(v: Vec<int>) { return v }
            func main() { v: Vec<int> = [1]; got = relay(v); println(got[0]) }
        "#;
        let changed = initial.replace(
            "func Vec<int> relay(v: Vec<int>)",
            "func Vec<bool> relay(v: Vec<bool>)",
        );
        let mut cache = ProofCache::default();
        let mut stats = ProofStats::default();
        let lowered =
            prepare_with_cache(parse_program(initial), Some(&mut cache), &mut stats).unwrap();
        assert_eq!(stats.checked, 2);
        let mut stats = ProofStats::default();
        prepare_with_cache(parse_program(initial), Some(&mut cache), &mut stats).unwrap();
        assert_eq!(stats.reused, 2);
        let mut stats = ProofStats::default();
        let error =
            prepare_with_cache(parse_program(&changed), Some(&mut cache), &mut stats).unwrap_err();
        assert!(error.contains("same element type"), "{error}");
        assert_eq!(stats.reused, 0);
        let error = prepare_with_cache(lowered, Some(&mut cache), &mut stats).unwrap_err();
        assert!(error.contains("reserved"), "{error}");
    }
}
