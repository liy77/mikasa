//! Lowers statements and expressions to machine code.

use super::asm::{Asm, Cond, Label};
use super::*;
use crate::interp::{borrow_place, mut_ref_type, pattern_literal, reads_stdin};
use mikasa_syntax::expr::{Stmt, StrPart};
use mikasa_syntax::program::ClassMember;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy)]
struct Region {
    scope: bool,
    defers: bool,
    unwind: Label,
}

#[derive(Clone, Copy)]
struct Loop {
    again: Label,
    done: Label,
    regions: usize,
}

/// What one function needs to know about the others.
#[derive(Default)]
struct Facts {
    fault: Option<String>,
    reads: Vec<(String, Span)>,
    calls: Vec<String>,
    methods: Vec<String>,
    returns: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Top,
    Function,
    Closure,
    Defer,
}

struct Function {
    kind: Kind,
    owner: usize,
    depth: u32,
    most: u32,
    regions: Vec<Region>,
    stubs: Vec<(Region, Label)>,
    loops: Vec<Loop>,
    exits: [Option<Label>; 3],
    failed: Label,
    result: Option<Type>,
    next: Option<Label>,
}

enum Pending {
    Closure(Expr, usize),
    Defer(Block, usize),
}

struct Compiler {
    asm: Asm,
    meta: Meta,
    known: Interpreter,
    foreign: HashSet<String>,
    debug: crate::debug_location::DebugLocations,
    pending: Vec<(u32, Pending)>,
    facts: Vec<Facts>,
    bound: HashSet<String>,
    enums: HashMap<String, Vec<String>>,
    records: HashMap<String, HashMap<String, Option<Type>>>,
    f: Function,
}

fn describe(message: impl std::fmt::Display, span: Span) -> String {
    format!("{message} @ {}..{}", span.start, span.end)
}

pub(super) fn program(
    program: &Program,
    wasm: Vec<WasmModule>,
    access: Access,
) -> Result<Image, String> {
    let mut expanded;
    let source = &program.source;
    let program = if mikasa_syntax::repr::has_explicit(source) {
        expanded = program.clone();
        mikasa_syntax::repr::expand_astra(&mut expanded).map_err(|e| e.message)?;
        &expanded
    } else {
        program
    };
    let mut known = Interpreter::new();
    known.load_program(program);
    if let Some(e) = known.invariant_error.take() {
        return Err(e.message);
    }
    // The same refusals that the interpreter gives before it starts.
    for item in &program.items {
        match item {
            Item::Function { name, .. }
                if crate::native_ir::service::Op::named(name).is_some()
                    || crate::native_ir::math_bits::Op::named(name).is_some() =>
            {
                return Err(format!("cannot shadow built-in `{name}`"));
            }
            Item::Impl {
                trait_name: Some(name),
                ..
            } if name == "Drop" => {
                return Err("custom Drop requires astra run --owned (or native/JIT)".into());
            }
            _ => {}
        }
    }
    if let Some((module, _)) = crate::rust_only_concurrency::find_import(&program.items) {
        return Err(crate::rust_only_concurrency::diagnostic(module));
    }

    let mut asm = Asm::default();
    let failed = asm.label();
    let mut c = Compiler {
        asm,
        meta: Meta {
            items: Vec::new(),
            wasm: Vec::new(),
            entries: vec![Entry {
                offset: 0,
                slots: 0,
            }],
            functions: Vec::new(),
            sites: Vec::new(),
            access,
        },
        known,
        foreign: wasm.iter().flat_map(|m| m.names.iter().cloned()).collect(),
        debug: crate::debug_location::DebugLocations::from_source(source),
        pending: Vec::new(),
        facts: vec![Facts::default()],
        bound: ["None", "self"].map(String::from).into(),
        enums: program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Enum { name, variants, .. } => Some((name.clone(), variants.clone())),
                _ => None,
            })
            .collect(),
        records: program
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Struct {
                    name,
                    generics: None,
                    fields,
                    ..
                } if !fields.is_empty() => Some((
                    name.clone(),
                    fields
                        .iter()
                        .map(|f| (f.name.clone(), f.ty.clone()))
                        .collect(),
                )),
                _ => None,
            })
            .collect(),
        f: Function::new(Kind::Top, 0, failed),
    };
    c.meta.wasm = wasm;

    c.start(0);
    c.begin(Kind::Top, 0);
    for item in &program.items {
        if let Item::Stmt(stmt) = item {
            let next = c.asm.label();
            c.f.next = Some(next);
            c.stmt(stmt, false);
            c.asm.bind(next);
        }
    }
    c.finish(0);

    // The last declaration of a name is the one that runs.
    let mut owners: BTreeMap<(Option<String>, String), usize> = BTreeMap::new();
    let mut items = Vec::new();
    for item in &program.items {
        let mut item = item.clone();
        match &mut item {
            Item::Stmt(_) | Item::Test { .. } => continue,
            Item::Function {
                name,
                params,
                body,
                return_type,
                is_unsafe,
                span,
                ..
            } => {
                let owner = c.function(None, name, params, body, return_type.as_ref(), *span);
                if *is_unsafe {
                    c.fault("unsafe functions are forbidden in native mode", *span);
                }
                if owners.insert((None, name.clone()), owner).is_some() {
                    c.fault(format!("duplicate function `{name}`"), *span);
                }
            }
            Item::Impl {
                target,
                items: members,
                ..
            } => {
                for member in members.iter_mut() {
                    if let Item::Function {
                        name,
                        params,
                        body,
                        return_type,
                        span,
                        ..
                    } = member
                    {
                        let owner = c.function(
                            Some(target),
                            name,
                            params,
                            body,
                            return_type.as_ref(),
                            *span,
                        );
                        owners.insert((Some(target.clone()), name.clone()), owner);
                    }
                }
            }
            Item::Class { name, members, .. } => {
                for member in members.iter_mut() {
                    let (method, owner) = match member {
                        ClassMember::Method {
                            name: method,
                            params,
                            body,
                            return_type,
                            span,
                        } => (
                            method.clone(),
                            c.function(
                                Some(name),
                                method,
                                params,
                                body,
                                return_type.as_ref(),
                                *span,
                            ),
                        ),
                        ClassMember::Constructor { params, body, span } => (
                            "new".to_owned(),
                            c.function(Some(name), "new", params, body, None, *span),
                        ),
                        ClassMember::Field(_) => continue,
                    };
                    owners.insert((Some(name.clone()), method), owner);
                }
            }
            _ => {}
        }
        items.push(item);
    }
    while let Some((id, pending)) = c.pending.pop() {
        match pending {
            Pending::Closure(body, owner) => {
                c.start(id);
                c.begin(Kind::Closure, owner);
                c.expr(&body);
                c.raw(OP_RESULT, 0, 0);
            }
            Pending::Defer(body, owner) => {
                c.start(id);
                c.begin(Kind::Defer, owner);
                c.open(false, true);
                c.body(&body, false, false);
                c.close();
            }
        }
        c.finish(id);
    }
    c.meta.items = items;
    let faults = c.faults(&owners);
    Ok(Image {
        code: c.asm.finish()?,
        meta: c.meta,
        faults,
    })
}

impl Function {
    fn new(kind: Kind, owner: usize, failed: Label) -> Self {
        Self {
            kind,
            owner,
            depth: 0,
            most: 0,
            regions: Vec::new(),
            stubs: Vec::new(),
            loops: Vec::new(),
            exits: [None; 3],
            failed,
            result: None,
            next: None,
        }
    }
}

/// Whether a `defer` of these statements belongs to the enclosing block.
fn defers(stmts: &[Stmt]) -> bool {
    fn one(stmt: &Stmt) -> bool {
        match stmt {
            Stmt::Defer { .. } => true,
            Stmt::If { els: Some(els), .. } => one(els),
            _ => false,
        }
    }
    stmts.iter().any(one)
}

fn target(expr: &Expr, bound: &mut HashSet<String>) -> Target {
    let mut place = expr;
    while let ExprKind::Unary { expr, .. } = &place.kind {
        place = expr;
    }
    match &place.kind {
        ExprKind::Ident(name) => {
            bound.insert(name.clone());
            Target::Name(name.clone())
        }
        ExprKind::Tuple(items) => Target::Tuple(items.iter().map(|e| target(e, bound)).collect()),
        _ => Target::Other(place.span),
    }
}

fn bindings(pattern: &Pattern, bound: &mut HashSet<String>) {
    match pattern {
        Pattern::Ident(name) => {
            bound.insert(name.clone());
        }
        Pattern::Bind(name, inner) => {
            bound.insert(name.clone());
            bindings(inner, bound);
        }
        Pattern::TupleStruct { elems, .. } | Pattern::Or(elems) | Pattern::Tuple(elems) => {
            elems.iter().for_each(|p| bindings(p, bound));
        }
        Pattern::Fields { fields, .. } => fields.iter().for_each(|(_, p)| bindings(p, bound)),
        _ => {}
    }
}

fn constant(expr: &Expr) -> Option<Value> {
    match &expr.kind {
        ExprKind::Literal(Literal::Str(_)) => Some(Value::Str(String::new())),
        ExprKind::Literal(lit) => pattern_literal(lit),
        _ => None,
    }
}

const BUILTINS: &[&str] = &[
    "vec",
    "println",
    "print",
    "eprintln",
    "eprint",
    "assert",
    "panic",
    "unreachable",
    "Some",
    "Ok",
    "Err",
];

const MODULES: &[&str] = &[
    "fs",
    "kv",
    "time",
    "url",
    "net",
    "ws",
    "reflect",
    "crypto",
    "json",
    "csv_text",
    "http",
    "http_guarded",
    "text_data",
    "zlib_bytes",
];

impl Compiler {
    fn faults(&mut self, owners: &BTreeMap<(Option<String>, String), usize>) -> Vec<String> {
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        let mut work = vec![0];
        for ((owner, name), id) in owners {
            if owner.is_none() && (name == "main" || name == "__mikasa_dispatch") {
                work.push(*id);
            }
        }
        if let Some(main) = self.known.funcs.get("main") {
            if !main.params.is_empty() {
                found.push("`main` takes no arguments".to_owned());
            }
        }
        while let Some(id) = work.pop() {
            if !seen.insert(id) {
                continue;
            }
            let facts = std::mem::take(&mut self.facts[id]);
            found.extend(facts.fault);
            if let Some((name, span)) = facts.reads.iter().find(|(n, _)| !self.bound.contains(n)) {
                found.push(describe(format!("variable `{name}` not defined"), *span));
            }
            for name in facts.calls {
                work.extend(owners.get(&(None, name)));
            }
            if !facts.methods.is_empty() {
                let methods: HashSet<_> = facts.methods.into_iter().collect();
                for ((owner, name), id) in owners {
                    if owner.is_some() && methods.contains(name) {
                        work.push(*id);
                    }
                }
            }
        }
        found
    }

    fn fact(&mut self) -> &mut Facts {
        &mut self.facts[self.f.owner]
    }

    fn fault(&mut self, message: impl std::fmt::Display, span: Span) {
        self.fact()
            .fault
            .get_or_insert_with(|| describe(message, span));
    }

    fn read(&mut self, name: &str, span: Span) {
        self.fact().reads.push((name.to_owned(), span));
    }

    fn begin(&mut self, kind: Kind, owner: usize) {
        let failed = self.asm.label();
        self.f = Function::new(kind, owner, failed);
        self.asm.enter();
    }

    fn finish(&mut self, id: u32) {
        self.asm.status(DONE);
        self.asm.leave();
        for (region, outer) in std::mem::take(&mut self.f.stubs) {
            self.asm.bind(region.unwind);
            self.cleanup(region, outer);
            self.asm.jump(outer);
        }
        for (label, status) in self.f.exits.into_iter().zip([RETURNED, BROKE, CONTINUED]) {
            if let Some(label) = label {
                self.asm.bind(label);
                self.asm.status(status);
                self.asm.leave();
            }
        }
        self.asm.bind(self.f.failed);
        self.asm.status(FAILED);
        self.asm.leave();
        self.meta.entries[id as usize].slots = self.f.most;
    }

    fn reserve(&mut self) -> u32 {
        self.meta.entries.push(Entry {
            offset: 0,
            slots: 0,
        });
        self.meta.entries.len() as u32 - 1
    }

    fn start(&mut self, id: u32) {
        self.meta.entries[id as usize].offset = self.asm.here().next_multiple_of(16);
    }
}

impl Compiler {
    fn function(
        &mut self,
        owner: Option<&str>,
        name: &str,
        params: &[mikasa_syntax::program::Param],
        body: &mut Block,
        result: Option<&Type>,
        span: Span,
    ) -> usize {
        let id = self.reserve();
        let index = self.facts.len();
        self.facts.push(Facts::default());
        self.bound.extend(params.iter().map(|p| p.name.clone()));
        let mut whole = std::mem::replace(body, empty_block(body.span));
        let contracts = matches!(whole.stmts.first(), Some(Stmt::Contracts { .. }));
        if contracts {
            body.stmts.push(whole.stmts.remove(0));
        }
        self.start(id);
        self.begin(Kind::Function, index);
        self.f.result = result.cloned();
        if let Some(tail) = &whole.tail {
            self.check_result(Some(tail), tail.span);
        }
        if matches!(result, Some(Type::Named(n, _)) if n.starts_with("Pure<")) {
            self.fault("only the static checker proves Pure functions", span);
        }
        let framed = defers(&whole.stmts);
        self.open(false, framed);
        self.body(&whole, false, true);
        self.raw(OP_RESULT, 0, 0);
        if framed {
            self.close();
        }
        self.finish(id);
        if whole.tail.is_none() && !self.facts[index].returns {
            self.check_result(None, span);
        }
        self.meta
            .functions
            .push((owner.map(str::to_owned), name.to_owned(), id));
        index
    }

    /// A literal that cannot be a value of a scalar type.
    fn expect(&mut self, ty: &Type, value: &Expr) {
        if !matches!(
            ty,
            Type::Int | Type::Float | Type::Float32 | Type::Bool | Type::Str
        ) {
            return;
        }
        if let Some(v) = constant(value) {
            if !type_matches(ty, &v) {
                self.fault(
                    format!("expected `{}`, got `{}`", type_label(ty), v.type_name()),
                    value.span,
                );
            }
        }
    }

    fn check_result(&mut self, value: Option<&Expr>, span: Span) {
        let Some(ty) = self.f.result.clone() else {
            return;
        };
        let value = match value {
            Some(e) => match constant(e) {
                Some(v) => v,
                None => return,
            },
            None => Value::Unit,
        };
        if !type_matches(&ty, &value) {
            self.fault(
                format!(
                    "declared to return `{}` but returns `{}`",
                    type_label(&ty),
                    value.type_name()
                ),
                span,
            );
        }
    }
}

impl Compiler {
    fn raw(&mut self, op: u32, arg: u32, at: u32) {
        self.asm.call(op, arg, at);
    }

    fn unwind(&self) -> Label {
        self.f.regions.last().map_or(self.f.failed, |r| r.unwind)
    }

    /// Calls the runtime for `op` on the operands from `at`.
    fn op(&mut self, op: Op, span: Span, at: u32) {
        self.meta.sites.push(Site { op, span });
        let site = self.meta.sites.len() as u32 - 1;
        self.raw(OP_SITE, site, at);
        let unwind = self.unwind();
        self.asm.branch(Cond::Sign, unwind);
    }

    fn here(&mut self, op: Op, span: Span) {
        let at = self.f.depth;
        self.op(op, span, at);
    }

    fn grow(&mut self) {
        self.f.depth += 1;
        self.f.most = self.f.most.max(self.f.depth);
    }

    fn push(&mut self, op: Op, span: Span) {
        self.here(op, span);
        self.grow();
    }

    fn scalar(&mut self, tag: u64, bits: i64) {
        let at = self.f.depth;
        self.asm.store_tag(at, tag as u32);
        if tag != UNIT {
            self.asm.store_bits(at, bits);
        }
        self.grow();
    }

    fn unit(&mut self) {
        self.scalar(UNIT, 0);
    }

    fn drop_top(&mut self) {
        self.f.depth -= 1;
        let at = self.f.depth;
        self.raw(OP_DROP, 0, at);
    }

    fn trap(&mut self, message: &str, span: Span) {
        self.fault(message, span);
        self.here(Op::Fail(message.to_owned()), span);
    }

    fn open(&mut self, scope: bool, defers: bool) {
        if !scope && !defers {
            return;
        }
        if defers {
            self.raw(OP_OPEN, 0, 0);
        }
        let outer = self.unwind();
        let region = Region {
            scope,
            defers,
            unwind: self.asm.label(),
        };
        self.f.regions.push(region);
        self.f.stubs.push((region, outer));
    }

    fn cleanup(&mut self, region: Region, outer: Label) {
        if region.defers {
            self.raw(OP_FLUSH, 0, 0);
            if region.scope {
                let ok = self.asm.label();
                self.asm.branch(Cond::GreaterEqual, ok);
                self.raw(OP_LEAVE, 0, 0);
                self.asm.jump(outer);
                self.asm.bind(ok);
            } else {
                self.asm.branch(Cond::Sign, outer);
            }
        }
        if region.scope {
            self.raw(OP_LEAVE, 0, 0);
        }
    }

    fn close(&mut self) {
        let region = self.f.regions.pop().expect("an open region");
        let outer = self.unwind();
        self.cleanup(region, outer);
    }

    fn leave_to(&mut self, depth: usize) {
        for i in (depth..self.f.regions.len()).rev() {
            let outer = if i == 0 {
                self.f.failed
            } else {
                self.f.regions[i - 1].unwind
            };
            self.cleanup(self.f.regions[i], outer);
        }
    }

    /// Leaves the function with `status`; the result is already stored.
    fn exit(&mut self, status: i32) {
        self.leave_to(0);
        let i = status as usize - 1;
        let label = match self.f.exits[i] {
            Some(label) => label,
            None => {
                let label = self.asm.label();
                self.f.exits[i] = Some(label);
                label
            }
        };
        self.asm.jump(label);
    }
}

impl Compiler {
    fn jump_loop(&mut self, status: i32, span: Span) {
        if let Some(l) = self.f.loops.last().copied() {
            self.leave_to(l.regions);
            self.asm
                .jump(if status == BROKE { l.done } else { l.again });
        } else if let (Kind::Top, Some(next)) = (self.f.kind, self.f.next) {
            // The interpreter ignores both at the top level and goes on.
            self.fault("break/continue outside of loop", span);
            self.leave_to(0);
            self.asm.jump(next);
        } else {
            if self.f.kind != Kind::Defer {
                self.fault("break/continue outside of loop", span);
            }
            self.exit(status);
        }
    }

    /// The statements of a block. With `keep`, its value stays on the stack.
    fn body(&mut self, block: &Block, valued: bool, keep: bool) {
        let count = block.stmts.len();
        for (i, stmt) in block.stmts.iter().enumerate() {
            let closing = valued
                && block.tail.is_none()
                && i + 1 == count
                && matches!(stmt, Stmt::If { els: Some(_), .. } | Stmt::BlockStmt(_));
            self.stmt(stmt, closing && keep);
            if closing && keep {
                return;
            }
        }
        match &block.tail {
            Some(e) => {
                self.expr(e);
                if !keep {
                    self.drop_top();
                }
            }
            None if keep => self.unit(),
            None => {}
        }
    }

    /// A block in the scope that was just opened.
    fn scoped(&mut self, block: &Block, valued: bool, keep: bool) {
        self.open(true, defers(&block.stmts));
        self.body(block, valued, keep);
        self.close();
    }

    fn block(&mut self, block: &Block, valued: bool, keep: bool) {
        self.raw(OP_ENTER, 0, 0);
        self.scoped(block, valued, keep);
    }

    fn test(&mut self, kind: Test, span: Span, when: bool, to: Label) {
        self.f.depth -= 1;
        let at = self.f.depth;
        let (slow, next) = (self.asm.label(), self.asm.label());
        let cond = if when { Cond::NotEqual } else { Cond::Equal };
        self.asm.expect_tag(at, BOOL as u8, slow);
        self.asm.load_rax(at);
        self.asm.test();
        self.asm.branch(cond, to);
        self.asm.jump(next);
        self.asm.bind(slow);
        self.op(Op::Test(kind), span, at);
        self.asm.branch(cond, to);
        self.asm.bind(next);
    }

    fn cond(&mut self, e: &Expr, kind: Test, when: bool, to: Label) {
        if let Some(Value::Int(_) | Value::Float(_) | Value::Str(_)) = constant(e) {
            self.fault("condition is not bool", e.span);
        }
        self.expr(e);
        self.test(kind, e.span, when, to);
    }

    /// Opens a scope when the value matches, else jumps to `otherwise`.
    fn arm(&mut self, pattern: &Pattern, span: Span, otherwise: Label) {
        bindings(pattern, &mut self.bound);
        let at = self.f.depth - 1;
        self.op(Op::Arm(pattern.clone()), span, at);
        self.asm.branch(Cond::Equal, otherwise);
    }

    fn enter_loop(&mut self, again: Label, done: Label) {
        self.f.loops.push(Loop {
            again,
            done,
            regions: self.f.regions.len(),
        });
    }

    fn stmt(&mut self, stmt: &Stmt, keep: bool) {
        let span = stmt.span();
        match stmt {
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                let (other, end) = (self.asm.label(), self.asm.label());
                let depth = self.f.depth;
                if let Some(pattern) = let_pattern {
                    self.expr(cond);
                    self.arm(pattern, span, other);
                    self.drop_top();
                    self.scoped(then, keep, keep);
                } else {
                    self.cond(cond, Test::If, false, other);
                    self.block(then, keep, keep);
                }
                self.asm.jump(end);
                self.asm.bind(other);
                self.f.depth = depth;
                match els {
                    Some(els) => self.stmt(els, keep),
                    None if keep => self.unit(),
                    None => {}
                }
                self.asm.bind(end);
                return;
            }
            Stmt::BlockStmt(block) => return self.block(block, keep, keep),
            _ => self.plain(stmt, span),
        }
        if keep {
            self.unit();
        }
    }

    fn plain(&mut self, stmt: &Stmt, span: Span) {
        match stmt {
            Stmt::Contracts { .. } => self.trap(
                "contract metadata must be attached to a function declaration",
                span,
            ),
            Stmt::Let {
                name,
                value,
                mutable,
                ty,
                ..
            } => {
                match value {
                    Some(Expr {
                        kind: ExprKind::Try { expr },
                        span,
                        ..
                    }) => {
                        self.expr(expr);
                        let next = self.asm.label();
                        self.op(Op::LetTry(expr.span), *span, self.f.depth - 1);
                        self.asm.branch(Cond::Equal, next);
                        self.exit(RETURNED);
                        self.asm.bind(next);
                    }
                    Some(e) => self.expr(e),
                    None => self.unit(),
                }
                self.bound.insert(name.clone());
                self.f.depth -= 1;
                if let (Some(ty), Some(value)) = (ty, value) {
                    self.expect(ty, value);
                }
                let ty = ty.clone().filter(|t| phantom_type(t).is_some());
                self.here(Op::Let(name.clone(), *mutable, ty), span);
            }
            Stmt::Expr(e) => {
                self.expr(e);
                self.drop_top();
            }
            Stmt::IncDec { target, inc, .. } => match &target.kind {
                ExprKind::Ident(name) => {
                    self.read(name, span);
                    self.here(Op::Step(name.clone(), *inc), span);
                }
                _ => self.trap("invalid ++/-- target", span),
            },
            Stmt::Return { value, .. } => {
                if self.f.kind == Kind::Function {
                    self.fact().returns = true;
                    self.check_result(value.as_ref(), span);
                }
                match value {
                    Some(e) => self.expr(e),
                    None => self.unit(),
                }
                self.f.depth -= 1;
                let at = self.f.depth;
                self.raw(OP_RESULT, 0, at);
                self.exit(RETURNED);
            }
            Stmt::Break { .. } => self.jump_loop(BROKE, span),
            Stmt::Continue { .. } => self.jump_loop(CONTINUED, span),
            Stmt::While {
                cond,
                let_pattern,
                body,
                ..
            } => {
                let (again, done) = (self.asm.label(), self.asm.label());
                self.asm.bind(again);
                if let Some(pattern) = let_pattern {
                    self.expr(cond);
                    self.arm(pattern, span, done);
                    self.drop_top();
                    self.enter_loop(again, done);
                    self.scoped(body, false, false);
                } else {
                    self.cond(cond, Test::While, false, done);
                    self.enter_loop(again, done);
                    self.block(body, false, false);
                }
                self.f.loops.pop();
                self.asm.jump(again);
                self.asm.bind(done);
            }
            Stmt::Loop { body, .. } => {
                self.fact().returns = true;
                let (again, done) = (self.asm.label(), self.asm.label());
                self.asm.bind(again);
                self.enter_loop(again, done);
                self.block(body, false, false);
                self.f.loops.pop();
                self.asm.jump(again);
                self.asm.bind(done);
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                let name = match pattern {
                    Pattern::Ident(n) => {
                        self.bound.insert(n.clone());
                        Some(n.clone())
                    }
                    Pattern::Wildcard => None,
                    _ => return self.trap("`for` pattern not supported (simple name only)", span),
                };
                let at = self.f.depth;
                if let ExprKind::Range {
                    start,
                    end,
                    inclusive,
                } = &iter.kind
                {
                    self.expr(start);
                    self.expr(end);
                    self.op(Op::Range(*inclusive), span, at);
                } else {
                    self.expr(iter);
                    self.op(Op::Items, iter.span, at);
                }
                self.f.depth = at + 1;
                let (again, done) = (self.asm.label(), self.asm.label());
                self.asm.bind(again);
                self.op(Op::Next(name), span, at);
                self.asm.branch(Cond::Equal, done);
                self.enter_loop(again, done);
                self.scoped(body, false, false);
                self.f.loops.pop();
                self.asm.jump(again);
                self.asm.bind(done);
                self.f.depth = at;
            }
            Stmt::Unsafe { body, .. } => {
                self.fault("unsafe blocks are forbidden in native mode", body.span);
                self.block(body, false, false)
            }
            Stmt::Defer { body, .. } => {
                if self.f.regions.iter().any(|r| r.defers) {
                    let id = self.reserve();
                    self.pending
                        .push((id, Pending::Defer(body.clone(), self.f.owner)));
                    self.raw(OP_DEFER, id, 0);
                }
            }
            Stmt::Guard {
                cond,
                let_pattern,
                els,
                ..
            } => {
                let pass = self.asm.label();
                if let Some(pattern) = let_pattern {
                    bindings(pattern, &mut self.bound);
                    self.expr(cond);
                    self.f.depth -= 1;
                    self.here(Op::Matches(pattern.clone()), span);
                    self.asm.branch(Cond::NotEqual, pass);
                } else {
                    self.cond(cond, Test::Guard, true, pass);
                }
                self.block(els, false, false);
                self.here(
                    Op::Fail(
                        "`guard` `else` must exit the scope (`return`, `break`, or `continue`)"
                            .into(),
                    ),
                    span,
                );
                self.asm.bind(pass);
            }
            _ => self.trap("statement not yet supported by the VM", span),
        }
    }

    fn all(&mut self, items: &[Expr]) -> u32 {
        for e in items {
            self.expr(e);
        }
        items.len() as u32
    }

    /// Replaces the operands from `at` with one result.
    fn fold(&mut self, op: Op, span: Span, at: u32) {
        self.op(op, span, at);
        self.f.depth = at;
        self.grow();
    }

    fn expr(&mut self, e: &Expr) {
        let span = e.span;
        let at = self.f.depth;
        match &e.kind {
            ExprKind::Literal(Literal::Int(n)) => self.scalar(INT, *n),
            ExprKind::Literal(Literal::Bool(b)) => self.scalar(BOOL, i64::from(*b)),
            ExprKind::Literal(Literal::Float(x)) => self.push(Op::Float(*x), span),
            ExprKind::Literal(Literal::Str(t)) => {
                let mut parts = Vec::new();
                let mut text = String::new();
                for part in &t.parts {
                    match part {
                        StrPart::Lit(s) => text.push_str(s),
                        StrPart::Expr(inner) => {
                            if !text.is_empty() {
                                parts.push(Part::Text(std::mem::take(&mut text)));
                            }
                            self.expr(inner);
                            parts.push(Part::Value);
                        }
                    }
                }
                if parts.is_empty() {
                    self.push(Op::Text(text), span);
                } else {
                    if !text.is_empty() {
                        parts.push(Part::Text(text));
                    }
                    self.fold(Op::Template(parts), span, at);
                }
            }
            ExprKind::Ident(name) => {
                self.read(name, span);
                self.push(Op::Load(name.clone()), span);
            }
            ExprKind::Path { segments } => {
                let known = matches!(segments.as_slice(), [t, v]
                    if self.known.nullary_variants.contains(&(t.clone(), v.clone())))
                    || crate::intrinsics::path_value(segments).is_some();
                if !known {
                    self.fault(
                        format!("path `{}` not supported as a value", segments.join("::")),
                        span,
                    );
                }
                self.push(Op::Path(segments.clone()), span);
            }
            ExprKind::Unary { op, expr } => match (op, &expr.kind) {
                (
                    UnOp::RefMut,
                    ExprKind::Member {
                        base,
                        field,
                        optional,
                    },
                ) => {
                    self.expr(base);
                    self.fold(
                        Op::MutableField(field.clone(), *optional, expr.span),
                        span,
                        at,
                    );
                }
                (UnOp::Ref | UnOp::RefMut | UnOp::Deref, _) => self.expr(expr),
                _ => {
                    if let Some(v) = constant(expr) {
                        if let Err(error) = self.known.eval_unary(*op, v, span) {
                            self.fault(error.message, span);
                        }
                    }
                    self.expr(expr);
                    if matches!(op, UnOp::Not) {
                        let (slow, end) = (self.asm.label(), self.asm.label());
                        self.asm.expect_tag(at, BOOL as u8, slow);
                        self.asm.load_rax(at);
                        self.asm.flip();
                        self.asm.store_rax(at);
                        self.asm.jump(end);
                        self.asm.bind(slow);
                        self.fold(Op::Unary(*op), span, at);
                        self.asm.bind(end);
                    } else {
                        self.fold(Op::Unary(*op), span, at);
                    }
                }
            },
            ExprKind::Binary { op, lhs, rhs } => self.binary(*op, lhs, rhs, span),
            ExprKind::Ternary { cond, then, els } => {
                self.branch(cond, Test::Ternary, then, Some(els));
            }
            ExprKind::If { cond, then, els } => {
                self.branch(cond, Test::If, then, els.as_deref());
            }
            ExprKind::NullCoalesce { lhs, rhs } => {
                let end = self.asm.label();
                self.expr(lhs);
                self.op(Op::Coalesce, span, at);
                self.asm.branch(Cond::NotEqual, end);
                self.f.depth = at;
                self.expr(rhs);
                self.asm.bind(end);
            }
            ExprKind::Assign {
                target: place,
                op,
                value,
            } => {
                self.expr(value);
                let mut inner: &Expr = place;
                while let ExprKind::Unary {
                    op: UnOp::Deref | UnOp::Ref | UnOp::RefMut,
                    expr,
                } = &inner.kind
                {
                    inner = expr;
                }
                match &inner.kind {
                    ExprKind::Ident(name) => {
                        if matches!(op, AssignOp::Plain) {
                            self.bound.insert(name.clone());
                        } else {
                            self.read(name, span);
                        }
                        self.fold(Op::Assign(name.clone(), *op), span, at);
                    }
                    ExprKind::Member { base, field, .. } => {
                        self.expr(base);
                        self.fold(Op::AssignField(field.clone(), *op, place.span), span, at);
                    }
                    ExprKind::Index { base, index } => {
                        self.expr(base);
                        self.expr(index);
                        self.fold(Op::AssignIndex(*op, place.span), span, at);
                    }
                    ExprKind::Tuple(items) => {
                        let targets = items.iter().map(|t| target(t, &mut self.bound)).collect();
                        self.fold(Op::Destructure(targets), place.span, at);
                    }
                    _ => {
                        self.trap("unsupported assignment target", place.span);
                        self.f.depth = at + 1;
                    }
                }
            }
            ExprKind::Array(items) => {
                let n = self.all(items);
                self.fold(Op::Array(n), span, at);
            }
            ExprKind::Tuple(items) => {
                let n = self.all(items);
                self.fold(Op::Tuple(n), span, at);
            }
            ExprKind::Index { base, index } => {
                self.expr(base);
                if let ExprKind::Range {
                    start,
                    end,
                    inclusive,
                } = &index.kind
                {
                    self.op(Op::SliceCheck, span, at);
                    self.expr(start);
                    self.op(Op::SliceBound(true), span, at + 1);
                    self.expr(end);
                    self.op(Op::SliceBound(false), span, at + 2);
                    self.fold(Op::Slice(*inclusive), span, at);
                } else {
                    self.expr(index);
                    self.fold(Op::Index, span, at);
                }
            }
            ExprKind::Member {
                base,
                field,
                optional,
            } => {
                self.expr(base);
                self.fold(Op::Member(field.clone(), *optional), span, at);
            }
            ExprKind::StructLit {
                name,
                fields,
                spread,
            } => {
                let names: Vec<String> = fields.iter().map(|(n, _)| n.clone()).collect();
                let spread = spread.is_some();
                if let Err(error) = self.known.check_record(name, fields, spread, span) {
                    self.fault(error.message, span);
                    self.here(Op::CheckRecord(name.clone(), names.clone(), spread), span);
                }
                if let Some(declared) = self.records.get(name).cloned() {
                    for (field, value) in fields {
                        match declared.get(field) {
                            Some(Some(ty)) => self.expect(ty, value),
                            Some(None) => {}
                            None => self.fault(format!("`{name}` has no field `{field}`"), span),
                        }
                    }
                    let missing = declared.keys().find(|f| !names.contains(f));
                    if let (false, Some(field)) = (spread, missing) {
                        self.fault(format!("missing field `{field}` of `{name}`"), span);
                    }
                }
                for (_, value) in fields {
                    self.expr(value);
                }
                self.fold(Op::Record(name.clone(), names, spread), span, at);
            }
            ExprKind::Cast { expr, ty } => {
                self.expr(expr);
                self.fold(Op::Cast(ty.clone()), span, at);
            }
            ExprKind::Match { scrutinee, arms } => {
                let end = self.asm.label();
                self.expr(scrutinee);
                for arm in arms {
                    let next = self.asm.label();
                    self.f.depth = at + 1;
                    self.arm(&arm.pattern, span, next);
                    self.open(true, false);
                    if let Some(guard) = &arm.guard {
                        let pass = self.asm.label();
                        self.expr(guard);
                        self.test(Test::Arm, guard.span, true, pass);
                        self.raw(OP_LEAVE, 0, 0);
                        self.asm.jump(next);
                        self.asm.bind(pass);
                    }
                    self.expr(&arm.body);
                    self.close();
                    self.raw(OP_MOVE, 1, at + 1);
                    self.asm.jump(end);
                    self.asm.bind(next);
                }
                self.op(Op::Fail("no match arm matched".into()), span, at);
                self.asm.bind(end);
                self.f.depth = at + 1;
            }
            ExprKind::Closure { params, body } => {
                self.bound.extend(params.iter().cloned());
                let id = self.reserve();
                self.pending
                    .push((id, Pending::Closure((**body).clone(), self.f.owner)));
                self.push(Op::Closure(params.clone(), id), span);
            }
            ExprKind::Block(block) => self.block(block, true, true),
            ExprKind::Try { expr } => {
                self.expr(expr);
                self.fold(Op::Try, span, at);
            }
            ExprKind::Call { callee, args, .. } => self.call(callee, args, span),
            ExprKind::Range { .. } | ExprKind::Raw(_) => {
                self.trap("construct not yet supported by the VM", span);
                self.grow();
            }
        }
        debug_assert_eq!(self.f.depth, at + 1);
    }

    fn branch(&mut self, cond: &Expr, kind: Test, then: &Expr, els: Option<&Expr>) {
        let (other, end) = (self.asm.label(), self.asm.label());
        let at = self.f.depth;
        self.cond(cond, kind, false, other);
        self.expr(then);
        self.asm.jump(end);
        self.asm.bind(other);
        self.f.depth = at;
        match els {
            Some(els) => self.expr(els),
            None => self.unit(),
        }
        self.asm.bind(end);
    }

    fn binary(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr, span: Span) {
        let at = self.f.depth;
        if matches!(op, BinOp::And | BinOp::Or) {
            let and = matches!(op, BinOp::And);
            let (left, right) = if and {
                (Test::AndLeft, Test::AndRight)
            } else {
                (Test::OrLeft, Test::OrRight)
            };
            let (yes, end) = (self.asm.label(), self.asm.label());
            self.cond(lhs, left, and, yes);
            self.scalar(BOOL, i64::from(!and));
            self.asm.jump(end);
            self.asm.bind(yes);
            self.f.depth = at;
            if let Some(Value::Int(_) | Value::Float(_) | Value::Str(_)) = constant(rhs) {
                self.fault("logical operand is not bool", span);
            }
            self.expr(rhs);
            let truth = self.asm.label();
            self.test(right, span, true, truth);
            self.scalar(BOOL, 0);
            self.asm.jump(end);
            self.asm.bind(truth);
            self.f.depth = at;
            self.scalar(BOOL, 1);
            self.asm.bind(end);
            return;
        }
        if let (Some(l), Some(r)) = (constant(lhs), constant(rhs)) {
            if !matches!(op, BinOp::Div | BinOp::Rem | BinOp::Shl | BinOp::Shr) {
                if let Err(error) = self.known.eval_binary(op, l, r, span) {
                    if error.message.contains("invalid for") {
                        self.fault(error.message, span);
                    }
                }
            }
        }
        self.expr(lhs);
        self.expr(rhs);
        enum Fast {
            Checked(&'static [u8]),
            Bits(&'static [u8]),
            Compare(Cond),
        }
        let fast = match op {
            BinOp::Add => Some(Fast::Checked(&[0x03])),
            BinOp::Sub => Some(Fast::Checked(&[0x2b])),
            BinOp::Mul => Some(Fast::Checked(&[0x0f, 0xaf])),
            BinOp::BitAnd => Some(Fast::Bits(&[0x23])),
            BinOp::BitOr => Some(Fast::Bits(&[0x0b])),
            BinOp::BitXor => Some(Fast::Bits(&[0x33])),
            BinOp::Eq => Some(Fast::Compare(Cond::Equal)),
            BinOp::Ne => Some(Fast::Compare(Cond::NotEqual)),
            BinOp::Lt => Some(Fast::Compare(Cond::Less)),
            BinOp::Le => Some(Fast::Compare(Cond::LessEqual)),
            BinOp::Gt => Some(Fast::Compare(Cond::Greater)),
            BinOp::Ge => Some(Fast::Compare(Cond::GreaterEqual)),
            _ => None,
        };
        let Some(fast) = fast else {
            return self.fold(Op::Binary(op), span, at);
        };
        let (slow, end) = (self.asm.label(), self.asm.label());
        self.asm.expect_tag(at, INT as u8, slow);
        self.asm.expect_tag(at + 1, INT as u8, slow);
        self.asm.load_rax(at);
        match fast {
            Fast::Checked(code) => {
                self.asm.with(code, at + 1);
                self.asm.branch(Cond::Overflow, slow);
            }
            Fast::Bits(code) => self.asm.with(code, at + 1),
            Fast::Compare(cond) => {
                self.asm.with(&[0x3b], at + 1);
                self.asm.boolean(cond);
                self.asm.store_tag(at, BOOL as u32);
            }
        }
        self.asm.store_rax(at);
        self.asm.jump(end);
        self.asm.bind(slow);
        self.fold(Op::Binary(op), span, at);
        self.asm.bind(end);
    }

    fn call(&mut self, callee: &Expr, args: &[Expr], span: Span) {
        let at = self.f.depth;
        match &callee.kind {
            ExprKind::Ident(name) if name == "dbg" => {
                let site = self.debug.site(callee.span);
                if args.is_empty() {
                    self.here(Op::Debug(site, false), span);
                    return self.unit();
                }
                for arg in args {
                    self.expr(arg);
                    self.op(Op::Debug(site.clone(), true), span, self.f.depth - 1);
                }
                if args.len() > 1 {
                    self.fold(Op::Tuple(args.len() as u32), span, at);
                }
            }
            ExprKind::Ident(name) => {
                let n = self.all(args);
                if let Some(op) = crate::native_ir::service::Op::named(name) {
                    if op.arity() != args.len() {
                        self.fault(format!("`{name}` expects {} args", op.arity()), span);
                    }
                    return self.fold(Op::Gateway(name.clone(), n), span, at);
                }
                let places = self.named(name, args, span);
                self.fold(Op::Call(name.clone(), n, places), span, at);
            }
            ExprKind::Member {
                base,
                field,
                optional,
            } => {
                self.fact().methods.push(field.clone());
                let first = !*optional
                    && matches!(
                        field.as_str(),
                        "byte_len" | "byte_at" | "map_put" | "map_has" | "map_get_or"
                    );
                if first {
                    self.expr(base);
                    let n = self.all(args);
                    return self.fold(Op::Method(field.clone(), n, false), span, at);
                }
                self.grow();
                let n = self.all(args);
                let line = field == "read_line";
                let stdin = line && reads_stdin(base);
                if !stdin {
                    self.expr(base);
                    self.raw(OP_MOVE, n + 1, at + n + 1);
                }
                if line {
                    let target = args.first().and_then(|a| {
                        let mut k = &a.kind;
                        while let ExprKind::Unary { expr, .. } = k {
                            k = &expr.kind;
                        }
                        match k {
                            ExprKind::Ident(name) => Some(name.clone()),
                            _ => None,
                        }
                    });
                    self.fold(Op::ReadLine(n, target, stdin), span, at);
                } else {
                    self.fold(Op::Method(field.clone(), n, *optional), span, at);
                }
            }
            ExprKind::Path { segments } => {
                if let Some(last) = segments.last() {
                    self.fact().methods.push(last.clone());
                    if last == "exit" {
                        self.fact().returns = true;
                    }
                }
                if let [ty, variant] = segments.as_slice() {
                    let declared = self
                        .known
                        .methods
                        .get(ty)
                        .is_some_and(|m| m.contains_key(variant));
                    let known = |v: &String| {
                        v.trim()
                            .split(|c: char| !c.is_alphanumeric() && c != '_')
                            .next()
                            == Some(variant)
                    };
                    // Variants start with a capital; lowercase names may be derived methods.
                    if !declared
                        && variant.starts_with(char::is_uppercase)
                        && self.enums.get(ty).is_some_and(|all| !all.iter().any(known))
                    {
                        self.fault(format!("`{ty}` has no variant `{variant}`"), span);
                    }
                }
                let n = self.all(args);
                self.fold(Op::CallPath(segments.clone(), n), span, at);
            }
            _ => {
                self.all(args);
                self.trap("unsupported call target", callee.span);
                self.f.depth = at + 1;
            }
        }
    }

    /// Records what a call of a bare name reaches and returns the places
    /// that `&mut` parameters write back to.
    fn named(&mut self, name: &str, args: &[Expr], span: Span) -> Vec<Option<String>> {
        if matches!(name, "panic" | "unreachable" | "exit") {
            self.fact().returns = true;
        }
        if BUILTINS.contains(&name)
            || matches!(name, "mika_to_json" | "mika_from_json")
            || mikasa_syntax::rust_forms::statics::arity(name).is_some()
            || crate::native_ir::math_bits::Op::named(name).is_some()
        {
            return Vec::new();
        }
        if crate::native_ir::vector::VecOp::named(name).is_some() {
            self.fault("reserved compiler vector operation", span);
            return Vec::new();
        }
        if let Some(module) = self.known.imports.get(name) {
            let module = module.trim_matches(['\'', '"']);
            if MODULES.contains(&module)
                || crate::stdlib_pqc::is_module(module)
                || (mikasa_syntax::ext::is_stdlib(module)
                    && crate::loader::CSTD_NATIVE.contains(&name))
            {
                return Vec::new();
            }
        }
        self.fact().calls.push(name.to_owned());
        match self.known.funcs.get(name).cloned() {
            Some(def) => {
                for (ty, arg) in def.param_types.iter().zip(args) {
                    if let Some(ty) = ty {
                        self.expect(ty, arg);
                    }
                }
                if def.params.len() != args.len() {
                    self.fault(
                        format!(
                            "`{name}` expects {} args, got {}",
                            def.params.len(),
                            args.len()
                        ),
                        span,
                    );
                }
                if def.param_types.iter().any(mut_ref_type) {
                    return args.iter().map(borrow_place).collect();
                }
            }
            None if self.foreign.contains(name) => {}
            None => self.fault(format!("function `{name}` not defined"), span),
        }
        Vec::new()
    }
}
