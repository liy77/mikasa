//! `static` items the program changes: numbers, bools and the atomics of `@atomic`. Each one
//! owns a 64-bit cell that lives as long as the program, and every use of its name becomes an
//! operation on that cell, which is indivisible on all backends. One nobody changes stays a
//! constant.
use super::*;
use std::cell::{Cell, RefCell};

pub const LOAD: &str = "<static load>";
pub const STORE: &str = "<static store>";
pub const SWAP: &str = "<static swap>";
pub const ADD: &str = "<static add>";
/// Cells one program can have.
pub const MAX: usize = 4096;

/// Arguments of a cell operation, the cell included; no source can write these names.
pub fn arity(name: &str) -> Option<usize> {
    match name {
        LOAD => Some(1),
        STORE | SWAP | ADD => Some(2),
        _ => None,
    }
}

/// Whether an import of `@atomic` only names what static items use.
pub fn import(names: &[String]) -> bool {
    !names.is_empty()
        && names
            .iter()
            .all(|n| n == "Ordering" || Kind::atomic(n).is_some())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Int,
    Bool,
    Float,
    /// Bits kept, and whether the top one is the sign.
    Narrow(u32, bool),
}
impl Kind {
    fn atomic(name: &str) -> Option<Self> {
        Some(match name {
            "AtomicBool" => Self::Bool,
            "AtomicI64" | "AtomicU64" | "AtomicIsize" | "AtomicUsize" => Self::Int,
            "AtomicI32" => Self::Narrow(32, true),
            "AtomicU32" => Self::Narrow(32, false),
            "AtomicI16" => Self::Narrow(16, true),
            "AtomicU16" => Self::Narrow(16, false),
            "AtomicI8" => Self::Narrow(8, true),
            "AtomicU8" => Self::Narrow(8, false),
            _ => return None,
        })
    }
}

#[derive(Clone, Copy)]
struct Slot {
    index: usize,
    kind: Kind,
    atomic: bool,
}

fn make(kind: ExprKind, span: Span) -> Expr {
    Expr::new(kind, span)
}
fn int(n: i64, span: Span) -> Expr {
    make(ExprKind::Literal(Literal::Int(n)), span)
}
fn call(name: &str, args: Vec<Expr>, span: Span) -> Expr {
    make(
        ExprKind::Call {
            callee: Box::new(make(ExprKind::Ident(name.to_owned()), span)),
            args,
            turbofish: None,
        },
        span,
    )
}
fn binary(op: BinOp, lhs: Expr, rhs: Expr, span: Span) -> Expr {
    make(
        ExprKind::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        },
        span,
    )
}

impl Slot {
    fn encode(self, value: Expr) -> Expr {
        let span = value.span;
        match self.kind {
            Kind::Int | Kind::Narrow(..) => value,
            Kind::Bool => make(
                ExprKind::Ternary {
                    cond: Box::new(value),
                    then: Box::new(int(1, span)),
                    els: Box::new(int(0, span)),
                },
                span,
            ),
            Kind::Float => call("native_math_to_bits64", vec![value], span),
        }
    }
    /// A narrow counter wraps as its own type does: the cell may hold more bits.
    fn decode(self, cell: Expr) -> Expr {
        let span = cell.span;
        match self.kind {
            Kind::Int => cell,
            Kind::Bool => binary(BinOp::Ne, cell, int(0, span), span),
            Kind::Float => call("native_math_from_bits64", vec![cell], span),
            Kind::Narrow(bits, signed) => {
                let low = binary(BinOp::BitAnd, cell, int((1 << bits) - 1, span), span);
                if !signed {
                    return low;
                }
                let top = 1 << (bits - 1);
                let flipped = binary(BinOp::BitXor, low, int(top, span), span);
                binary(BinOp::Sub, flipped, int(top, span), span)
            }
        }
    }
    fn cell(self, span: Span) -> Expr {
        int(self.index as i64, span)
    }
    fn load(self, span: Span) -> Expr {
        self.decode(call(LOAD, vec![self.cell(span)], span))
    }
    fn store(self, value: Expr, span: Span) -> Expr {
        call(STORE, vec![self.cell(span), self.encode(value)], span)
    }
}

/// The statics in reach, less the ones a local name hides.
#[derive(Clone)]
struct Uses<'a> {
    slots: HashMap<String, Slot>,
    shared: &'a Shared,
}
#[derive(Default)]
struct Shared {
    written: RefCell<HashSet<String>>,
    failed: RefCell<Option<ProgramError>>,
}

fn operator(op: AssignOp) -> Option<BinOp> {
    Some(match op {
        AssignOp::Plain => return None,
        AssignOp::Add => BinOp::Add,
        AssignOp::Sub => BinOp::Sub,
        AssignOp::Mul => BinOp::Mul,
        AssignOp::Div => BinOp::Div,
        AssignOp::Rem => BinOp::Rem,
        AssignOp::BitAnd => BinOp::BitAnd,
        AssignOp::BitOr => BinOp::BitOr,
        AssignOp::BitXor => BinOp::BitXor,
        AssignOp::Shl => BinOp::Shl,
        AssignOp::Shr => BinOp::Shr,
    })
}

impl Uses<'_> {
    fn fail(&self, span: Span, message: String) {
        self.shared
            .failed
            .borrow_mut()
            .get_or_insert_with(|| error(span, message));
    }
    fn without(&self, names: &[String]) -> Self {
        let mut inner = self.clone();
        for n in names {
            inner.slots.remove(n);
        }
        inner
    }
    fn under(&self, p: &Pattern) -> Self {
        let mut names = Vec::new();
        bound(p, &mut names);
        self.without(&names)
    }
    /// The static an expression names.
    fn named(&self, e: &Expr) -> Option<(String, Slot)> {
        let ExprKind::Ident(name) = &e.kind else {
            return None;
        };
        Some((name.clone(), *self.slots.get(name)?))
    }
    fn write(&self, name: &str, slot: Slot, span: Span) {
        self.shared.written.borrow_mut().insert(name.to_owned());
        if slot.atomic {
            self.fail(span, format!("atomic `{name}` changes through its methods"));
        }
    }
    fn method(
        &self,
        name: &str,
        slot: Slot,
        field: &str,
        args: &mut Vec<Expr>,
        span: Span,
    ) -> Expr {
        args.iter_mut().for_each(|a| self.expr(a));
        // The last argument is the ordering; every cell operation is sequentially consistent.
        let ordering = args.pop().is_some_and(|a| match &a.kind {
            ExprKind::Path { segments } => {
                segments.len() > 1 && segments[segments.len() - 2] == "Ordering"
            }
            _ => false,
        });
        let count = slot.kind != Kind::Bool;
        let value = args.pop();
        let cell = slot.cell(span);
        match (field, value) {
            _ if !ordering || !args.is_empty() => {}
            ("load", None) => return slot.load(span),
            ("store", Some(v)) => return slot.store(v, span),
            ("swap", Some(v)) => return slot.decode(call(SWAP, vec![cell, slot.encode(v)], span)),
            ("fetch_add", Some(v)) if count => return slot.decode(call(ADD, vec![cell, v], span)),
            ("fetch_sub", Some(v)) if count => {
                let less = binary(BinOp::Sub, int(0, span), v, span);
                return slot.decode(call(ADD, vec![cell, less], span));
            }
            _ => {}
        }
        self.fail(
            span,
            format!("static `{name}`: `{field}` is not one of load, store, swap, fetch_add and fetch_sub with an Ordering"),
        );
        int(0, span)
    }
    fn expr(&self, e: &mut Expr) {
        if self.slots.is_empty() {
            return;
        }
        let span = e.span;
        match &mut e.kind {
            ExprKind::Ident(_) => {
                if let Some((name, slot)) = self.named(e) {
                    if slot.atomic {
                        self.fail(span, format!("read the atomic `{name}` with `load`"));
                    }
                    *e = slot.load(span);
                }
            }
            ExprKind::Assign { target, op, value } => {
                self.expr(value);
                let Some((name, slot)) = self.named(target) else {
                    self.expr(target);
                    return;
                };
                self.write(&name, slot, span);
                let value = std::mem::replace(&mut **value, int(0, span));
                let value = match operator(*op) {
                    Some(op) => binary(op, slot.load(span), value, span),
                    None => value,
                };
                *e = slot.store(value, span);
            }
            ExprKind::Call { callee, args, .. } => {
                if let ExprKind::Member { base, field, .. } = &callee.kind {
                    if let Some((name, slot)) = self.named(base).filter(|(_, s)| s.atomic) {
                        let field = field.clone();
                        *e = self.method(&name, slot, &field, args, span);
                        return;
                    }
                }
                if !matches!(callee.kind, ExprKind::Ident(_)) {
                    self.expr(callee);
                }
                args.iter_mut().for_each(|a| self.expr(a));
            }
            ExprKind::Closure { params, body } => self.without(params).expr(body),
            ExprKind::Match { scrutinee, arms } => {
                self.expr(scrutinee);
                for arm in arms {
                    let inner = self.under(&arm.pattern);
                    if let Some(guard) = &mut arm.guard {
                        inner.expr(guard);
                    }
                    inner.expr(&mut arm.body);
                }
            }
            _ => children(e, &mut |node| match node {
                Node::Expr(e) => self.expr(e),
                Node::Block(b) => self.block(b),
            }),
        }
    }
    fn block(&self, b: &mut Block) {
        let mut inner = self.clone();
        for s in &mut b.stmts {
            inner.stmt(s);
        }
        if let Some(tail) = &mut b.tail {
            inner.expr(tail);
        }
    }
    fn stmt(&mut self, s: &mut Stmt) {
        let span = s.span();
        match s {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                ..
            } => {
                if let Some(e) = value {
                    self.expr(e);
                }
                // `NAME = value` gives a new value to a static in reach.
                match (self.slots.get(name).copied(), value.take()) {
                    (Some(slot), Some(e)) if !*mutable && ty.is_none() => {
                        self.write(name, slot, span);
                        *s = Stmt::Expr(slot.store(e, span));
                    }
                    (_, e) => {
                        *value = e;
                        self.slots.remove(name);
                    }
                }
            }
            Stmt::IncDec { target, inc, .. } => match self.named(target) {
                Some((name, slot)) => {
                    self.write(&name, slot, span);
                    let op = if *inc { BinOp::Add } else { BinOp::Sub };
                    let next = binary(op, slot.load(span), int(1, span), span);
                    *s = Stmt::Expr(slot.store(next, span));
                }
                None => self.expr(target),
            },
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                self.expr(cond);
                match let_pattern {
                    Some(p) => self.under(p).block(then),
                    None => self.block(then),
                }
                if let Some(els) = els {
                    self.clone().stmt(els);
                }
            }
            Stmt::While {
                cond,
                let_pattern,
                body,
                ..
            } => {
                self.expr(cond);
                match let_pattern {
                    Some(p) => self.under(p).block(body),
                    None => self.block(body),
                }
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                self.expr(iter);
                self.under(pattern).block(body);
            }
            Stmt::Guard {
                cond,
                let_pattern,
                els,
                ..
            } => {
                self.expr(cond);
                self.block(els);
                if let Some(p) = let_pattern {
                    *self = self.under(p);
                }
            }
            _ => stmt_children(s, &mut |node| match node {
                Node::Expr(e) => self.expr(e),
                Node::Block(b) => self.block(b),
            }),
        }
    }
    fn function(&self, params: &[crate::program::Param], body: &mut Block) {
        let names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
        self.without(&names).block(body);
    }
    fn item(&self, item: &mut Item) {
        match item {
            Item::Function { params, body, .. } | Item::GenericFunction { params, body, .. } => {
                self.function(params, body)
            }
            Item::Impl { items, .. } | Item::Trait { items, .. } => {
                items.iter_mut().for_each(|i| self.item(i))
            }
            Item::Class { members, .. } => {
                for m in members {
                    if let ClassMember::Method { params, body, .. }
                    | ClassMember::Constructor { params, body, .. } = m
                    {
                        self.function(params, body);
                    }
                }
            }
            Item::Test { body, .. } => self.block(body),
            Item::Stmt(s) => self.clone().stmt(s),
            _ => {}
        }
    }
}

/// A first value that runs nothing.
fn fixed(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Literal(_) => literal(e),
        ExprKind::Ident(_) => true,
        ExprKind::Unary { expr, .. } => fixed(expr),
        ExprKind::Binary { lhs, rhs, .. } => fixed(lhs) && fixed(rhs),
        _ => false,
    }
}

pub(super) fn lower(items: &mut Vec<Item>) -> Check<()> {
    if !items
        .iter()
        .any(|i| matches!(i, Item::Const { changes: true, .. }))
    {
        return Ok(());
    }
    // Which plain statics change is only known after a look at every use.
    let trial = Shared::default();
    let all = slots(items, None)?;
    let uses = Uses {
        slots: all,
        shared: &trial,
    };
    items.clone().iter_mut().for_each(|i| uses.item(i));
    let written = trial.written.into_inner();
    let slots = slots(items, Some(&written))?;
    if slots.is_empty() {
        return Ok(());
    }

    let mut first = Vec::new();
    let mut kept = Vec::with_capacity(items.len());
    for item in std::mem::take(items) {
        match item {
            Item::Const {
                name,
                value,
                changes: true,
                span,
                ..
            } if slots.contains_key(&name) => {
                let slot = slots[&name];
                let value = if slot.atomic {
                    inner(value, span)?
                } else {
                    value
                };
                if !fixed(&value) {
                    return Err(error(
                        span,
                        format!("static `{name}` needs a constant value"),
                    ));
                }
                first.push(Item::Stmt(Stmt::Expr(slot.store(value, span))));
            }
            item => kept.push(item),
        }
    }
    let shared = Shared::default();
    let uses = Uses {
        slots,
        shared: &shared,
    };
    kept.iter_mut().for_each(|i| uses.item(i));
    if let Some(e) = shared.failed.into_inner() {
        return Err(e);
    }
    // A test runs without the statements of the file.
    let begin: Vec<Stmt> = first
        .iter()
        .filter_map(|i| match i {
            Item::Stmt(s) => Some(s.clone()),
            _ => None,
        })
        .collect();
    for item in &mut kept {
        if let Item::Test { body, .. } = item {
            body.stmts.splice(0..0, begin.iter().cloned());
        }
    }
    first.append(&mut kept);
    *items = first;
    Ok(())
}

/// `AtomicBool::new(false)` as `false`.
fn inner(value: Expr, span: Span) -> Check<Expr> {
    if let ExprKind::Call {
        callee, mut args, ..
    } = value.kind
    {
        if let ExprKind::Path { segments } = &callee.kind {
            if args.len() == 1
                && segments.last().is_some_and(|s| s == "new")
                && segments.len() > 1
                && Kind::atomic(&segments[segments.len() - 2]).is_some()
            {
                return Ok(args.remove(0));
            }
        }
    }
    Err(error(span, "an atomic static starts with its type's `new`"))
}

fn slots(items: &[Item], written: Option<&HashSet<String>>) -> Check<HashMap<String, Slot>> {
    let mut found = HashMap::new();
    let next = Cell::new(0);
    for item in items {
        let Item::Const {
            name,
            ty,
            changes: true,
            span,
            ..
        } = item
        else {
            continue;
        };
        let atomic = match ty {
            Type::Named(n, args) if args.is_empty() => {
                Kind::atomic(n.rsplit("::").next().unwrap_or(n))
            }
            _ => None,
        };
        if atomic.is_none() && written.is_some_and(|w| !w.contains(name)) {
            continue;
        }
        let kind = match (atomic, ty) {
            (Some(kind), _) => kind,
            (_, Type::Int) => Kind::Int,
            (_, Type::Bool) => Kind::Bool,
            (_, Type::Float) => Kind::Float,
            // Only an error once something changes it.
            _ if written.is_none() => Kind::Int,
            _ => {
                return Err(error(
                    *span,
                    format!("static `{name}` changes, and only int, bool, f64 and atomic ones can"),
                ))
            }
        };
        let slot = Slot {
            index: next.replace(next.get() + 1),
            kind,
            atomic: atomic.is_some(),
        };
        if slot.index >= MAX {
            return Err(error(*span, "too many static items"));
        }
        if found.insert(name.clone(), slot).is_some() {
            return Err(error(*span, format!("static `{name}` is declared twice")));
        }
    }
    Ok(found)
}
