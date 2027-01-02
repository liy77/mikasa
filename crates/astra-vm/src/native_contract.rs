//! Native-only checks on the existing Mikasa AST. This pass never reparses a
//! source file, changes the serialized AST, or emits machine addresses.
//!
//! * `IntRange<lo, hi>` is inclusive. Unknown facts cannot satisfy a proper
//!   subrange; a mutable slot retains only the invariant checked on *every*
//!   write. Immutable arguments can be narrowed by an integer comparison.
//! * `Pure<T>` forbids IO, `IO<T>` declares it. Other functions infer effects.
//!   Check the whole call graph, including forward calls and recursive cycles.
//! * `r = &x` and `r = &mut x` borrow existing local slots until the last
//!   reachable use, including loop backedges. Reborrows (`s = &mut *r`)
//!   cannot acquire stronger permissions than their source. No loan escapes.
//!
//! Scalar types, arity, control flow and target support are checked by the
//! backend after this pass. This is not a heap or interprocedural lifetime model.

#![forbid(unsafe_code)]

pub(crate) mod ast_walk;
mod checked_source;
pub(crate) use checked_source::BROKEN_CONTRACT;
mod liveness;
mod named_adt;
pub(crate) mod owned_heap;
mod reference_calls;
mod reserved_libraries;
pub(crate) mod resource_drop;
mod result;
pub(crate) mod source_forms;
pub(crate) use source_forms::link_sync;
pub(crate) mod order;
mod tuple_vector;
pub(crate) mod values;
mod writeback;
use liveness::{Liveness, Point};

use crate::native::StreamOp;
use mikasa_syntax::{
    ast::Span,
    expr::{
        type_from_source, AssignOp, BinOp, Block, Expr, ExprKind, Literal, Pattern, Stmt, StrPart,
        Type, UnOp,
    },
    program::{Item, Program},
};
use std::collections::{HashMap, HashSet, VecDeque};

type Check<T> = Result<T, String>;

fn error(at: Span, message: impl std::fmt::Display) -> String {
    format!("native contract @ {}..{}: {message}", at.start, at.end)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bounds(i64, i64);

impl Bounds {
    const ANY: Self = Self(i64::MIN, i64::MAX);

    fn require(self, actual: Self, at: Span, context: &str) -> Check<()> {
        if actual.0 < self.0 || actual.1 > self.1 {
            return Err(error(
                at,
                format!(
                    "cannot prove {context} is in IntRange<{}, {}> (possible {}..={})",
                    self.0, self.1, actual.0, actual.1
                ),
            ));
        }
        Ok(())
    }

    fn join(self, rhs: Self) -> Self {
        Self(self.0.min(rhs.0), self.1.max(rhs.1))
    }

    // All intermediate endpoint products/sums of two i64s fit in i128.
    // Never wrap or saturate a result to claim a narrower proof.
    fn binary(self, op: BinOp, rhs: Self) -> Self {
        let (a, b, c, d) = (self.0 as i128, self.1 as i128, rhs.0 as i128, rhs.1 as i128);
        let (lo, hi) = match op {
            BinOp::Add => (a + c, b + d),
            BinOp::Sub => (a - d, b - c),
            BinOp::Mul => (
                (a * c).min(a * d).min(b * c).min(b * d),
                (a * c).max(a * d).max(b * c).max(b * d),
            ),
            _ => return Self::ANY,
        };
        match (i64::try_from(lo), i64::try_from(hi)) {
            (Ok(lo), Ok(hi)) => Self(lo, hi),
            _ => Self::ANY,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Effect {
    Pure,
    Io,
}

// Unrecognized types are not erased: the backend must reject them. The
// shared parser keeps generic named applications as normalized spellings.
fn bounds(ty: &mut Option<Type>, at: Span) -> Check<Bounds> {
    let Some(Type::Named(name, args)) = ty else {
        return Ok(Bounds::ANY);
    };
    if !args.is_empty() {
        return Ok(Bounds::ANY);
    }
    let interval = match name.as_str() {
        "Positive" => Bounds(1, i64::MAX),
        "NonNegative" => Bounds(0, i64::MAX),
        s if s.starts_with("IntRange<") => {
            let invalid = || error(at, "expected IntRange<lo, hi> with ordered i64 bounds");
            let (lo, hi) = s
                .strip_prefix("IntRange<")
                .and_then(|s| s.strip_suffix('>'))
                .and_then(|s| s.split_once(','))
                .ok_or_else(invalid)?;
            let low = lo.trim().parse::<i64>().map_err(|_| invalid())?;
            let high = hi.trim().parse::<i64>().map_err(|_| invalid())?;
            if low > high {
                return Err(invalid());
            }
            Bounds(low, high)
        }
        _ => return Ok(Bounds::ANY),
    };
    *ty = Some(Type::Int);
    Ok(interval)
}

fn effect(ty: &mut Option<Type>) -> Option<Effect> {
    let Some(Type::Named(name, args)) = ty else {
        return None;
    };
    if !args.is_empty() {
        return None;
    }
    for (prefix, effect) in [("Pure<", Effect::Pure), ("IO<", Effect::Io)] {
        if let Some(inner) = name.strip_prefix(prefix).and_then(|s| s.strip_suffix('>')) {
            *ty = Some(type_from_source(inner));
            return Some(effect);
        }
    }
    None
}

struct Signature {
    params: Vec<Bounds>,
    result: Bounds,
    effect: Option<Effect>,
    span: Span,
}

#[derive(Clone, PartialEq, Eq)]
struct Contract {
    params: Vec<Bounds>,
    result: Bounds,
    effect: Option<Effect>,
}

impl Signature {
    fn contract(&self) -> Contract {
        Contract {
            params: self.params.clone(),
            result: self.result,
            effect: self.effect,
        }
    }

    fn matches(&self, key: &Contract) -> bool {
        self.params == key.params && self.result == key.result && self.effect == key.effect
    }
}

#[derive(Default)]
pub(crate) struct ProofCache {
    entries: HashMap<String, Proof>,
}

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ProofStats {
    pub(crate) reused: usize,
    pub(crate) checked: usize,
}

struct Proof {
    params: Vec<mikasa_syntax::program::Param>,
    original: Block,
    // When lowering changed bindings (e.g. a local loan), replay the
    // checked body only for a byte-identical AST key. For unchanged bodies
    // don't copy the body back at all.
    lowered: Option<(Vec<u8>, Block)>,
    key: Contract,
    deps: Vec<(String, Contract)>,
    output: bool,
    heap: bool,
}

impl Proof {
    fn valid(
        &self,
        params: &[mikasa_syntax::program::Param],
        body: &Block,
        sig: &Signature,
        functions: &HashMap<String, Signature>,
        heap: bool,
    ) -> bool {
        self.heap == heap
            && self.params == params
            && self.original == *body
            && sig.matches(&self.key)
            && self.deps.iter().all(|(name, contract)| {
                functions.get(name).is_some_and(|sig| sig.matches(contract))
            })
            && self.lowered.as_ref().is_none_or(|(bytes, _)| {
                bincode::serialize(body).is_ok_and(|current| current == *bytes)
            })
    }
}

fn is_output(name: &str) -> bool {
    matches!(name, "print" | "println" | "eprint" | "eprintln")
}

/// Check contracts and lower them to ordinary typed scalar operations. A
/// rejected program is never partially rewritten in the caller's AST.
pub fn prepare(input: &Program) -> Check<Program> {
    prepare_owned(input.clone())
}

pub(crate) fn prepare_owned(program: Program) -> Check<Program> {
    prepare_with_cache(program, None, &mut ProofStats::default())
}

pub(crate) fn prepare_with_cache(
    program: Program,
    cache: Option<&mut ProofCache>,
    stats: &mut ProofStats,
) -> Check<Program> {
    prepare_backend(program, cache, stats, false, false, false)
}

#[cfg(feature = "jit")]
pub(crate) fn prepare_jit(program: Program, collection_reads: bool) -> Check<Program> {
    // No cached proof carries this JIT-only syntax allowance to AOT/owned.
    prepare_backend(
        program,
        None,
        &mut ProofStats::default(),
        true,
        collection_reads,
        false,
    )
}

pub(crate) const NATIVE_TEXT_SLICE: &str = "<native text slice>";
pub(crate) const NATIVE_TEXT_FROM_BYTES: &str = "<native text from bytes>";
pub(crate) const NATIVE_CSV_FROM_BYTES: &str = "<native csv from bytes>";
pub(crate) const NATIVE_TEXT_PACK: &str = "<native text pack>";
pub(crate) const NATIVE_TEXT_UNPACK: &str = "<native text unpack>";
pub(crate) const NATIVE_FS_HOST_WINDOWS: &str = "<native fs host windows>";
pub(crate) const NATIVE_FS_STATUS: &str = "<native fs status>";
pub(crate) const NATIVE_FS_READ: &str = "<native fs read>";
pub(crate) const NATIVE_FS_LIST: &str = "<native fs list>";
pub(crate) const NATIVE_FS_WRITE: &str = "<native fs write>";
pub(crate) const NATIVE_FS_NAMES_LEN: &str = "<native fs names len>";
pub(crate) const NATIVE_FS_NAMES_GET: &str = "<native fs names get>";
pub(crate) const NATIVE_FS_OP: &str = "<native fs op>";
/// Host operations of classic `@std`; see runtime/mikasa_host.c.
pub(crate) const NATIVE_HOST_OP: &str = "<native host op>";
pub(crate) const NATIVE_HOST_TEXT: &str = "<native host text>";
/// Text construction of the bundled library, bounded only by the arena.
pub(crate) const NATIVE_TEXT_CUT: &str = "<native text cut>";
pub(crate) const NATIVE_TEXT_JOIN_BYTES: &str = "<native text from valid bytes>";
/// Bundled conversions the backends call for `to_string()` on a scalar.
pub(crate) const NATIVE_INT_TEXT: &str = "<native int text>";
pub(crate) const NATIVE_BOOL_TEXT: &str = "<native bool text>";

// Only the standalone CLI reaches this after sealing the bundled text source.
pub(crate) fn prepare_native_text(program: Program) -> Check<Program> {
    prepare_backend(
        program,
        None,
        &mut ProofStats::default(),
        false,
        false,
        true,
    )
}

/// Direct text operations for a program without a linked library. Its
/// `Result` values keep the rules of ordinary checked code.
pub(crate) fn prepare_direct_text(program: Program) -> Check<Program> {
    prepare_backend_inner(
        program,
        None,
        &mut ProofStats::default(),
        false,
        false,
        true,
        false,
        None,
    )
}

#[derive(Clone, Debug)]
pub struct BorrowDiagnostic {
    pub code: &'static str,
    pub message: String,
    pub conflict: Span,
    pub origin: Span,
    pub witness: Option<Span>,
    pub owner: String,
    pub loan: String,
    pub live_loan: String,
}

/// Runs the actual uncached scalar contract pass. An unrelated rejection stays an error.
pub fn explain_borrow(input: &Program) -> Result<Option<BorrowDiagnostic>, String> {
    let sink = std::cell::RefCell::new(None);
    let result = prepare_backend_inner(
        input.clone(),
        None,
        &mut ProofStats::default(),
        false,
        false,
        false,
        false,
        Some(&sink),
    );
    match (result, sink.into_inner()) {
        (Ok(_), _) => Ok(None),
        (Err(_), Some(diagnostic)) => Ok(Some(diagnostic)),
        (Err(error), None) => Err(error),
    }
}

fn prepare_backend(
    program: Program,
    cache: Option<&mut ProofCache>,
    stats: &mut ProofStats,
    jit: bool,
    collection_reads: bool,
    native_text: bool,
) -> Check<Program> {
    prepare_backend_inner(
        program,
        cache,
        stats,
        jit,
        collection_reads,
        native_text,
        native_text,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn prepare_backend_inner(
    mut program: Program,
    mut cache: Option<&mut ProofCache>,
    stats: &mut ProofStats,
    jit: bool,
    collection_reads: bool,
    native_text: bool,
    result_text: bool,
    sink: Option<&std::cell::RefCell<Option<BorrowDiagnostic>>>,
) -> Check<Program> {
    if let Some(e) = program.errors.first() {
        return Err(error(e.span, &e.message));
    }
    if crate::stdlib_pqc::imports(&program.items) {
        return Err("pqc is not supported in Astra native, JIT or checked ownership mode".into());
    }
    reserved_libraries::reject_unsupported_imports(&program.items)?;
    mikasa_syntax::repr::expand_astra(&mut program).map_err(|e| error(e.span, &e.message))?;
    crate::native_derives::expand(&mut program)?;
    // Fx.map is a plan combinator. Specialize it before source_forms
    // infers a vector type for ordinary map/filter closures.
    let fx = crate::generics::has_fx(&program);
    if fx {
        crate::generics::expand(&mut program)?;
    }
    crate::generics::classes::expand(&mut program)?;
    checked_source::prepare_early(&mut program, jit)?;
    if !fx {
        crate::generics::expand(&mut program)?;
    }
    let checked_results = result::lower(&mut program, result_text)?;
    resource_drop::lower(&mut program)?;
    let named_adts = named_adt::lower(&mut program, native_text)?;
    let heap = owned_heap::lower(&mut program)?;
    reference_calls::lower(&mut program)?;
    checked_source::prepare_late(&mut program)?;
    let mut functions = HashMap::new();
    for item in &mut program.items {
        if let Item::Function {
            name,
            params,
            return_type,
            is_unsafe,
            span,
            ..
        } = item
        {
            if *is_unsafe {
                return Err(error(
                    *span,
                    "unsafe functions are forbidden in native mode",
                ));
            }
            if is_output(name)
                || name == "dbg"
                || StreamOp::named(name).is_some()
                || crate::native_ir::service::Op::named(name).is_some()
                || crate::native_ir::math_bits::Op::named(name).is_some()
                || name.starts_with(owned_heap::PREFIX)
                || functions.contains_key(name)
            {
                return Err(error(
                    *span,
                    format!("reserved or duplicate function `{name}`"),
                ));
            }
            let effect = effect(return_type);
            let result = bounds(return_type, *span)?;
            let params = params
                .iter_mut()
                .map(|p| bounds(&mut p.ty, p.span))
                .collect::<Check<_>>()?;
            functions.insert(
                name.clone(),
                Signature {
                    params,
                    result,
                    effect,
                    span: *span,
                },
            );
        }
    }

    if let Some(cache) = cache.as_mut() {
        cache.entries.retain(|name, _| functions.contains_key(name));
    }
    let mut callers: HashMap<String, Vec<String>> = HashMap::new();
    let mut work = VecDeque::new();
    let mut top = Checker::new(&functions, Bounds::ANY);
    top.sink = sink;
    top.heap = heap;
    top.collection_reads = collection_reads;
    top.native_text = native_text;
    top.flow = Liveness::at_top(&program.items, sink.is_some());
    for item in &mut program.items {
        match item {
            Item::Function {
                name, params, body, ..
            } => {
                let sig = &functions[name];
                if let Some(proof) = cache
                    .as_ref()
                    .and_then(|cache| cache.entries.get(name))
                    .filter(|proof| proof.valid(params, body, sig, &functions, heap))
                {
                    stats.reused += 1;
                    if let Some((_, lowered)) = &proof.lowered {
                        body.clone_from(lowered);
                    }
                    if proof.output || sig.effect == Some(Effect::Io) {
                        work.push_back(name.clone());
                    }
                    for (called, _) in &proof.deps {
                        callers
                            .entry(called.clone())
                            .or_default()
                            .push(name.clone());
                    }
                    continue;
                }
                stats.checked += 1;
                let original = cache.is_some().then(|| body.clone());
                let mut check = Checker::new(&functions, sig.result);
                check.sink = sink;
                check.heap = heap;
                check.collection_reads = collection_reads;
                check.native_text = native_text;
                for (param, &bound) in params.iter().zip(&sig.params) {
                    if check.local(&param.name).is_some() {
                        return Err(error(
                            param.span,
                            format!("duplicate parameter `{}`", param.name),
                        ));
                    }
                    check.bind(&param.name, false, bound);
                }
                let (tail, exits) = check.block(body)?;
                if !exits {
                    sig.result.require(tail, body.span, "function result")?;
                }
                if check.output || sig.effect == Some(Effect::Io) {
                    work.push_back(name.clone());
                }
                if let (Some(cache), Some(original)) = (cache.as_mut(), original) {
                    let lowered = if original == *body {
                        Some(None)
                    } else {
                        bincode::serialize(&original)
                            .ok()
                            .map(|bytes| Some((bytes, body.clone())))
                    };
                    if let Some(lowered) = lowered {
                        let deps = check
                            .calls
                            .iter()
                            .map(|called| (called.clone(), functions[called].contract()))
                            .collect();
                        cache.entries.insert(
                            name.clone(),
                            Proof {
                                params: params.clone(),
                                original,
                                lowered,
                                key: sig.contract(),
                                deps,
                                output: check.output,
                                heap,
                            },
                        );
                    }
                }
                for called in check.calls {
                    callers.entry(called).or_default().push(name.clone());
                }
            }
            Item::Stmt(stmt) => {
                top.stmt(stmt)?;
            }
            _ => {} // Target-specific item checks remain in the backend.
        }
    }
    let mut seen = HashSet::new();
    while let Some(name) = work.pop_front() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let sig = &functions[&name];
        if sig.effect == Some(Effect::Pure) {
            return Err(error(
                sig.span,
                format!("Pure function `{name}` can perform IO"),
            ));
        }
        if let Some(parents) = callers.remove(&name) {
            work.extend(parents);
        }
    }
    if named_adts || checked_results {
        let layout = crate::native_ir::Layout::new_backend(&program, jit)?;
        crate::native_ir::typed::Program::check_backend(&layout, native_text)?;
    }
    Ok(program)
}

#[derive(Clone, Copy)]
struct Local {
    mutable: bool,
    bound: Bounds,
}

struct Loan {
    origin: Span,
    name: String,
    owner: String,
    exclusive: bool,
    // Index of the parent reborrow. Prefix truncation on scope exit
    // preserves the indices of all enclosing loans.
    parent: Option<usize>,
}

struct Checker<'a> {
    sink: Option<&'a std::cell::RefCell<Option<BorrowDiagnostic>>>,
    functions: &'a HashMap<String, Signature>,
    result: Bounds,
    scopes: Vec<HashMap<String, Local>>,
    loans: Vec<Loan>,
    flow: Option<Liveness>,
    heap: bool,
    collection_reads: bool,
    native_text: bool,
    output: bool,
    in_unsafe: bool,
    calls: HashSet<String>,
}

impl<'a> Checker<'a> {
    fn new(functions: &'a HashMap<String, Signature>, result: Bounds) -> Self {
        Self {
            sink: None,
            functions,
            result,
            scopes: vec![HashMap::new()],
            loans: vec![],
            flow: None,
            heap: false,
            collection_reads: false,
            native_text: false,
            output: false,
            in_unsafe: false,
            calls: HashSet::new(),
        }
    }

    fn bind(&mut self, name: &str, mutable: bool, bound: Bounds) {
        self.scopes
            .last_mut()
            .unwrap()
            .insert(name.to_owned(), Local { mutable, bound });
    }

    fn local(&self, name: &str) -> Option<Local> {
        self.scopes.iter().rev().find_map(|s| s.get(name).copied())
    }

    fn live(&self, point: Point, loan: &Loan) -> bool {
        self.flow
            .as_ref()
            .is_none_or(|flow| flow.contains(point, &loan.name))
    }

    fn conflict(
        &self,
        owner: &str,
        via: Option<usize>,
        write: bool,
        point: Point,
    ) -> Option<(&Loan, &Loan)> {
        self.loans.iter().enumerate().find_map(|(index, loan)| {
            if loan.owner != owner || !self.live(point, loan) {
                return None;
            }
            // Walk the live loan's ancestry up to its common ancestor with
            // the access path. A shared reborrow of a mutable parent still
            // keeps the parent's exclusive permission against the root,
            // even if the parent is never used directly again. Two shared
            // children of that parent can read side by side, though.
            let mut through = via;
            let mut current = Some(index);
            while let Some(id) = current {
                // Parents always have smaller indices than their children.
                while let Some(child) = through.filter(|via| *via > id) {
                    through = self.loans[child].parent;
                }
                if through == Some(id) {
                    break;
                }
                let permission = &self.loans[id];
                if permission.exclusive || write {
                    return Some((permission, loan));
                }
                current = permission.parent;
            }
            None
        })
    }

    fn rejected_conflict(
        &self,
        at: Span,
        point: Point,
        permission: &Loan,
        live: &Loan,
        msg: String,
    ) -> String {
        let message = error(at, msg);
        if let Some(sink) = self.sink {
            *sink.borrow_mut() = Some(BorrowDiagnostic {
                code: "borrow.conflict",
                message: message.clone(),
                conflict: at,
                origin: permission.origin,
                witness: self
                    .flow
                    .as_ref()
                    .and_then(|flow| flow.witness(point, &live.name)),
                owner: permission.owner.clone(),
                loan: permission.name.clone(),
                live_loan: live.name.clone(),
            });
        }
        message
    }

    fn borrow(
        &mut self,
        name: &str,
        source: &Expr,
        exclusive: bool,
        at: Span,
        point: Point,
    ) -> Check<()> {
        if self.local(name).is_some() || self.loans.iter().any(|l| l.name == name) {
            return Err(error(at, "a loan needs a fresh binding"));
        }
        let (owner, parent) = match &source.kind {
            ExprKind::Ident(owner) => (owner.as_str(), None),
            ExprKind::Unary {
                op: UnOp::Deref,
                expr: alias,
            } => {
                let ExprKind::Ident(parent) = &alias.kind else {
                    return Err(error(at, "a reborrow requires a named local loan"));
                };
                let Some(id) = self.loans.iter().position(|l| l.name == *parent) else {
                    return Err(error(at, format!("`{parent}` is not a local loan")));
                };
                if exclusive && !self.loans[id].exclusive {
                    return Err(error(
                        at,
                        format!("cannot mutably reborrow shared loan `{parent}`"),
                    ));
                }
                (self.loans[id].owner.as_str(), Some(id))
            }
            _ => {
                return Err(error(
                    at,
                    "only named local slots or their loans can be borrowed",
                ))
            }
        };
        let slot = self.local(owner).ok_or_else(|| {
            error(
                at,
                format!("cannot borrow `{owner}`: expected an existing local"),
            )
        })?;
        if exclusive && !slot.mutable {
            return Err(error(
                at,
                format!("cannot mutably borrow immutable `{owner}`"),
            ));
        }
        if let Some((loan, live)) = self.conflict(owner, parent, exclusive, point) {
            return Err(self.rejected_conflict(
                at,
                point,
                loan,
                live,
                format!(
                    "conflicting loan of `{owner}` while `{}` is live",
                    loan.name
                ),
            ));
        }
        self.loans.push(Loan {
            origin: at,
            name: name.into(),
            owner: owner.into(),
            exclusive,
            parent,
        });
        Ok(())
    }

    fn access(&self, name: &str, write: bool, at: Span, point: Point) -> Check<Local> {
        if self.loans.iter().any(|l| l.name == name) {
            return Err(error(
                at,
                format!("loan `{name}` cannot escape; use *{name}"),
            ));
        }
        if let Some((loan, live)) = self.conflict(name, None, write, point) {
            return Err(self.rejected_conflict(
                at,
                point,
                loan,
                live,
                format!("cannot access `{name}` while borrowed by `{}`", loan.name),
            ));
        }
        let slot = self
            .local(name)
            .ok_or_else(|| error(at, format!("unknown local `{name}`")))?;
        if write && !slot.mutable {
            return Err(error(at, format!("cannot assign to immutable `{name}`")));
        }
        Ok(slot)
    }

    fn place(&self, expr: &mut Expr, write: bool) -> Check<Bounds> {
        let point = Point::Place(expr);
        match &expr.kind {
            ExprKind::Ident(name) => Ok(self.access(name, write, expr.span, point)?.bound),
            ExprKind::Unary {
                op: UnOp::Deref,
                expr: alias,
            } => {
                let ExprKind::Ident(name) = &alias.kind else {
                    return Err(error(expr.span, "dereference requires a named local loan"));
                };
                let id = self
                    .loans
                    .iter()
                    .position(|l| l.name == *name)
                    .ok_or_else(|| error(expr.span, format!("`{name}` is not a local loan")))?;
                let loan = &self.loans[id];
                if write && !loan.exclusive {
                    return Err(error(
                        expr.span,
                        format!("cannot write through shared loan `{name}`"),
                    ));
                }
                if let Some((child, live)) = self.conflict(&loan.owner, Some(id), write, point) {
                    return Err(self.rejected_conflict(
                        expr.span,
                        point,
                        child,
                        live,
                        format!(
                            "cannot access `{name}` while reborrowed by `{}`",
                            child.name
                        ),
                    ));
                }
                let owner = self
                    .local(&loan.owner)
                    .ok_or_else(|| error(expr.span, "loan outlives its owner"))?;
                expr.kind = ExprKind::Ident(loan.owner.clone());
                Ok(owner.bound)
            }
            _ => Err(error(
                expr.span,
                "expected a local or a dereferenced local loan",
            )),
        }
    }

    // Only record predicates that *both* hold on the observed path. The other
    // cases (a true disjunction / false conjunction) would require a union of
    // paths. Never turn either side alone into an unconditional guarantee.
    fn assume(&mut self, cond: &Expr, truth: bool) {
        if let ExprKind::Unary {
            op: UnOp::Not,
            expr,
        } = &cond.kind
        {
            self.assume(expr, !truth);
            return;
        }
        let ExprKind::Binary { op, lhs, rhs } = &cond.kind else {
            return;
        };
        if matches!((op, truth), (BinOp::And, true) | (BinOp::Or, false)) {
            self.assume(lhs, truth);
            self.assume(rhs, truth);
            return;
        }

        fn signed_literal(expr: &Expr) -> Option<i64> {
            match &expr.kind {
                ExprKind::Literal(Literal::Int(n)) => Some(*n),
                ExprKind::Unary {
                    op: UnOp::Neg,
                    expr,
                } => match expr.kind {
                    ExprKind::Literal(Literal::Int(n)) => n.checked_neg(),
                    _ => None,
                },
                _ => None,
            }
        }
        let (name, op, n) = match (&lhs.kind, &rhs.kind) {
            (ExprKind::Ident(name), _) => (name, *op, signed_literal(rhs)),
            (_, ExprKind::Ident(name)) => {
                let reversed = match op {
                    BinOp::Gt => BinOp::Lt,
                    BinOp::Ge => BinOp::Le,
                    BinOp::Lt => BinOp::Gt,
                    BinOp::Le => BinOp::Ge,
                    BinOp::Eq | BinOp::Ne => *op,
                    _ => return,
                };
                (name, reversed, signed_literal(lhs))
            }
            _ => return,
        };
        let Some(n) = n else { return };
        let Some(local) = self.local(name).filter(|v| !v.mutable) else {
            return;
        };
        let Bounds(lo, hi) = local.bound;
        let narrowed = match (op, truth) {
            (BinOp::Gt, true) | (BinOp::Le, false) => {
                n.checked_add(1).map(|min| Bounds(lo.max(min), hi))
            }
            (BinOp::Ge, true) | (BinOp::Lt, false) => Some(Bounds(lo.max(n), hi)),
            (BinOp::Lt, true) | (BinOp::Ge, false) => {
                n.checked_sub(1).map(|max| Bounds(lo, hi.min(max)))
            }
            (BinOp::Le, true) | (BinOp::Gt, false) => Some(Bounds(lo, hi.min(n))),
            (BinOp::Eq, true) | (BinOp::Ne, false) => Some(Bounds(lo.max(n), hi.min(n))),
            _ => None,
        };
        // Contradictory or overflowing bounds do not generate an invented fact.
        if let Some(bound) = narrowed.filter(|b| b.0 <= b.1) {
            self.bind(name, false, bound);
        }
    }

    fn branch<T>(
        &mut self,
        cond: &Expr,
        truth: bool,
        body: impl FnOnce(&mut Self) -> Check<T>,
    ) -> Check<T> {
        self.scopes.push(HashMap::new());
        self.assume(cond, truth);
        let result = body(self);
        self.scopes.pop();
        result
    }
    fn block(&mut self, block: &mut Block) -> Check<(Bounds, bool)> {
        // Pay for the flow graph only in the first block with local loans.
        // Inner blocks are already part of its control-flow graph.
        let new_flow = self.flow.is_none() && {
            self.flow = Liveness::in_block(block, self.sink.is_some());
            self.flow.is_some()
        };
        let prior = self.loans.len();
        self.scopes.push(HashMap::new());
        let mut exits = false;
        for stmt in &mut block.stmts {
            exits |= self.stmt(stmt)?;
        }
        let tail = self.optional(block.tail.as_deref_mut())?;
        self.scopes.pop();
        self.loans.truncate(prior);
        if new_flow {
            self.flow = None;
        }
        Ok((tail, exits))
    }

    fn optional(&mut self, expr: Option<&mut Expr>) -> Check<Bounds> {
        expr.map(|e| self.expr(e))
            .transpose()
            .map(|v| v.unwrap_or(Bounds::ANY))
    }

    fn stmt(&mut self, stmt: &mut Stmt) -> Check<bool> {
        let at = stmt.span();
        let point = Point::Binding(stmt);
        match stmt {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                ..
            } => {
                if let Some(Expr {
                    kind:
                        ExprKind::Unary {
                            op: op @ (UnOp::Ref | UnOp::RefMut),
                            expr,
                        },
                    ..
                }) = value
                {
                    if *mutable || ty.is_some() {
                        return Err(error(at, "a loan must be an unannotated immutable binding"));
                    }
                    self.borrow(name, expr, *op == UnOp::RefMut, at, point)?;
                    // This statement established a static alias. No address or
                    // snapshot needs to survive into code generation.
                    *stmt = Stmt::BlockStmt(Block {
                        stmts: vec![],
                        tail: None,
                        span: at,
                    });
                    return Ok(false);
                }
                let annotated = bounds(ty, at)?;
                let actual = self.optional(value.as_mut())?;
                annotated.require(actual, at, name)?;
                if self.local(name).is_some() || self.loans.iter().any(|l| l.name == *name) {
                    self.access(name, true, at, point)?
                        .bound
                        .require(actual, at, name)?;
                } else {
                    self.bind(name, *mutable, if *mutable { annotated } else { actual });
                }
            }
            Stmt::Return { value, .. } => {
                let actual = self.optional(value.as_mut())?;
                self.result.require(actual, at, "return value")?;
                return Ok(true);
            }
            Stmt::IncDec { target, inc, .. } => {
                let required = self.place(target, true)?;
                let op = if *inc { BinOp::Add } else { BinOp::Sub };
                required.require(required.binary(op, Bounds(1, 1)), at, "updated value")?;
            }
            Stmt::If {
                cond,
                let_pattern: None,
                then,
                els,
                ..
            } => {
                self.expr(cond)?;
                let (_, yes) = self.branch(cond, true, |s| s.block(then))?;
                let no = if let Some(other) = els {
                    self.branch(cond, false, |s| s.stmt(other))?
                } else {
                    false
                };
                return Ok(yes && no);
            }
            Stmt::While {
                cond,
                let_pattern: None,
                body,
                ..
            } => {
                self.expr(cond)?;
                self.branch(cond, true, |s| s.block(body))?;
            }
            Stmt::Loop { body, .. } => {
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
                    if self
                        .loans
                        .iter()
                        .any(|l| l.name == *name || (l.owner == *name && self.live(point, l)))
                    {
                        return Err(error(
                            at,
                            "loop variable cannot shadow a live loan or its owner",
                        ));
                    }
                    self.bind(name, false, Bounds::ANY);
                }
                self.block(body)?;
                self.scopes.pop();
            }
            // What an `unsafe` block adds is raw memory; everything else in it is
            // checked as outside.
            Stmt::Unsafe { body, .. } => {
                let outer = std::mem::replace(&mut self.in_unsafe, true);
                let exits = self.block(body).map(|done| done.1);
                self.in_unsafe = outer;
                return exits;
            }
            Stmt::BlockStmt(block) => return Ok(self.block(block)?.1),
            Stmt::Expr(expr) => {
                self.expr(expr)?;
            }
            Stmt::Break { .. } | Stmt::Continue { .. } => {}
            _ => return Err(error(at, "unsupported native statement")),
        }
        Ok(false)
    }

    fn expr(&mut self, expr: &mut Expr) -> Check<Bounds> {
        let at = expr.span;
        match &mut expr.kind {
            ExprKind::Literal(Literal::Int(n)) => return Ok(Bounds(*n, *n)),
            ExprKind::Literal(Literal::Str(t)) => {
                for p in &mut t.parts {
                    if let StrPart::Expr(e) = p {
                        self.expr(e)?;
                    }
                }
            }
            ExprKind::Literal(_) => {}
            ExprKind::Ident(_)
            | ExprKind::Unary {
                op: UnOp::Deref, ..
            } => return self.place(expr, false),
            ExprKind::Unary { op, expr: inner } => match op {
                UnOp::Neg => return Ok(Bounds(0, 0).binary(BinOp::Sub, self.expr(inner)?)),
                UnOp::Not => {
                    self.expr(inner)?;
                }
                _ => return Err(error(at, "a borrow must initialize a local loan")),
            },
            ExprKind::Binary { op, lhs, rhs } => {
                return Ok(self.expr(lhs)?.binary(*op, self.expr(rhs)?))
            }
            ExprKind::Cast { expr: inner, ty } => {
                if !matches!(ty, Type::Int | Type::Float | Type::Float32) {
                    return Err(error(at, "native numeric cast requires int, f32 or f64"));
                }
                self.expr(inner)?;
                return Ok(Bounds::ANY);
            }
            ExprKind::Range { start, end, .. } => {
                self.expr(start)?;
                self.expr(end)?;
            }
            ExprKind::Call {
                callee,
                args,
                turbofish: None,
            } => {
                if let ExprKind::Member {
                    base,
                    field,
                    optional: false,
                } = &mut callee.kind
                {
                    if crate::native_ir::is_float_method(field) && args.is_empty() {
                        self.expr(base)?;
                        return Ok(Bounds::ANY);
                    }
                    if self.collection_reads && field == "len" && args.is_empty() {
                        // Stage one checks bindings/effects. The typed JIT
                        // subsequently requires a real CSV row/table or JSON key list.
                        self.expr(base)?;
                        return Ok(Bounds(0, i64::MAX));
                    }
                    if self.native_text && field == "to_string" && args.is_empty() {
                        self.expr(base)?;
                        return Ok(Bounds::ANY);
                    }
                    if field == "to_float" && args.is_empty() {
                        self.expr(base)?;
                        return Ok(Bounds::ANY);
                    }
                    if matches!(field.as_str(), "byte_len" | "byte_at") {
                        let indexed = field == "byte_at";
                        if args.len() != usize::from(indexed) {
                            return Err(error(at, format!("invalid {field} arity")));
                        }
                        self.expr(base)?;
                        for arg in args {
                            self.expr(arg)?;
                        }
                        return Ok(if indexed {
                            Bounds(-1, 255)
                        } else {
                            Bounds(0, i64::MAX)
                        });
                    }
                }
                let ExprKind::Ident(name) = &callee.kind else {
                    return Err(error(at, "indirect calls are not supported in native mode"));
                };
                if let Some(arity) = crate::native::raw_memory_arity(name) {
                    if !self.in_unsafe {
                        return Err(error(at, format!("`{name}` needs an `unsafe` block")));
                    }
                    if args.len() != arity {
                        return Err(error(at, format!("`{name}` takes {arity} arguments")));
                    }
                    // A write or a new mapping must not be folded away.
                    self.output = true;
                    for arg in args {
                        self.expr(arg)?;
                    }
                    return Ok(Bounds::ANY);
                }
                if name == "dbg" {
                    self.output = true;
                    // The checked one-word ABI cannot return a tuple. Preserve
                    // the exact bounds of a single operand and its effects.
                    return match args.as_mut_slice() {
                        [] => Ok(Bounds::ANY),
                        [operand] => self.expr(operand),
                        _ => Err(error(at, "native/JIT dbg accepts zero or one operand; tuple results are not supported")),
                    };
                }
                if self.native_text {
                    if let Some(op) = crate::native_time::TimeOp::from_private(name) {
                        if args.len() != op.signature().0.len() {
                            return Err(error(at, "invalid private native time operation arity"));
                        }
                        if op.effectful() {
                            self.output = true;
                        }
                        for arg in args {
                            self.expr(arg)?;
                        }
                        return Ok(Bounds::ANY);
                    }
                    if let Some(arity) = crate::native_sync::arity(name) {
                        if args.len() != arity {
                            return Err(error(at, "invalid private native sync operation arity"));
                        }
                        self.output = true;
                        if let Some(worker) = crate::native_sync::spawn_worker(name) {
                            let sig = self.functions.get(worker).ok_or_else(|| {
                                error(at, format!("unknown native worker {worker}"))
                            })?;
                            if sig.params.len() != 1 {
                                return Err(error(at, "native worker must have one int input"));
                            }
                            let bound = sig.params[0];
                            let actual = self.expr(&mut args[0])?;
                            bound.require(actual, at, "native worker input")?;
                            self.calls.insert(worker.to_owned());
                        } else if let Some(worker) = crate::native_sync::spawn_noarg(name) {
                            let sig = self.functions.get(worker).ok_or_else(|| {
                                error(at, format!("unknown native worker {worker}"))
                            })?;
                            if !sig.params.is_empty() {
                                return Err(error(
                                    at,
                                    "native spawn worker must have no parameters",
                                ));
                            }
                            self.calls.insert(worker.to_owned());
                        } else {
                            for arg in args {
                                self.expr(arg)?;
                            }
                        }
                        return Ok(Bounds::ANY);
                    }
                    if let Some(op) =
                        crate::rust_only_concurrency::NativeAtomicOp::from_private(name)
                    {
                        if op.params().len() != args.len() {
                            return Err(error(at, "invalid private native atomic operation arity"));
                        }
                        // Reads and fences observe global process state too.
                        // The existing effect graph conservatively rejects all
                        // atomic calls from Pure functions and their callees.
                        self.output = true;
                        for arg in args {
                            self.expr(arg)?;
                        }
                        return Ok(Bounds::ANY);
                    }
                }
                if self.native_text
                    && matches!(
                        name.as_str(),
                        NATIVE_TEXT_SLICE
                            | NATIVE_TEXT_PACK
                            | NATIVE_TEXT_UNPACK
                            | NATIVE_TEXT_FROM_BYTES
                            | NATIVE_CSV_FROM_BYTES
                            | NATIVE_FS_HOST_WINDOWS
                            | NATIVE_FS_STATUS
                            | NATIVE_FS_READ
                            | NATIVE_FS_LIST
                            | NATIVE_FS_WRITE
                            | NATIVE_FS_NAMES_LEN
                            | NATIVE_FS_NAMES_GET
                            | NATIVE_FS_OP
                            | NATIVE_HOST_OP
                            | NATIVE_HOST_TEXT
                            | NATIVE_TEXT_CUT
                            | NATIVE_TEXT_JOIN_BYTES
                    )
                {
                    let arity = match name.as_str() {
                        NATIVE_TEXT_SLICE | NATIVE_TEXT_CUT | NATIVE_FS_OP => 3,
                        NATIVE_FS_READ | NATIVE_FS_LIST | NATIVE_FS_WRITE | NATIVE_FS_NAMES_GET => {
                            2
                        }
                        NATIVE_HOST_OP => 4,
                        NATIVE_FS_HOST_WINDOWS | NATIVE_FS_STATUS | NATIVE_HOST_TEXT => 0,
                        _ => 1,
                    };
                    if args.len() != arity {
                        return Err(error(at, "invalid private native text operation arity"));
                    }
                    if matches!(
                        name.as_str(),
                        NATIVE_FS_OP | NATIVE_HOST_OP | NATIVE_HOST_TEXT
                    ) {
                        self.output = true;
                    }
                    for arg in args {
                        self.expr(arg)?;
                    }
                    return Ok(Bounds::ANY);
                }
                if let Some(arity) = mikasa_syntax::rust_forms::statics::arity(name) {
                    if arity != args.len() {
                        return Err(error(at, "invalid private static cell arity"));
                    }
                    // A static is state of the whole process: no Pure function touches it.
                    self.output = true;
                    for arg in args {
                        self.expr(arg)?;
                    }
                    return Ok(Bounds::ANY);
                }
                if name == mikasa_syntax::link::STATIC_LINK {
                    // Foreign code can do anything, so no Pure function reaches it.
                    self.output = true;
                } else if is_output(name) {
                    self.output = true;
                    for arg in args {
                        self.expr(arg)?;
                    }
                } else if let Some(op) = owned_heap::Op::named(name).filter(|_| self.heap) {
                    if op.arity() != args.len() {
                        return Err(error(at, "invalid lowered vector operation arity"));
                    }
                    for (i, arg) in args.iter_mut().enumerate() {
                        if i == 0 && op.writes() {
                            self.place(arg, true)?;
                        } else {
                            self.expr(arg)?;
                        }
                    }
                    return Ok(match op {
                        owned_heap::Op::Len | owned_heap::Op::ChildLen => Bounds(0, i64::MAX),
                        _ => Bounds::ANY,
                    });
                } else if crate::native_ir::math_bits::Op::named(name).is_some() {
                    let [arg] = args.as_mut_slice() else {
                        return Err(error(at, "math bit conversion expects one argument"));
                    };
                    self.expr(arg)?;
                    return Ok(Bounds::ANY);
                } else if let Some(op) = crate::native_ir::service::Op::named(name) {
                    if op.arity() != args.len() {
                        return Err(error(
                            at,
                            format!(
                                "`{name}` expects {} arguments, got {}",
                                op.arity(),
                                args.len()
                            ),
                        ));
                    }
                    self.output = true;
                    for arg in args {
                        self.expr(arg)?;
                    }
                    return Ok(match op {
                        crate::native_ir::service::Op::Read => {
                            Bounds(0, i64::from(StreamOp::CAPACITY))
                        }
                        crate::native_ir::service::Op::Get => Bounds(0, 255),
                        _ => Bounds::ANY,
                    });
                } else if let Some(op) = StreamOp::named(name) {
                    if op.arity() != args.len() {
                        return Err(error(
                            at,
                            format!(
                                "`{name}` expects {} arguments, got {}",
                                op.arity(),
                                args.len()
                            ),
                        ));
                    }
                    self.output = true; // Stream operations observe or mutate process IO state.
                    for arg in args {
                        self.expr(arg)?;
                    }
                    return Ok(match op {
                        StreamOp::ByteGet => Bounds(0, 255),
                        StreamOp::Read | StreamOp::ArgLoad => {
                            Bounds(0, i64::from(StreamOp::CAPACITY))
                        }
                        StreamOp::Argc => Bounds(0, i64::MAX),
                        _ => Bounds::ANY,
                    });
                } else {
                    let sig = self
                        .functions
                        .get(name)
                        .ok_or_else(|| error(at, format!("unknown native function `{name}`")))?;
                    if sig.params.len() != args.len() {
                        return Err(error(
                            at,
                            format!(
                                "`{name}` expects {} arguments, got {}",
                                sig.params.len(),
                                args.len()
                            ),
                        ));
                    }
                    self.calls.insert(name.clone());
                    for (arg, &bound) in args.iter_mut().zip(&sig.params) {
                        let actual = self.expr(arg)?;
                        bound.require(actual, arg.span, "argument")?;
                    }
                    return Ok(sig.result);
                }
            }
            ExprKind::Assign { target, op, value } => {
                let required = self.place(target, true)?;
                let rhs = self.expr(value)?;
                let actual = match op {
                    AssignOp::Plain => rhs,
                    AssignOp::Add => required.binary(BinOp::Add, rhs),
                    AssignOp::Sub => required.binary(BinOp::Sub, rhs),
                    AssignOp::Mul => required.binary(BinOp::Mul, rhs),
                    _ => Bounds::ANY,
                };
                required.require(actual, at, "assigned value")?;
            }
            ExprKind::Ternary { cond, then, els } => {
                self.expr(cond)?;
                let yes = self.branch(cond, true, |s| s.expr(then))?;
                let no = self.branch(cond, false, |s| s.expr(els))?;
                return Ok(yes.join(no));
            }
            ExprKind::If { cond, then, els } => {
                self.expr(cond)?;
                let yes = self.branch(cond, true, |s| s.expr(then))?;
                let no = self.branch(cond, false, |s| s.optional(els.as_deref_mut()))?;
                return Ok(yes.join(no));
            }
            ExprKind::Index { base, index } if self.collection_reads => {
                self.expr(base)?;
                self.expr(index)?;
            }
            ExprKind::Block(b) => return Ok(self.block(b)?.0),
            _ => return Err(error(at, "unsupported native expression")),
        }
        Ok(Bounds::ANY)
    }
}
