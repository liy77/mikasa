//! Ownership for homogeneous heap vectors and by-value calls.
//!
//! Owners are tracked separately from the machine representation. Only a
//! local owner or vector-producing expression may be consumed. A move
//! clears its slot to the empty handle; partially moved paths must be
//! reinitialized before access.
//! Runtime drops run in reverse scope order, including control-flow exits.
//! The ordinary contract checker then checks the normalized borrow places.

use super::{
    effect, error, AssignOp, BinOp, Block, Check, Expr, ExprKind, Item, Literal, Pattern, Program,
    Span, Stmt, StrPart, Type, UnOp,
};
use std::collections::HashMap;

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
        )
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Int,
    Bool,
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
        match **item {
            T::Int => Ok(Some(Self::Int)),
            T::Bool => Ok(Some(Self::Bool)),
            _ => Err(error(
                at,
                "heap ownership currently supports Vec<int> and Vec<bool>",
            )),
        }
    }

    fn new_op(self) -> Op {
        match self {
            Self::Int => Op::NewInt,
            Self::Bool => Op::NewBool,
        }
    }
}

#[derive(Clone, Copy)]
enum Binding {
    Scalar,
    Owner(usize),
    Loan(usize),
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
    params: Vec<Option<Kind>>,
    result: Option<Kind>,
}

struct Lower<'a> {
    boundaries: &'a HashMap<String, Boundary>,
    result: Option<Kind>,
    scopes: Vec<Scope>,
    owners: Vec<Owner>,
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
            let result = Kind::optional(actual.as_ref(), *span)?;
            if result.is_none() && !params.iter().any(|p| matches!(p.ty, Some(Type::Vec(_)))) {
                continue;
            }
            if name == "main" {
                return Err(error(
                    *span,
                    "checked main cannot accept or return a heap vector",
                ));
            }
            let params = params
                .iter()
                .map(|p| Kind::optional(p.ty.as_ref(), p.span))
                .collect::<Check<_>>()?;
            boundaries.insert(name.clone(), Boundary { params, result });
        }
    }
    if boundaries.is_empty() && !local_vectors {
        return Ok(false);
    }
    for item in &mut program.items {
        match item {
            Item::Function {
                name, params, body, ..
            } => {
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
                    if let Some(kind) = Kind::optional(p.ty.as_ref(), p.span)? {
                        let original = std::mem::replace(&mut p.name, lower.temporary());
                        lower.bind_owner(original.clone(), false, kind);
                        // The external parameter itself never aliases a user
                        // binding. Only this local slot may own and drop it.
                        setup.push(binding(original, true, ident(&p.name, p.span)));
                    } else {
                        lower.bind(p.name.clone(), Binding::Scalar);
                    }
                }
                lower.block_value(body, result, true)?;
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
            scopes: vec![Scope::default()],
            owners: vec![],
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
                        Some(Binding::Loan(id)) => return Some(id),
                        _ => return None,
                    }
                }
                return None;
            }
            _ => return None,
        };
        match self.lookup(name) {
            Some(Binding::Owner(id) | Binding::Loan(id)) => Some(id),
            _ => None,
        }
    }

    fn place(&self, e: &Expr) -> Expr {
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

    fn arguments(&mut self, name: &str, args: &mut [Expr], at: Span) -> Check<()> {
        let signature = &self.boundaries[name];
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
        // Calls evaluate left to right. A move zeroes its source while
        // evaluating that argument, not after the other arguments run.
        for (arg, kind) in args.iter_mut().zip(&signature.params) {
            if let Some(kind) = kind {
                let source = std::mem::replace(arg, unit(at));
                *arg = self.initialize(*kind, source)?;
            } else {
                self.expr(arg)?;
            }
        }
        Ok(())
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
        operation(Op::Drop, vec![ident(&self.owners[id].name, at)], at)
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

    fn block(&mut self, b: &mut Block) -> Check<bool> {
        self.block_value(b, None, false)
    }

    fn block_value(&mut self, b: &mut Block, result: Option<Kind>, function: bool) -> Check<bool> {
        let was_reachable = self.reachable;
        self.scopes.push(Scope::default());
        let mut falls = true;
        for stmt in &mut b.stmts {
            self.reachable = was_reachable && falls;
            falls &= self.stmt(stmt)?;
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
                        if let ExprKind::Ident(alias) = &expr.kind {
                            if matches!(self.lookup(alias), Some(Binding::Loan(_))) {
                                return Err(error(
                                    at,
                                    "reborrow a vector loan explicitly with &* or &mut *",
                                ));
                            }
                        }
                        self.bind(name.clone(), Binding::Loan(id));
                    } else if self.lookup(name).is_none() {
                        self.bind(name.clone(), Binding::Scalar);
                    }
                } else {
                    if let Some(value) = value {
                        self.expr(value)?;
                    }
                    if matches!(self.lookup(name), Some(Binding::Loan(_))) {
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
                let drops = self.drops(0, at);
                *value = self.stash_then(value.take(), drops, at);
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
                        || self
                            .lookup(name)
                            .is_some_and(|b| matches!(b, Binding::Owner(_) | Binding::Loan(_)))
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
                    self.expr(&mut x)?;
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
                        operation(Op::Push, vec![ident(&tmp, at), ident(&value, at)], at),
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
            ExprKind::Call { callee, mut args, turbofish: None } => {
                let ExprKind::Ident(name) = &callee.kind else {
                    return Err(error(at, "expected a call returning an owned vector"));
                };
                if self.boundaries.get(name).and_then(|sig| sig.result) != Some(kind) {
                    return Err(error(at, format!("`{name}` does not return a vector of the required element type")));
                }
                self.arguments(name, &mut args, at)?;
                Ok(Expr::new(ExprKind::Call { callee, args, turbofish: None }, at))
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
                Stmt::Expr(operation(Op::Drop, vec![ident(&tmp, at)], at)),
            ],
            None,
            at,
        ))
    }

    fn replace(&mut self, id: usize, value: Expr, at: Span) -> Check<Expr> {
        self.may_change(id, at)?;
        let value = self.initialize(self.owners[id].kind, value)?;
        let tmp = self.temporary();
        let name = self.owners[id].name.clone();
        self.live[id] = true;
        Ok(block(
            vec![
                binding(tmp.clone(), false, value),
                Stmt::Expr(self.drop_value(id, at)),
                Stmt::Expr(assign(ident(&name, at), ident(&tmp, at))),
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
            self.expr(arg)?;
            let tmp = self.temporary();
            stmts.push(binding(
                tmp.clone(),
                false,
                std::mem::replace(arg, unit(at)),
            ));
            actual.push(ident(&tmp, at));
        }
        self.frozen.pop();
        let call = operation(op, actual, at);
        let result = if op == Op::Push {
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
                } else if let ExprKind::Index { base, index } = &mut target.kind {
                    if let Some(id) = self.owner(base) {
                        if *op != AssignOp::Plain {
                            return Err(error(at, "use plain assignment for a vector element"));
                        }
                        self.access(base, id, true)?;
                        // Assignment evaluates the value first, then the
                        // index. Keep the vector valid through both operands.
                        self.frozen.push(id);
                        self.expr(value)?;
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
                                Op::Set,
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
                if let Some(id) = self.owner(base) {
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
                        self.arguments(name, args, at)?;
                        return Ok(());
                    }
                }
                if let ExprKind::Member {
                    base,
                    field,
                    optional: false,
                } = &callee.kind
                {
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
