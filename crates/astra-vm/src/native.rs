//! Direct native code generation from Astra's existing, resolved Mikasa AST.
//!
//! No temporary Rust or C, compiler subprocess, assembler, linker, embedded
//! interpreter, or runtime dependency on the host toolchain. The implementation
//! of Astra itself is still built as part of the Rust workspace.
//!
//! The scalar backend is deliberately closed: unsupported AST nodes are errors,
//! not delegation to cforge. It uses i64 checked arithmetic, canonical booleans
//! and interned UTF-8 literals. The runtime also supports bounded UTF-8 concatenation. Linux supports
//! bounded byte-stream I/O.
#![forbid(unsafe_code)]

mod atomic;
mod float;
mod image;
mod object;
mod output;
pub(crate) mod pe;
mod raw_memory;
mod runtime;
mod scopes;
mod statics;
mod threads;
mod x64;

#[cfg(all(test, windows, target_arch = "x86_64"))]
mod win_stdio_tests;

use crate::native_contract::{
    BROKEN_CONTRACT, NATIVE_CSV_FROM_BYTES, NATIVE_FS_HOST_WINDOWS, NATIVE_FS_LIST,
    NATIVE_FS_NAMES_GET, NATIVE_FS_NAMES_LEN, NATIVE_FS_READ, NATIVE_FS_STATUS, NATIVE_FS_WRITE,
    NATIVE_TEXT_FROM_BYTES, NATIVE_TEXT_PACK, NATIVE_TEXT_SLICE, NATIVE_TEXT_UNPACK,
};
use crate::native_ir::{
    compound, fold_integers, takes_booleans, vector::VecOp, Layout, Output, Scalar as Ty,
};
use mikasa_syntax::expr::{BinOp, Block, Expr, ExprKind, Literal, Pattern, Stmt, StrPart, UnOp};
use mikasa_syntax::program::{Param, Program};
use runtime::Runtime;
pub(crate) use runtime::StreamOp;
pub(crate) use runtime::SERVICE_BANK;
use x64::{Accumulate, Code, Cond, Label, Slot};

/// Both targets are available on any host; OS selection is explicit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    LinuxX64,
    WindowsX64,
}

type NativeResult<T> = Result<T, String>;

pub(crate) struct NativeArtifact {
    pub bytes: Vec<u8>,
    /// Set by emitted instructions, never by searching untrusted source/image bytes.
    pub has_service: bool,
}

/// Perform native checking and produce a complete executable in memory.
/// Callers must resolve local imports and reject foreign modules before this.
pub use object::compile_object;
pub(crate) use raw_memory::arity as raw_memory_arity;

pub fn compile(program: &Program, target: Target) -> Result<Vec<u8>, String> {
    compile_owned(program.clone(), target)
}

/// Like [`compile`], but reuses the AST when the caller owns it.
pub fn compile_owned(program: Program, target: Target) -> Result<Vec<u8>, String> {
    compile_source(program, target, false, false).map(|artifact| artifact.bytes)
}

/// Only closed hosted frontends can enable inherited stdin/stdout on PE.
/// The caller must have preflighted user AST before injecting its adapter.
pub(crate) fn compile_hosted_stream(program: Program, target: Target) -> Result<Vec<u8>, String> {
    compile_source(program, target, true, false).map(|artifact| artifact.bytes)
}

fn compile_source(
    program: Program,
    target: Target,
    hosted_stream: bool,
    require_service: bool,
) -> Result<NativeArtifact, String> {
    if let Some(error) = program.errors.first() {
        return Err(format!(
            "syntax error at {}: {}",
            error.span.start, error.message
        ));
    }
    let checked = crate::native_contract::prepare_owned(program)?;
    if hosted_stream {
        Compiler::new(Layout::new(&checked)?, target, true).build(target, require_service)
    } else {
        compile_checked_requiring_service(&checked, target, require_service)
    }
}

pub(crate) fn compile_checked(program: &Program, target: Target) -> Result<Vec<u8>, String> {
    compile_checked_requiring_service(program, target, false).map(|artifact| artifact.bytes)
}

/// Companion launchers can require actual generated service instructions,
/// rather than searching for magic bytes which source literals could forge.
pub(crate) fn compile_owned_requiring_service(
    program: Program,
    target: Target,
    require_service: bool,
) -> Result<NativeArtifact, String> {
    compile_source(program, target, false, require_service)
}

pub(crate) fn compile_checked_requiring_service(
    program: &Program,
    target: Target,
    require_service: bool,
) -> Result<NativeArtifact, String> {
    Compiler::new(Layout::new(program)?, target, false).build(target, require_service)
}

#[derive(Clone, Copy)]
struct Local {
    slot: Slot,
    ty: Ty,
    mutable: bool,
}

#[derive(Clone, Copy)]
struct Loop {
    next: Label,
    done: Label,
    /// Locals that existed before the loop; storing text in one of them keeps
    /// this loop's text alive across iterations.
    outer: usize,
    keeps_text: bool,
}

#[derive(Default)]
struct Frame<'ast> {
    locals: Vec<(&'ast str, Local)>,
    slots: u32,
    peak: u32,
    value_depth: usize,
    loops: Vec<Loop>,
    result: Option<Ty>,
    /// Text arena mark at entry, restored on return.
    text_mark: Option<Slot>,
    /// The function hands text back: only what it packed is forgotten on return.
    text_result: bool,
    /// The function hands vectors back, so packed text may outlive it.
    text_kept: bool,
}

impl<'ast> Frame<'ast> {
    fn reset(&mut self, result: Ty) {
        // Keep the backing buffers for the next function. No local binding
        // or branch target can cross a function boundary.
        self.locals.clear();
        self.loops.clear();
        self.slots = 0;
        self.peak = 0;
        self.value_depth = 0;
        self.result = Some(result);
        self.text_mark = None;
        self.text_result = false;
        self.text_kept = false;
    }

    /// Records a store into a visible local, for text reclamation.
    fn note_store(&mut self, name: &str, ty: Ty) {
        if ty != Ty::Str {
            return;
        }
        if let Some(index) = self.locals.iter().rposition(|(n, _)| *n == name) {
            for l in &mut self.loops {
                l.keeps_text |= index < l.outer;
            }
        }
    }

    fn slot(&mut self) -> NativeResult<Slot> {
        // Keep a frame below one Windows guard page, even after accounting
        // for return address, saved RBP and the private runtime's scratch.
        // The private text checkpoint is not a user-visible live local.
        if self.slots >= 384 + u32::from(self.text_mark.is_some()) {
            return Err("native function exceeds 384 live stack slots".into());
        }
        self.slots += 1;
        self.peak = self.peak.max(self.slots);
        Ok(Slot(self.slots))
    }

    fn lookup(&self, name: &str) -> Option<Local> {
        self.locals
            .iter()
            .rev()
            .find(|(n, _)| *n == name)
            .map(|(_, l)| *l)
    }

    fn local(&self, name: &str) -> NativeResult<Local> {
        self.lookup(name)
            .ok_or_else(|| format!("undefined local `{name}`"))
    }

    fn define(&mut self, name: &'ast str, ty: Ty, mutable: bool, slot: Slot) {
        self.locals.push((name, Local { slot, ty, mutable }));
    }

    fn mark(&self) -> (usize, u32) {
        (self.locals.len(), self.slots)
    }

    fn restore(&mut self, (count, slots): (usize, u32)) {
        self.locals.truncate(count);
        self.slots = slots;
    }
}

struct Compiler<'ast> {
    layout: Layout<'ast>,
    entries: Vec<Label>,
    code: Code,
    rt: Runtime,
    atomic_bank: Option<Label>,
    /// The cells of the program's static items, and how many there are.
    statics: Option<(Label, u32)>,
    threads: Option<threads::Threads>,
    frame: Frame<'ast>,
    /// The function being compiled, for its messages.
    function: &'ast str,
    scopes: scopes::Scopes,
    /// The scope of the function being compiled.
    scope: usize,
    /// Whether the program allocates or releases raw memory.
    raw_memory: bool,
}

impl<'ast> Compiler<'ast> {
    fn new(layout: Layout<'ast>, target: Target, hosted_stream: bool) -> Self {
        let mut code = Code::default();
        let rt = Runtime::new(&mut code, target, hosted_stream);
        let entries = layout.functions.iter().map(|_| code.label()).collect();
        Self {
            layout,
            entries,
            code,
            rt,
            atomic_bank: None,
            statics: None,
            threads: None,
            frame: Frame::default(),
            function: "main",
            scopes: scopes::Scopes::default(),
            scope: 0,
            raw_memory: false,
        }
    }

    fn build(mut self, target: Target, require_service: bool) -> NativeResult<NativeArtifact> {
        let start = self.code.label();
        let entry = self.code.label();
        self.rt.entry(&mut self.code, entry);
        let start_pos = self.code.len();
        self.code.bind(start);
        let patch = self.code.prologue(
            self.rt.stack_error,
            scopes::has_loop(self.layout.top.iter().copied()),
        );
        for i in 0..self.layout.top.len() {
            self.statement(self.layout.top[i])?;
        }
        if let Some(main) = self.layout.main {
            self.code.call(self.entries[main.0]);
        }
        self.code.ret();
        self.code.end_frame();
        self.code.frame_size(patch, self.frame.peak);
        for i in 0..self.layout.functions.len() {
            let def = &self.layout.functions[i];
            let (name, params, body, arg_start, result) =
                (def.name, def.params, def.body, def.arg_start, def.result);
            self.function = name;
            self.scope = self.scopes.open(self.code.len(), Some(i));
            self.function(self.entries[i], params, body, arg_start, result)
                .map_err(|e| format!("in `{name}`: {e}"))?;
            self.code.end_frame();
            self.scopes.close(self.scope, self.code.len());
        }
        let writers =
            (self.threads.is_none() && self.rt.has_text_arena()).then(|| self.rt.text_writers());
        std::mem::take(&mut self.scopes).prune(&mut self.code, &self.entries, writers);
        if require_service && !self.rt.has_service() {
            return Err(
                "source does not use the native service gateway; use astra native instead".into(),
            );
        }
        if self.rt.has_host() && self.rt.has_service() {
            return Err(
                "`@std` host operations cannot coexist with the native service gateway".into(),
            );
        }
        if let Some(threads) = &self.threads {
            if threads.uses_spawn && (self.rt.fs_data().is_some() || self.rt.has_stream()) {
                return Err("native thread programs cannot use shared filesystem or byte-stream runtime state yet".into());
            }
            threads.emit(&mut self.code, &self.rt, target);
        }
        // Threads share the text arena, so nothing is reclaimed when a program has them.
        self.rt.size_service_text();
        self.rt.emit(&mut self.code, self.threads.is_none());
        let (start, start_pos) = match &self.threads {
            Some(threads) => threads.enter(&mut self.code, start),
            None => (start, start_pos),
        };
        let thread_imports = self
            .threads
            .as_ref()
            .map_or(0, threads::Threads::windows_imports);
        let stream = self
            .rt
            .stream_entry(&mut self.code, entry, start, start_pos);
        self.code.finish_pool()?;
        self.code.compact_branches()?;
        let threads = self.threads.as_ref().map(threads::Threads::data);
        let atomic = self.atomic_bank.map(|label| {
            (
                label,
                crate::rust_only_concurrency::NativeAtomicOp::BANK_SIZE,
            )
        });
        let state = image::ImageState {
            stream,
            vector_budget: self.rt.vector_data(),
            strings: self.rt.string_data(),
            files: self.rt.fs_data(),
            atomic,
            statics: self.statics.map(|(label, cells)| (label, cells * 8)),
            threads,
            time: self.rt.time_imports(),
        };
        let has_service = self.rt.has_service();
        let bytes = match target {
            Target::LinuxX64 => image::elf(self.code, state),
            Target::WindowsX64 => image::pe(
                self.code,
                self.rt.imports,
                self.rt.stream_imports()
                    | thread_imports
                    // VirtualAlloc and VirtualFree.
                    | if self.raw_memory { 0b11000 } else { 0 },
                state,
            ),
        }?;
        Ok(NativeArtifact { bytes, has_service })
    }

    fn function(
        &mut self,
        entry: Label,
        params: &'ast [Param],
        body: &'ast Block,
        arg_start: usize,
        result: Ty,
    ) -> NativeResult<()> {
        self.frame.reset(result);
        self.code.bind(entry);
        let patch = self
            .code
            .prologue(self.rt.stack_error, scopes::block_loops(body));
        // Up to two arguments come in RAX/RCX. Larger calls use contiguous
        // caller-owned slots, copied before user code runs.
        for (i, p) in params.iter().enumerate() {
            let ty = self.layout.arg_types[arg_start + i];
            if self.frame.lookup(&p.name).is_some() {
                return Err(format!("duplicate parameter `{}`", p.name));
            }
            let slot = self.frame.slot()?;
            if params.len() > 2 {
                self.code.parameter(i as u32);
            }
            if params.len() == 2 && i == 1 {
                self.code.rhs_store(slot);
            } else {
                self.code.store(slot);
            }
            self.frame.define(&p.name, ty, false, slot);
        }
        // Text made during a call that cannot return it is unreachable afterwards,
        // unless it was packed into a vector the caller can still see. Only a function that
        // returns nothing may change a vector it was lent.
        self.frame.text_kept = result.is_vec()
            || result == Ty::Unit
                && (0..params.len()).any(|i| self.layout.arg_types[arg_start + i].is_vec());
        // Text it returns stays, but a Result it opened on the way must not hold back every
        // later release of its caller.
        self.frame.text_result = result == Ty::Str;
        let slot = self.frame.slot()?;
        self.text_mark(slot, self.scope);
        self.frame.text_mark = Some(slot);
        let (tail, exits) = self.block_as(body, Some(result))?;
        if !exits {
            tail.expect(result, "function tail")?;
            self.return_releasing_text();
        }
        self.code.frame_size(patch, self.frame.peak);
        Ok(())
    }

    /// Returns the trailing value type and whether all paths transfer control.
    /// Every statement is still checked, including unreachable code.
    fn block(&mut self, block: &'ast Block) -> NativeResult<(Ty, bool)> {
        self.block_as(block, None)
    }

    fn block_as(&mut self, block: &'ast Block, target: Option<Ty>) -> NativeResult<(Ty, bool)> {
        let scope = self.frame.mark();
        let mut exits = false;
        for statement in &block.stmts {
            exits |= self.statement(statement)?;
        }
        let ty = match &block.tail {
            Some(tail) => {
                if target == Some(Ty::Float32) {
                    self.expr_expected(tail, Ty::Float32, "function tail")?;
                    Ty::Float32
                } else {
                    self.expr(tail)?
                }
            }
            None => Ty::Unit,
        };
        self.frame.restore(scope);
        Ok((ty, exits))
    }

    fn statement(&mut self, stmt: &'ast Stmt) -> NativeResult<bool> {
        match stmt {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                ..
            } => {
                let initial = value
                    .as_ref()
                    .ok_or_else(|| format!("`{name}` needs an initializer"))?;
                let expected = ty
                    .as_ref()
                    .map(Ty::from_ast)
                    .transpose()?
                    .or_else(|| self.frame.lookup(name).map(|local| local.ty));
                if expected == Some(Ty::Int) && self.update_in_place(name, initial)? {
                    return Ok(false);
                }
                let got = if let Some(target) = expected {
                    self.expr_expected(initial, target, "binding annotation")?;
                    target
                } else {
                    self.expr(initial)?
                };
                let slot = if let Some(local) = self.frame.lookup(name) {
                    if !local.mutable {
                        return Err(format!("assignment to immutable `{name}`"));
                    }
                    got.expect(local.ty, "reassignment")?;
                    self.frame.note_store(name, local.ty);
                    local.slot
                } else {
                    let slot = self.frame.slot()?;
                    self.frame.define(name, got, *mutable, slot);
                    slot
                };
                self.code.store(slot);
            }
            Stmt::Return { value, .. } => {
                if self.frame.value_depth > 0 {
                    return Err("return inside a native value block".into());
                }
                let got = match value {
                    Some(expr) => {
                        if let Some(target) = self.frame.result {
                            self.expr_expected(expr, target, "return value")?;
                            target
                        } else {
                            self.expr(expr)?
                        }
                    }
                    None => Ty::Unit,
                };
                if let Some(ty) = self.frame.result {
                    got.expect(ty, "return value")?;
                }
                self.return_releasing_text();
                return Ok(true);
            }
            Stmt::Expr(e) => {
                self.expr(e)?;
            }
            Stmt::IncDec { target, inc, .. } => {
                let local = self.place(target)?;
                local.ty.expect(Ty::Int, "increment")?;
                self.code.load(local.slot);
                self.code
                    .emit(&[0x48, 0xff, if *inc { 0xc0 } else { 0xc8 }]);
                self.overflow();
                self.code.store(local.slot);
            }
            Stmt::BlockStmt(block) => return Ok(self.block(block)?.1),
            Stmt::If {
                cond,
                let_pattern: None,
                then,
                els,
                ..
            } => {
                let otherwise = self.code.label();
                self.if_false(cond, otherwise)?;
                let then_exits = self.block(then)?.1;
                let skip_else = (!then_exits && els.is_some()).then(|| self.code.label());
                if let Some(done) = skip_else {
                    self.code.jump(done);
                }
                self.code.bind(otherwise);
                let else_exits = match els {
                    Some(other) => self.statement(other)?,
                    None => false,
                };
                if let Some(done) = skip_else {
                    self.code.bind(done);
                }
                return Ok(then_exits && else_exits);
            }
            Stmt::While {
                cond,
                let_pattern: None,
                body,
                ..
            } => {
                self.while_loop(Some(cond), body)?;
            }
            Stmt::Loop { body, .. } => self.while_loop(None, body)?,
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => self.for_loop(pattern, iter, body)?,
            Stmt::Break { .. } | Stmt::Continue { .. } => {
                if self.frame.value_depth > 0 {
                    return Err("loop exit inside a native value block".into());
                }
                let labels = self
                    .frame
                    .loops
                    .last()
                    .ok_or("break/continue outside a loop")?;
                self.code.jump(if matches!(stmt, Stmt::Break { .. }) {
                    labels.done
                } else {
                    labels.next
                });
                return Ok(true);
            }
            // The checker allowed it: an `unsafe` block is a block like any other.
            Stmt::Unsafe { body, .. } => return Ok(self.block(body)?.1),
            _ => {
                return Err(format!(
                    "unsupported native statement at {}",
                    stmt.span().start
                ))
            }
        }
        Ok(false)
    }

    fn if_false(&mut self, cond: &'ast Expr, target: Label) -> NativeResult<()> {
        self.branch_on(cond, false, target)
    }

    /// Lower control-only booleans straight to flags and jumps. In particular,
    /// do not materialize and retest a bool after a comparison in a hot loop.
    fn branch_on(&mut self, expr: &'ast Expr, when: bool, target: Label) -> NativeResult<()> {
        match &expr.kind {
            ExprKind::Literal(Literal::Bool(value)) => {
                if *value == when {
                    self.code.jump(target);
                }
            }
            ExprKind::Unary {
                op: UnOp::Not,
                expr,
            } => self.branch_on(expr, !when, target)?,
            ExprKind::Binary { op, lhs, rhs } if matches!(op, BinOp::And | BinOp::Or) => {
                let decisive = *op == BinOp::Or;
                if decisive == when {
                    self.branch_on(lhs, when, target)?;
                    self.branch_on(rhs, when, target)?;
                } else {
                    let skip = self.code.label();
                    self.branch_on(lhs, decisive, skip)?;
                    self.branch_on(rhs, when, target)?;
                    self.code.bind(skip);
                }
            }
            ExprKind::Binary { op, lhs, rhs } if comparison(*op).is_some() => {
                let cond = comparison(*op).ok_or("internal: missing comparison")?;
                if let (Some(a), Some(b)) = (int_literal(lhs), int_literal(rhs)) {
                    if let Some((_, Some(value))) = fold_integers(*op, a, b) {
                        if (value != 0) == when {
                            self.code.jump(target);
                        }
                        return Ok(());
                    }
                }
                if self.compare_values(*op, lhs, rhs)? {
                    self.code.emit(&[0x85, 0xc0]); // canonical bool
                    self.code
                        .branch(if when { Cond::NotEqual } else { Cond::Equal }, target);
                } else {
                    self.code
                        .branch(if when { cond } else { cond.inverse() }, target);
                }
            }
            _ => {
                self.expr(expr)?.expect(Ty::Bool, "condition")?;
                self.code.emit(&[0x85, 0xc0]); // test eax,eax
                self.code
                    .branch(if when { Cond::NotEqual } else { Cond::Equal }, target);
            }
        }
        Ok(())
    }

    fn while_loop(&mut self, cond: Option<&'ast Expr>, body: &'ast Block) -> NativeResult<()> {
        let head = self.code.label();
        let next = self.code.label();
        let done = self.code.label();
        let check = self.code.label();
        let scope = self.frame.mark();
        let text = self.frame.slot()?;
        let guarded = self.scopes.open(self.code.len(), None);
        self.text_mark(text, guarded);
        if cond.is_some() {
            self.code.jump(check); // First iteration still checks the condition.
        }
        self.code.bind(head);
        let outer = self.frame.locals.len();
        self.frame.loops.push(Loop {
            next,
            done,
            outer,
            keeps_text: false,
        });
        self.block(body)?;
        let keeps = self.frame.loops.last().is_some_and(|l| l.keeps_text);
        self.code.bind(next);
        if !keeps {
            self.text_release(text, true, guarded);
        }
        if let Some(test) = cond {
            self.code.bind(check);
            self.branch_on(test, true, head)?;
        } else {
            self.code.jump(head);
        }
        self.scopes.close(guarded, self.code.len());
        self.frame.loops.pop();
        self.code.bind(done);
        self.frame.restore(scope);
        Ok(())
    }

    fn for_loop(
        &mut self,
        pattern: &'ast Pattern,
        iter: &'ast Expr,
        body: &'ast Block,
    ) -> NativeResult<()> {
        let ExprKind::Range {
            start,
            end,
            inclusive,
        } = &iter.kind
        else {
            return Err("native for requires a range".into());
        };
        let scope = self.frame.mark();
        let counter = self.frame.slot()?;
        let limit = self.frame.slot()?;
        self.expr(start)?.expect(Ty::Int, "range start")?;
        self.code.store(counter);
        self.expr(end)?.expect(Ty::Int, "range end")?;
        self.code.store(limit);
        match pattern {
            Pattern::Ident(name) => self.frame.define(name, Ty::Int, false, counter),
            Pattern::Wildcard => {}
            _ => return Err("native for requires a simple binding".into()),
        }
        let head = self.code.label();
        let next = self.code.label();
        let done = self.code.label();
        self.code.load(counter);
        self.code.compare(limit);
        self.code.branch(
            if *inclusive {
                Cond::Greater
            } else {
                Cond::GreaterEqual
            },
            done,
        );
        let text = self.frame.slot()?;
        let guarded = self.scopes.open(self.code.len(), None);
        self.text_mark(text, guarded);
        self.code.bind(head);
        let outer = self.frame.locals.len();
        self.frame.loops.push(Loop {
            next,
            done,
            outer,
            keeps_text: false,
        });
        self.block(body)?;
        let keeps = self.frame.loops.pop().is_some_and(|l| l.keeps_text);
        self.code.bind(next);
        if !keeps {
            self.text_release(text, true, guarded);
        }
        self.scopes.close(guarded, self.code.len());
        // Inclusive MAX is always the last value. Stop on overflow before
        // comparing the incremented counter or exposing it to the body.
        self.code
            .step_counter(counter, limit, inclusive.then_some(done));
        self.code.branch(
            if *inclusive {
                Cond::LessEqual
            } else {
                Cond::Less
            },
            head,
        );
        self.code.bind(done);
        self.frame.restore(scope);
        Ok(())
    }

    fn text_mark(&mut self, slot: Slot, scope: usize) {
        let start = self.code.len();
        self.code.call(self.rt.text_mark);
        self.code.store(slot);
        self.scopes.guard(scope, start, self.code.len());
    }

    fn release_call(&mut self, slot: Slot, kept: bool) {
        self.code.load(slot);
        self.code.call(if kept {
            self.rt.text_release_kept
        } else {
            self.rt.text_release
        });
    }

    fn text_release(&mut self, slot: Slot, kept: bool, scope: usize) {
        let start = self.code.len();
        self.release_call(slot, kept);
        self.scopes.guard(scope, start, self.code.len());
    }

    fn return_releasing_text(&mut self) {
        if let Some(slot) = self.frame.text_mark {
            let start = self.code.len();
            self.code.emit(&[0x50]); // push rax (the result)
            if self.frame.text_result {
                self.code.load(slot);
                self.code.call(self.rt.text_unpin);
            } else {
                self.release_call(slot, self.frame.text_kept);
            }
            self.code.emit(&[0x58]); // pop rax
            self.scopes.guard(self.scope, start, self.code.len());
        }
        self.code.ret();
    }

    /// `x = x op e` changes `x` where it lives. Nothing in `e` can alter `x`,
    /// so reading it afterwards gives the same value and the same trap.
    fn update_in_place(&mut self, name: &str, value: &'ast Expr) -> NativeResult<bool> {
        let Some(local) = self.frame.lookup(name) else {
            return Ok(false);
        };
        let ExprKind::Binary { op, lhs, rhs } = &value.kind else {
            return Ok(false);
        };
        let Some(operation) = accumulator(*op) else {
            return Ok(false);
        };
        if !local.mutable
            || local.ty != Ty::Int
            || !self.code.promoted(local.slot)
            || !matches!(&lhs.kind, ExprKind::Ident(n) if n == name)
            || !scopes::keeps_locals(rhs)
        {
            return Ok(false);
        }
        if let Some(n) = int_literal(rhs) {
            let Ok(immediate) = i32::try_from(n) else {
                return Ok(false);
            };
            if immediate == 0 {
                return Ok(false);
            }
            self.code.slot_immediate(local.slot, operation, immediate);
        } else {
            self.expr(rhs)?.expect(Ty::Int, "binary operands")?;
            self.code.update_slot(operation, local.slot);
        }
        if matches!(op, BinOp::Add | BinOp::Sub) {
            self.overflow();
        }
        Ok(true)
    }

    fn place(&self, target: &Expr) -> NativeResult<Local> {
        let ExprKind::Ident(name) = &target.kind else {
            return Err("native assignment requires a local".into());
        };
        let local = self.frame.local(name)?;
        if !local.mutable {
            return Err(format!("assignment to immutable `{name}`"));
        }
        Ok(local)
    }

    fn expr(&mut self, expr: &'ast Expr) -> NativeResult<Ty> {
        match &expr.kind {
            ExprKind::Literal(Literal::Int(n)) => {
                self.code.constant(*n);
                Ok(Ty::Int)
            }
            ExprKind::Literal(Literal::Float(n)) => {
                self.code.constant(n.to_bits() as i64);
                Ok(Ty::JitFloat)
            }
            ExprKind::Literal(Literal::Bool(b)) => {
                self.code.constant(i64::from(*b));
                Ok(Ty::Bool)
            }
            ExprKind::Literal(Literal::Str(s)) => {
                let mut text = String::new();
                for part in &s.parts {
                    let StrPart::Lit(chunk) = part else {
                        return Err("dynamic strings are supported only in print calls".into());
                    };
                    text.push_str(chunk);
                }
                self.code.string(&text);
                Ok(Ty::Str)
            }
            ExprKind::Ident(name) => {
                let local = self.frame.local(name)?;
                self.code.load(local.slot);
                Ok(local.ty)
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                expr,
            } => {
                let ty = self.expr(expr)?;
                if ty.is_float() {
                    self.float_negate(ty);
                    return Ok(ty);
                }
                ty.expect(Ty::Int, "unary minus")?;
                self.code.emit(&[0x48, 0xf7, 0xd8]); // neg rax
                self.overflow();
                Ok(Ty::Int)
            }
            ExprKind::Unary {
                op: UnOp::Not,
                expr,
            } => {
                self.expr(expr)?.expect(Ty::Bool, "logical negation")?;
                self.code.emit(&[0x83, 0xf0, 0x01]); // xor eax,1
                Ok(Ty::Bool)
            }
            ExprKind::Binary { op, lhs, rhs } => self.binary(*op, lhs, rhs),
            ExprKind::Cast { expr, ty } => {
                let source = self.expr(expr)?;
                let target = Ty::from_ast(ty)?;
                self.float_cast(source, target)?;
                Ok(target)
            }
            ExprKind::Assign { target, op, value } => {
                let local = self.place(target)?;
                let bin = compound(*op);
                if local.ty.is_float() {
                    self.expr_expected(value, local.ty, "assignment")?;
                    if let Some(op) = bin {
                        self.code.emit(&[0x48, 0x89, 0xc1]);
                        self.code.load(local.slot);
                        self.float_binary(local.ty, op)?;
                    }
                    self.code.store(local.slot);
                    self.code.constant(0);
                    return Ok(Ty::Unit);
                }
                if let (Some(op), Some(rhs)) = (bin, int_literal(value)) {
                    Ty::Int.expect(local.ty, "assignment")?;
                    if let (Some(operation), Ok(immediate)) = (accumulator(op), i32::try_from(rhs))
                    {
                        if self.code.slot_immediate(local.slot, operation, immediate) {
                            if matches!(op, BinOp::Add | BinOp::Sub) {
                                self.overflow();
                            }
                            return Ok(Ty::Unit);
                        }
                    }
                    self.code.load(local.slot);
                    self.integer_literal(op, rhs)?;
                } else {
                    self.expr(value)?.expect(local.ty, "assignment")?;
                    if let Some(op) = bin {
                        if local.ty != Ty::Bool || !takes_booleans(op) {
                            local.ty.expect(Ty::Int, "compound assignment")?;
                        }
                        if let Some(operation) = accumulator(op) {
                            // Fetch the place only after rhs has run, as in
                            // ordinary compound assignment. An overflow exits
                            // before the updated slot can be observed.
                            self.code.update_slot(operation, local.slot);
                            if matches!(op, BinOp::Add | BinOp::Sub) {
                                self.overflow();
                            }
                            return Ok(Ty::Unit);
                        }
                        self.code.emit(&[0x48, 0x89, 0xc1]); // mov rcx,rax
                        self.code.load(local.slot);
                        self.integer(op)?;
                    }
                }
                if let ExprKind::Ident(name) = &target.kind {
                    self.frame.note_store(name, local.ty);
                }
                self.code.store(local.slot);
                Ok(Ty::Unit)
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
                } = &callee.kind
                {
                    if field == "abs" && args.is_empty() {
                        let ty = self.expr(base)?;
                        if ty == Ty::Int {
                            return self.float_method(ty, "int_abs");
                        }
                        return self.float_method(ty, field);
                    }
                    if field == "to_float" && args.is_empty() {
                        let ty = self.expr(base)?;
                        if ty != Ty::Int {
                            return Err("to_float requires an int receiver".into());
                        }
                        self.float_cast(Ty::Int, Ty::JitFloat)?;
                        return Ok(Ty::JitFloat);
                    }
                    if crate::native_ir::is_float_method(field) && args.is_empty() {
                        let ty = self.expr(base)?;
                        return self.float_method(ty, field);
                    }
                    if field == "to_string" && args.is_empty() {
                        let ty = self.expr(base)?;
                        let helper = match ty {
                            Ty::Int => Some(crate::native_contract::NATIVE_INT_TEXT),
                            Ty::Bool => Some(crate::native_contract::NATIVE_BOOL_TEXT),
                            _ => None,
                        };
                        if let Some(id) = helper.and_then(|name| self.layout.get(name)) {
                            // RAX already holds the only argument.
                            self.code.call(self.entries[id.0]);
                            return Ok(Ty::Str);
                        }
                        ty.expect(Ty::Str, "to_string receiver")?;
                        return Ok(Ty::Str);
                    }
                    if matches!(field.as_str(), "byte_len" | "byte_at") {
                        self.expr(base)?.expect(Ty::Str, "UTF-8 receiver")?;
                        match (field.as_str(), args.as_slice()) {
                            ("byte_len", []) => self.code.emit(&[0x8b, 0x00]), // mov eax,[rax]
                            ("byte_at", [index]) => {
                                self.load_rhs(Ty::Int, index, "UTF-8 byte index")?;
                                self.code.emit(&[0x8b, 0x10, 0x48, 0x39, 0xd1]); // mov edx,[rax]; cmp rcx,rdx
                                let missing = self.code.label();
                                let done = self.code.label();
                                self.code.branch(Cond::AboveEqual, missing); // unsigned also rejects negatives
                                self.code.emit(&[0x0f, 0xb6, 0x44, 0x08, 0x04]); // movzx eax,byte [rax+rcx+4]
                                self.code.jump(done);
                                self.code.bind(missing);
                                self.code.constant(-1);
                                self.code.bind(done);
                            }
                            _ => return Err(format!("invalid {field} arity")),
                        }
                        return Ok(Ty::Int);
                    }
                }
                let ExprKind::Ident(name) = &callee.kind else {
                    return Err("only static function calls are supported".into());
                };
                // Private names contain spaces and angle brackets. User source
                // cannot construct the identifiers, including through imports.
                if let Some(op) = crate::native_time::TimeOp::from_private(name) {
                    let entry = self.rt.time_entry(&mut self.code, op);
                    let (params, result) = op.signature();
                    return self.call_fn(name, entry, params.len(), result, args, |_, _| Ty::Int);
                }
                if mikasa_syntax::rust_forms::statics::arity(name).is_some() {
                    return self.static_cell(name, args);
                }
                if crate::native_sync::arity(name).is_some() {
                    return self.thread_intrinsic(name, args);
                }
                if let Some(op) = crate::rust_only_concurrency::NativeAtomicOp::from_private(name) {
                    return self.atomic_intrinsic(op, args);
                }
                match name.as_str() {
                    NATIVE_TEXT_PACK | NATIVE_TEXT_UNPACK => {
                        let [arg] = args.as_slice() else {
                            return Err("invalid internal text conversion arity".into());
                        };
                        let pack = name == NATIVE_TEXT_PACK;
                        self.expr(arg)?.expect(
                            if pack { Ty::Str } else { Ty::Int },
                            "internal text conversion",
                        )?;
                        if pack {
                            self.code.call(self.rt.text_pin);
                        }
                        return Ok(if pack { Ty::Int } else { Ty::Str });
                    }
                    NATIVE_TEXT_FROM_BYTES | NATIVE_CSV_FROM_BYTES => {
                        let entry = self
                            .rt
                            .string_from_bytes(&mut self.code, name == NATIVE_CSV_FROM_BYTES);
                        return self.call_fn(name, entry, 1, Ty::Str, args, |_, _| Ty::VecInt);
                    }
                    crate::native_contract::NATIVE_TEXT_JOIN_BYTES => {
                        let entry = self.rt.string_wide(&mut self.code, true);
                        return self.call_fn(name, entry, 1, Ty::Str, args, |_, _| Ty::VecInt);
                    }
                    NATIVE_TEXT_SLICE | crate::native_contract::NATIVE_TEXT_CUT => {
                        let entry = if name == NATIVE_TEXT_SLICE {
                            self.rt.string_slice(&mut self.code)
                        } else {
                            self.rt.string_wide(&mut self.code, false)
                        };
                        return self.call_fn(name, entry, 3, Ty::Str, args, |_, index| {
                            if index == 0 {
                                Ty::Str
                            } else {
                                Ty::Int
                            }
                        });
                    }
                    NATIVE_FS_HOST_WINDOWS | NATIVE_FS_STATUS => {
                        let entry = self.rt.fs_entry(
                            &mut self.code,
                            if name == NATIVE_FS_HOST_WINDOWS {
                                runtime::FsOp::HostWindows
                            } else {
                                runtime::FsOp::Status
                            },
                        );
                        return self.call_fn(name, entry, 0, Ty::Int, args, |_, _| Ty::Int);
                    }
                    NATIVE_FS_READ => {
                        let entry = self.rt.fs_entry(&mut self.code, runtime::FsOp::Read);
                        return self.call_fn(name, entry, 2, Ty::Str, args, |_, index| {
                            if index == 0 {
                                Ty::Str
                            } else {
                                Ty::Int
                            }
                        });
                    }
                    NATIVE_FS_LIST => {
                        let entry = self.rt.fs_entry(&mut self.code, runtime::FsOp::List);
                        return self.call_fn(name, entry, 2, Ty::Int, args, |_, index| {
                            if index == 0 {
                                Ty::Str
                            } else {
                                Ty::Int
                            }
                        });
                    }
                    NATIVE_FS_WRITE => {
                        let entry = self.rt.fs_entry(&mut self.code, runtime::FsOp::Write);
                        return self.call_fn(name, entry, 2, Ty::Int, args, |_, _| Ty::Str);
                    }
                    NATIVE_FS_NAMES_LEN => {
                        let entry = self.rt.fs_entry(&mut self.code, runtime::FsOp::NamesLen);
                        return self.call_fn(name, entry, 1, Ty::Int, args, |_, _| Ty::Int);
                    }
                    crate::native_contract::NATIVE_FS_OP => {
                        let entry = self.rt.fs_entry(&mut self.code, runtime::FsOp::Classic);
                        return self.call_fn(name, entry, 3, Ty::Int, args, |_, index| {
                            if index == 0 {
                                Ty::Int
                            } else {
                                Ty::Str
                            }
                        });
                    }
                    crate::native_contract::NATIVE_HOST_OP => {
                        let entry = self.rt.host_entry(&mut self.code, false)?;
                        return self.call_fn(name, entry, 4, Ty::Int, args, |_, index| {
                            if index == 3 {
                                Ty::Str
                            } else {
                                Ty::Int
                            }
                        });
                    }
                    crate::native_contract::NATIVE_HOST_TEXT => {
                        let entry = self.rt.host_entry(&mut self.code, true)?;
                        return self.call_fn(name, entry, 0, Ty::Str, args, |_, _| Ty::Int);
                    }
                    NATIVE_FS_NAMES_GET => {
                        let entry = self.rt.fs_entry(&mut self.code, runtime::FsOp::NamesGet);
                        return self.call_fn(name, entry, 2, Ty::Str, args, |_, _| Ty::Int);
                    }
                    _ => {}
                }
                if name == mikasa_syntax::link::STATIC_LINK {
                    return Err(
                        "#[link(kind=\"static\")] needs an object target such as ios-arm64".into(),
                    );
                }
                if name == "dbg" {
                    return self.debug_output(callee.span, args);
                }
                if let Some(output) = Output::named(name) {
                    self.output(output, args)?;
                    return Ok(Ty::Unit);
                }
                if let Some(op) = crate::native_ir::math_bits::Op::named(name) {
                    let [arg] = args.as_slice() else {
                        return Err("math bit conversion expects one argument".into());
                    };
                    let (input, result) = op.signature(false);
                    self.expr(arg)?.expect(input, "math bit conversion")?;
                    if matches!(
                        op,
                        crate::native_ir::math_bits::Op::From32
                            | crate::native_ir::math_bits::Op::To32
                    ) {
                        self.code.emit(&[0x89, 0xc0]); // mov eax,eax: zero extend the binary32 word
                    }
                    return Ok(result);
                }
                if let Some(op) = StreamOp::named(name) {
                    if let (StreamOp::ByteGet, [offset]) = (op, args.as_slice()) {
                        self.expr(offset)?.expect(Ty::Int, "function argument")?;
                        self.rt.stream_byte_get(&mut self.code)?;
                        return Ok(Ty::Int);
                    }
                    if !self.frame.loops.is_empty() {
                        if let (StreamOp::ByteSet, [offset, value]) = (op, args.as_slice()) {
                            self.expr_expected(offset, Ty::Int, "function argument")?;
                            if let ExprKind::Ident(name) = &value.kind {
                                let local = self.frame.local(name)?;
                                local.ty.expect(Ty::Int, "function argument")?;
                                self.code.rhs_load(local.slot);
                            } else if let Some(value) = int_literal(value) {
                                self.code.rhs_constant(value);
                            } else {
                                self.load_rhs(Ty::Int, value, "function argument")?;
                            }
                            self.rt.stream_byte_set(&mut self.code)?;
                            return Ok(Ty::Unit);
                        }
                    }
                    let entry = self.rt.stream_op(&mut self.code, op)?;
                    return self
                        .call_fn(name, entry, op.arity(), op.result(), args, |_, _| Ty::Int);
                }
                if let Some(op) = VecOp::named(name) {
                    return self.call_vector(op, args);
                }
                self.call(name, args)
            }
            ExprKind::Ternary { cond, then, els } => self.choice(cond, then, Some(els)),
            ExprKind::If { cond, then, els } => self.choice(cond, then, els.as_deref()),
            ExprKind::Block(block) => {
                // The interpreter doesn't propagate return/break out of a
                // value block. Don't silently give it a different meaning.
                self.frame.value_depth += 1;
                let (ty, _) = self.block(block)?;
                self.frame.value_depth -= 1;
                Ok(ty)
            }
            _ => Err(format!(
                "unsupported native expression at {}",
                expr.span.start
            )),
        }
    }

    fn choice(
        &mut self,
        cond: &'ast Expr,
        then: &'ast Expr,
        els: Option<&'ast Expr>,
    ) -> NativeResult<Ty> {
        let otherwise = self.code.label();
        let done = self.code.label();
        self.if_false(cond, otherwise)?;
        let ty = self.expr(then)?;
        self.code.jump(done);
        self.code.bind(otherwise);
        let other = match els {
            Some(e) => self.expr(e)?,
            None => Ty::Unit,
        };
        other.expect(ty, "conditional branches")?;
        self.code.bind(done);
        Ok(ty)
    }

    fn raw_memory_call(&mut self, name: &str, args: &'ast [Expr]) -> NativeResult<Ty> {
        let scope = self.frame.mark();
        if let [first, second] = args {
            let slot = self.frame.slot()?;
            self.expr(first)?.expect(Ty::Int, "an address")?;
            self.code.store(slot);
            self.expr(second)?.expect(Ty::Int, "a value")?;
            self.code.emit(&[0x48, 0x89, 0xc1]); // mov rcx,rax
            self.code.load(slot);
        } else if let [only] = args {
            self.expr(only)?.expect(Ty::Int, "an address or size")?;
        }
        self.frame.restore(scope);
        self.raw_memory = true;
        raw_memory::emit(
            &mut self.code,
            self.rt.target(),
            name,
            self.rt.imports[3],
            self.rt.imports[4],
        );
        let unit = matches!(name, "mem_free" | "mem_write" | "mem_write_byte");
        Ok(if unit { Ty::Unit } else { Ty::Int })
    }

    fn call(&mut self, name: &str, args: &'ast [Expr]) -> NativeResult<Ty> {
        if self.layout.get(name).is_none() && raw_memory::arity(name) == Some(args.len()) {
            return self.raw_memory_call(name, args);
        }
        let id = self
            .layout
            .get(name)
            .ok_or_else(|| format!("unknown function `{name}`"))?;
        let def = &self.layout.functions[id.0];
        let (count, result, arg_start) = (def.params.len(), def.result, def.arg_start);
        self.call_fn(
            name,
            self.entries[id.0],
            count,
            result,
            args,
            |compiler, i| compiler.layout.arg_types[arg_start + i],
        )
    }

    fn call_vector(&mut self, op: VecOp, args: &'ast [Expr]) -> NativeResult<Ty> {
        if args.len() != op.arity() {
            return Err("invalid internal vector call arity".into());
        }
        let Some(receiver) = args.first() else {
            self.code.constant(0); // Empty vectors have no allocated header.
            return Ok(op.signature(None)?.0);
        };
        let ExprKind::Ident(receiver) = &receiver.kind else {
            return Err("vector receiver must have a local owner".into());
        };
        let owner = self.frame.local(receiver)?;
        let (result, second, third) = op.signature(Some(owner.ty))?;
        // Do not retain a raw address across evaluation of arbitrary source
        // expressions. The owner is a plain lexical place; only read its
        // current address once all explicit arguments have been evaluated.
        let hot = !self.frame.loops.is_empty();
        if let ([_, a, b], true, VecOp::Set) = (args, hot, op) {
            let second = second.ok_or("invalid vector type")?;
            let third = third.ok_or("invalid vector type")?;
            let scope = self.frame.mark();
            let a_slot = self.frame.slot()?;
            let simple =
                |e: &Expr| matches!(e.kind, ExprKind::Ident(_)) || int_literal(e).is_some();
            if simple(a) && simple(b) {
                // Neither operand can fail or change anything.
                self.operand(a, second, "vector index", false)?;
                self.operand(b, third, "vector element", true)?;
            } else {
                self.expr(a)?.expect(second, "vector index")?;
                self.code.store(a_slot);
                self.expr(b)?.expect(third, "vector element")?;
                self.code.emit(&[0x48, 0x89, 0xc2]); // mov rdx,rax
                self.code.rhs_load(a_slot);
            }
            self.code.load(owner.slot);
            self.rt.vector_inline(&mut self.code, op);
            self.frame.restore(scope);
        } else if let [_, a, b] = args {
            let scope = self.frame.mark();
            let base = self.frame.slot()?;
            let a_slot = self.frame.slot()?;
            self.expr(a)?
                .expect(second.ok_or("invalid vector type")?, "vector index")?;
            self.code.store_argument(a_slot);
            let b_slot = self.frame.slot()?;
            self.expr(b)?
                .expect(third.ok_or("invalid vector type")?, "vector element")?;
            self.code.store_argument(b_slot);
            self.code.load(owner.slot);
            self.code.store_argument(base);
            self.code.arguments(base);
            let entry = self.rt.vector_op(&mut self.code, op);
            self.code.call(entry);
            self.frame.restore(scope);
        } else {
            if let [_, a] = args {
                self.expr(a)?
                    .expect(second.ok_or("invalid vector type")?, "vector operand")?;
                self.code.emit(&[0x48, 0x89, 0xc1]); // mov rcx,rax
            }
            self.code.load(owner.slot);
            // Common operations in a loop are small enough to inline. The
            // exact same null/index tests branch to the ordinary fault.
            if !(hot && self.rt.vector_inline(&mut self.code, op)) {
                let entry = self.rt.vector_op(&mut self.code, op);
                self.code.call(entry);
            }
        }
        Ok(result)
    }

    /// Loads a local or an integer literal into RCX, or RDX when `third`.
    fn operand(&mut self, e: &Expr, ty: Ty, context: &str, third: bool) -> NativeResult<()> {
        if let ExprKind::Ident(name) = &e.kind {
            let local = self.frame.local(name)?;
            local.ty.expect(ty, context)?;
            if third {
                self.code.third_load(local.slot);
            } else {
                self.code.rhs_load(local.slot);
            }
        } else if let Some(n) = int_literal(e) {
            Ty::Int.expect(ty, context)?;
            if third {
                self.code.third_constant(n);
            } else {
                self.code.rhs_constant(n);
            }
        } else {
            return Err("internal: operand is not simple".into());
        }
        Ok(())
    }

    /// The slot of a local that `later` cannot change, when reading it after
    /// `later` is the same as reading it before.
    fn stable_local(&self, lhs: &Expr, later: &Expr) -> Option<Local> {
        let ExprKind::Ident(name) = &lhs.kind else {
            return None;
        };
        let local = self.frame.lookup(name)?;
        (!local.ty.is_vec()
            && !matches!(later.kind, ExprKind::Ident(_))
            && int_literal(later).is_none()
            && scopes::keeps_locals(later))
        .then_some(local)
    }

    /// RCX = `rhs`, then RAX = the local read afterwards.
    fn operands_late(&mut self, local: Local, rhs: &'ast Expr, context: &str) -> NativeResult<()> {
        self.expr_expected(rhs, local.ty, context)?;
        self.code.emit(&[0x48, 0x89, 0xc1]); // mov rcx,rax
        self.code.load(local.slot);
        Ok(())
    }

    fn call_fn(
        &mut self,
        name: &str,
        entry: Label,
        count: usize,
        result: Ty,
        args: &'ast [Expr],
        param_type: impl Fn(&Self, usize) -> Ty,
    ) -> NativeResult<Ty> {
        if count != args.len() {
            return Err(format!(
                "`{name}` expects {count} arguments, got {}",
                args.len()
            ));
        }
        if let [first, remaining @ ..] = args {
            if remaining.len() > 1 {
                let scope = self.frame.mark();
                let mut first = None;
                for (i, arg) in args.iter().enumerate() {
                    let ty = param_type(self, i);
                    self.expr_expected(arg, ty, "function argument")?;
                    let slot = self.frame.slot()?;
                    first.get_or_insert(slot);
                    self.code.store_argument(slot);
                }
                if let Some(slot) = first {
                    self.code.arguments(slot);
                }
                self.code.call(entry);
                self.frame.restore(scope);
                return Ok(result);
            }
            let left = param_type(self, 0);
            if let [second] = remaining {
                if let Some(local) = self.stable_local(first, second) {
                    if local.ty == left {
                        let right = param_type(self, 1);
                        self.expr_expected(second, right, "function argument")?;
                        self.code.emit(&[0x48, 0x89, 0xc1]); // mov rcx,rax
                        self.code.load(local.slot);
                        self.code.call(entry);
                        return Ok(result);
                    }
                }
            }
            self.expr_expected(first, left, "function argument")?;
            if let [second] = remaining {
                let right = param_type(self, 1);
                if let ExprKind::Ident(name) = &second.kind {
                    let local = self.frame.local(name)?;
                    local.ty.expect(right, "function argument")?;
                    self.code.rhs_load(local.slot);
                } else if let Some(value) = int_literal(second) {
                    Ty::Int.expect(right, "function argument")?;
                    self.code.rhs_constant(value);
                } else {
                    self.load_rhs(right, second, "function argument")?;
                }
            }
        }
        self.code.call(entry);
        Ok(result)
    }

    fn binary(&mut self, op: BinOp, lhs: &'ast Expr, rhs: &'ast Expr) -> NativeResult<Ty> {
        let literal = int_literal(rhs);
        if let (Some(a), Some(b)) = (int_literal(lhs), literal) {
            if let Some((ty, value)) = fold_integers(op, a, b) {
                match value {
                    Some(value) => self.code.constant(value),
                    None if a == BROKEN_CONTRACT => {
                        let stop = self.rt.contract_error(&mut self.code, self.function);
                        self.code.jump(stop);
                    }
                    // Preserve a runtime trap at the original evaluation point.
                    None => self.code.jump(self.rt.arithmetic_error),
                }
                return Ok(ty);
            }
        }
        if let Some(cond) = comparison(op) {
            if !self.compare_values(op, lhs, rhs)? {
                self.code.boolean(cond);
            }
            return Ok(Ty::Bool);
        }
        if matches!(
            op,
            BinOp::Add
                | BinOp::Sub
                | BinOp::Mul
                | BinOp::Div
                | BinOp::Rem
                | BinOp::BitAnd
                | BinOp::BitOr
                | BinOp::BitXor
                | BinOp::Shl
                | BinOp::Shr
        ) {
            if let Some(local) = self.stable_local(lhs, rhs).filter(|l| l.ty == Ty::Int) {
                self.operands_late(local, rhs, "binary operands")?;
                self.integer(op)?;
                return Ok(Ty::Int);
            }
        }
        let left = self.expr(lhs)?;
        if matches!(op, BinOp::And | BinOp::Or) {
            left.expect(Ty::Bool, "logical operator")?;
            let done = self.code.label();
            self.code.emit(&[0x85, 0xc0]); // test eax,eax; keep the deciding operand
            self.code.branch(
                if op == BinOp::And {
                    Cond::Equal
                } else {
                    Cond::NotEqual
                },
                done,
            );
            self.expr(rhs)?.expect(Ty::Bool, "logical operator")?;
            self.code.bind(done);
            return Ok(Ty::Bool);
        }
        if left == Ty::Str && op == BinOp::Add {
            self.load_rhs(Ty::Str, rhs, "concatenation")?;
            self.rt.concat(&mut self.code);
            return Ok(Ty::Str);
        }
        if left.is_float() {
            self.load_rhs(left, rhs, "float operands")?;
            self.float_binary(left, op)?;
            return Ok(left);
        }
        if left != Ty::Bool || !takes_booleans(op) {
            left.expect(Ty::Int, "integer operator")?;
        }
        if let Some(rhs) = literal {
            Ty::Int.expect(left, "binary operands")?;
            self.integer_literal(op, rhs)?;
        } else if let ExprKind::Ident(name) = &rhs.kind {
            let local = self.frame.local(name)?;
            local.ty.expect(left, "binary operands")?;
            match op {
                BinOp::Mul => {
                    self.code.multiply_slot(local.slot);
                    self.overflow();
                }
                _ => {
                    if let Some(operation) = accumulator(op) {
                        self.code.accumulate_slot(operation, local.slot);
                        if matches!(op, BinOp::Add | BinOp::Sub) {
                            self.overflow();
                        }
                    } else {
                        self.code.rhs_load(local.slot);
                        self.integer(op)?;
                    }
                }
            }
        } else {
            self.load_rhs(left, rhs, "binary operands")?;
            self.integer(op)?;
        }
        Ok(left)
    }

    fn compare_values(
        &mut self,
        op: BinOp,
        lhs: &'ast Expr,
        rhs: &'ast Expr,
    ) -> NativeResult<bool> {
        // For a strictly positive threshold, all negative remainders (and
        // zero) compare the same way. Keeping the sign bit and low bits of
        // the dividend therefore gives identical comparison flags. Positive
        // dividends already equal their remainder in those low bits.
        if let ExprKind::Binary {
            op: BinOp::Rem,
            lhs: dividend,
            rhs: divisor,
        } = &lhs.kind
        {
            if let (Some(d), Some(k)) = (int_literal(divisor), int_literal(rhs)) {
                let d = d.unsigned_abs();
                if d >= 2 && d.is_power_of_two() && k > 0 && k <= i64::from(i32::MAX) {
                    self.expr(dividend)?.expect(Ty::Int, "integer operator")?;
                    self.code.rhs_constant(i64::MIN | ((d - 1) as i64));
                    self.code.emit(&[0x48, 0x21, 0xc8]); // and rax,rcx
                    self.code.accumulate(Accumulate::Compare, k as i32);
                    return Ok(false);
                }
            }
        }
        if let (ExprKind::Ident(name), Some(immediate)) = (
            &lhs.kind,
            int_literal(rhs).and_then(|n| i32::try_from(n).ok()),
        ) {
            let local = self.frame.local(name)?;
            if local.ty == Ty::Int
                && self
                    .code
                    .slot_immediate(local.slot, Accumulate::Compare, immediate)
            {
                return Ok(false);
            }
        }
        if let Some(local) = self.stable_local(lhs, rhs).filter(|l| l.ty == Ty::Int) {
            self.operands_late(local, rhs, "binary operands")?;
            self.code.emit(&[0x48, 0x39, 0xc8]); // cmp rax,rcx
            return Ok(false);
        }
        let left = self.expr(lhs)?;
        if left.is_float() {
            self.load_rhs(left, rhs, "float comparison")?;
            self.float_compare(left, op);
            return Ok(true);
        }
        if !matches!(op, BinOp::Eq | BinOp::Ne) {
            left.expect(Ty::Int, "ordered comparison")?;
        }
        if left == Ty::Unit {
            return Err("cannot compare unit values in native mode".into());
        }
        if left.is_vec() {
            return Err("cannot compare vector storage handles".into());
        }
        if left == Ty::Str {
            self.load_rhs(Ty::Str, rhs, "string comparison")?;
            self.rt.compare_strings(&mut self.code);
            return Ok(false);
        }
        // Integer ordering is always signed, including memory operands.
        if let Some(rhs) = int_literal(rhs) {
            Ty::Int.expect(left, "binary operands")?;
            if let Ok(rhs) = i32::try_from(rhs) {
                self.code.accumulate(Accumulate::Compare, rhs);
                return Ok(false);
            }
            self.code.rhs_constant(rhs);
        } else if let ExprKind::Ident(name) = &rhs.kind {
            let local = self.frame.local(name)?;
            local.ty.expect(left, "binary operands")?;
            self.code.compare(local.slot);
            return Ok(false);
        } else {
            self.load_rhs(left, rhs, "binary operands")?;
        }
        self.code.emit(&[0x48, 0x39, 0xc8]); // cmp rax,rcx
        Ok(false)
    }

    fn load_rhs(&mut self, ty: Ty, rhs: &'ast Expr, context: &str) -> NativeResult<()> {
        // Keep the left value live across arbitrary calls and branches in rhs.
        let scope = self.frame.mark();
        let slot = self.frame.slot()?;
        self.code.store(slot);
        self.expr_expected(rhs, ty, context)?;
        self.code.emit(&[0x48, 0x89, 0xc1]); // mov rcx,rax
        self.code.load(slot);
        self.frame.restore(scope);
        Ok(())
    }

    fn overflow(&mut self) {
        self.code.branch(Cond::Overflow, self.rt.arithmetic_error);
    }

    /// The lhs is already evaluated in RAX. A literal cannot call or mutate,
    /// so it never needs the ordinary temporary frame slot.
    fn integer_literal(&mut self, op: BinOp, rhs: i64) -> NativeResult<()> {
        use BinOp::*;
        match (op, rhs) {
            (Add | Sub | BitOr | BitXor, 0) | (Mul | Div, 1) | (BitAnd, -1) => return Ok(()),
            (Mul | BitAnd, 0) | (Rem, 1) => {
                self.code.constant(0);
                return Ok(());
            }
            (Mul | Div | Rem, -1) => {
                self.code.emit(&[0x48, 0xf7, 0xd8]); // neg rax, traps on MIN
                self.overflow();
                if op == Rem {
                    self.code.constant(0);
                }
                return Ok(());
            }
            (Div | Rem, 0) => {
                self.code.jump(self.rt.arithmetic_error);
                return Ok(());
            }
            (Shl | Shr, _) => {
                match mikasa_syntax::expr::shift(rhs) {
                    Some(0) => {}
                    // shl/sar rax,imm8
                    Some(by) => {
                        let form = if op == Shl { 0xe0 } else { 0xf8 };
                        self.code.emit(&[0x48, 0xc1, form, by as u8]);
                    }
                    None => self.code.jump(self.rt.arithmetic_error),
                }
                return Ok(());
            }
            (Div | Rem, _) => {
                return self.divide_literal(op, rhs);
            }
            _ => {}
        }
        if let Ok(immediate) = i32::try_from(rhs) {
            match op {
                Add => self.code.accumulate(Accumulate::Add, immediate),
                Sub => self.code.accumulate(Accumulate::Sub, immediate),
                Mul => self.code.multiply_immediate(immediate),
                BitAnd => self.code.accumulate(Accumulate::And, immediate),
                BitOr => self.code.accumulate(Accumulate::Or, immediate),
                BitXor => self.code.accumulate(Accumulate::Xor, immediate),
                _ => return Err("unsupported integer operator".into()),
            }
            if matches!(op, Add | Sub | Mul) {
                self.overflow();
            }
            return Ok(());
        }
        self.code.rhs_constant(rhs);
        self.integer(op)
    }

    fn divide(&mut self, op: BinOp) {
        self.code.emit(&[0x48, 0x99, 0x48, 0xf7, 0xf9]); // cqo; idiv rcx
        if op == BinOp::Rem {
            self.code.emit(&[0x48, 0x89, 0xd0]);
        }
    }

    /// Divide by a proven nonzero constant of magnitude >= 2, without IDIV.
    fn divide_literal(&mut self, op: BinOp, divisor: i64) -> NativeResult<()> {
        let d = divisor.unsigned_abs();
        if d.is_power_of_two() {
            let shift = d.ilog2() as u8;
            // A negative dividend needs d-1 added before signed right
            // shifting to round toward zero. Compute that bias without abs(MIN).
            self.code.emit(&[
                0x48,
                0x99, // cqo (rdx = sign mask)
                0x48,
                0xc1,
                0xea,
                64 - shift, // shr rdx,64-shift
                0x48,
                0x01,
                0xd0, // add rax,rdx
            ]);
            if op == BinOp::Rem {
                if let Ok(mask) = i32::try_from(d - 1) {
                    self.code.accumulate(Accumulate::And, mask);
                } else {
                    self.code.rhs_constant((d - 1) as i64);
                    self.code.emit(&[0x48, 0x21, 0xc8]); // and rax,rcx
                }
                self.code.emit(&[0x48, 0x29, 0xd0]); // subtract bias from low bits
            } else {
                self.code.emit(&[0x48, 0xc1, 0xf8, shift]); // sar rax,shift
                if divisor < 0 {
                    self.code.emit(&[0x48, 0xf7, 0xd8]); // neg rax
                }
            }
            return Ok(());
        }
        // Near a power of two the full-width path below already replaces
        // the quotient multiply with a shift and adds; keep it branchless.
        if op == BinOp::Rem
            && i32::try_from(d).is_ok()
            && !(d - 1).is_power_of_two()
            && !(d + 1).is_power_of_two()
            && !self.frame.loops.is_empty()
        {
            // For a signed 32-bit n, let m=ceil(2^64/d) and e=m*d-2^64.
            // Here 0<e<d<2^31 (non-powers of two), so |n|*e<2^64.
            // For n>=0 the high half of ((m*n mod 2^64)*d) is n%d.
            // For n<0 the fractional error is strictly negative; the high
            // half is d-1+(n%d), even when n is an exact multiple.
            let wide = self.code.label();
            let done = self.code.label();
            self.code.emit(&[0x48, 0x63, 0xc8, 0x48, 0x39, 0xc8]); // movsxd rcx,eax; cmp rax,rcx
            self.code.branch(Cond::NotEqual, wide);
            self.code.emit(&[0x49, 0x89, 0xc1, 0x49, 0xc1, 0xf9, 63]); // r9 = sign mask
            self.code.emit(&[0x41, 0x81, 0xe1]); // and r9d,d-1
            self.code.emit(&((d - 1) as u32).to_le_bytes());
            self.code.rhs_constant((u64::MAX / d + 1) as i64);
            self.code.emit(&[0x48, 0x0f, 0xaf, 0xc1]); // imul rax,rcx
            self.code.rhs_constant(d as i64);
            self.code
                .emit(&[0x48, 0xf7, 0xe1, 0x48, 0x89, 0xd0, 0x4c, 0x29, 0xc8]); // mul rcx; mov rax,rdx; sub rax,r9
            self.code.jump(done);
            self.code.bind(wide);
            self.divide_full_width(op, divisor)?;
            self.code.bind(done);
            return Ok(());
        }
        if self.frame.loops.is_empty() {
            if op == BinOp::Rem && u32::try_from(d).is_ok() {
                // For n,d < 2^32, m = ceil(2^64 / d) satisfies
                // n * (m*d - 2^64) < 2^64. Thus the high half of
                // ((m*n mod 2^64) * d) equals n%d.
                let wide = self.code.label();
                let done = self.code.label();
                self.code.emit(&[0x89, 0xc1, 0x48, 0x39, 0xc8]); // mov ecx,eax; cmp rax,rcx
                self.code.branch(Cond::NotEqual, wide);
                let reciprocal = u64::MAX / d + 1;
                self.code.rhs_constant(reciprocal as i64);
                self.code.emit(&[0x48, 0x0f, 0xaf, 0xc1]); // imul rax,rcx (low half)
                self.code.rhs_constant(d as i64);
                self.code.emit(&[0x48, 0xf7, 0xe1, 0x48, 0x89, 0xd0]); // mul rcx; mov rax,rdx
                self.code.jump(done);
                self.code.bind(wide);
                self.code.rhs_constant(divisor);
                self.divide(op);
                self.code.bind(done);
                return Ok(());
            }
            // Non-power reciprocals expand to several instructions. Prefer
            // compact IDIV unless we know syntactically this code may repeat.
            // Here d>=2, so neither of IDIV's exceptional cases is possible.
            self.code.rhs_constant(divisor);
            self.divide(op);
            return Ok(());
        }

        self.divide_full_width(op, divisor)
    }

    fn divide_full_width(&mut self, op: BinOp, divisor: i64) -> NativeResult<()> {
        let d = divisor.unsigned_abs();
        let (magic, shift) =
            division_magic(d).ok_or("internal: missing native division reciprocal")?;
        if op == BinOp::Rem || magic < 0 {
            self.code.emit(&[0x49, 0x89, 0xc1]); // mov r9,rax (original input)
        }
        self.code.rhs_constant(magic);
        self.code.emit(&[0x48, 0xf7, 0xe9]); // imul rcx -> rdx:rax
        if magic < 0 {
            // The selected unsigned multiplier exceeded i64::MAX.
            self.code.emit(&[0x4c, 0x01, 0xca]); // add rdx,r9
        }
        // For negative inputs the signed high product rounded down. Its
        // correction bit is simply the sign of the original dividend; read
        // that independent input when available rather than waiting for IMUL.
        if op == BinOp::Rem || magic < 0 {
            self.code.emit(&[0x4c, 0x89, 0xc8]); // mov rax,r9
        } else {
            self.code.emit(&[0x48, 0x89, 0xd0]); // mov rax,rdx
        }
        self.code.emit(&[0x48, 0xc1, 0xe8, 63]); // shr rax,63
        if shift != 0 {
            self.code.emit(&[0x48, 0xc1, 0xfa, shift]); // sar rdx,shift
        }
        self.code.emit(&[0x48, 0x01, 0xc2]); // add rdx,rax (round toward zero)
        if op == BinOp::Rem {
            if (d + 1).is_power_of_two() || (d - 1).is_power_of_two() {
                // For d = 2^k ± 1, r = (n ∓ q) - (q << k). The temporary
                // machine ops are modulo 2^64; the signed result equals n%d
                // and is representable, even for n=MIN. This is a lowering of
                // one checked remainder, not a rewrite of source additions.
                let below = (d + 1).is_power_of_two();
                let power = if below { d + 1 } else { d - 1 };
                self.code.emit(&[0x4c, 0x89, 0xc8]); // mov rax,r9
                self.code
                    .emit(&[0x48, if below { 0x01 } else { 0x29 }, 0xd0]); // add/sub rax,rdx
                self.code.emit(&[0x48, 0xc1, 0xe2, power.ilog2() as u8]); // shl rdx,k
                self.code.emit(&[0x48, 0x29, 0xd0]); // sub rax,rdx
                return Ok(());
            } else if let Ok(short) = i32::try_from(d) {
                if let Ok(tiny) = i8::try_from(short) {
                    self.code.emit(&[0x48, 0x6b, 0xd2, tiny as u8]); // imul rdx,rdx,imm8
                } else {
                    self.code.emit(&[0x48, 0x69, 0xd2]); // imul rdx,rdx,imm32
                    self.code.emit(&short.to_le_bytes());
                }
            } else {
                self.code.rhs_constant(d as i64);
                self.code.emit(&[0x48, 0x0f, 0xaf, 0xd1]); // imul rdx,rcx
            }
            self.code.emit(&[0x4c, 0x89, 0xc8, 0x48, 0x29, 0xd0]); // rax = original - q*d
        } else {
            self.code.emit(&[0x48, 0x89, 0xd0]); // mov rax,rdx
            if divisor < 0 {
                self.code.emit(&[0x48, 0xf7, 0xd8]); // neg rax
            }
        }
        Ok(())
    }

    /// On entry RAX is lhs, RCX is rhs. Only signed, checked i64 arithmetic.
    fn integer(&mut self, op: BinOp) -> NativeResult<()> {
        match op {
            BinOp::Add => self.code.emit(&[0x48, 0x01, 0xc8]),
            BinOp::Sub => self.code.emit(&[0x48, 0x29, 0xc8]),
            BinOp::Mul => self.code.emit(&[0x48, 0x0f, 0xaf, 0xc1]),
            BinOp::BitAnd => self.code.emit(&[0x48, 0x21, 0xc8]),
            BinOp::BitOr => self.code.emit(&[0x48, 0x09, 0xc8]),
            BinOp::BitXor => self.code.emit(&[0x48, 0x31, 0xc8]),
            BinOp::Shl | BinOp::Shr => {
                // Unsigned, so one comparison also refuses a negative amount.
                self.code.emit(&[0x48, 0x83, 0xf9, 63]); // cmp rcx,63
                self.code.branch(Cond::Above, self.rt.arithmetic_error);
                let form = if op == BinOp::Shl { 0xe0 } else { 0xf8 };
                self.code.emit(&[0x48, 0xd3, form]); // shl/sar rax,cl
            }
            BinOp::Div | BinOp::Rem => {
                let divide = self.code.label();
                self.code.emit(&[0x48, 0x85, 0xc9]); // test rcx,rcx
                self.code.branch(Cond::Equal, self.rt.arithmetic_error);
                self.code.emit(&[0x48, 0x83, 0xf9, 0xff]); // cmp rcx,-1
                self.code.branch(Cond::NotEqual, divide);
                self.code.emit(&[0x48, 0xba]); // movabs rdx,MIN
                self.code.emit(&i64::MIN.to_le_bytes());
                self.code.emit(&[0x48, 0x39, 0xd0]); // cmp rax,rdx
                self.code.branch(Cond::Equal, self.rt.arithmetic_error);
                self.code.bind(divide);
                self.divide(op);
            }
            _ => return Err("unsupported integer operator".into()),
        }
        if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) {
            self.overflow();
        }
        Ok(())
    }
}

/// For non-powers of two, select m=ceil(2^(64+s)/d) with
/// 0 < m*d-2^(64+s) < 2^(s+1). Such a shift always exists at
/// floor(log2(d)), where the error is already less than d < 2^(s+1).
/// For every |n|<=2^63, this gives an approximation error >0 and <1/d
/// for n != 0 so it cannot cross the next integer. Positive n is rounded
/// down correctly; negative n is exactly one below truncation toward zero
/// (including when n/d is exactly integral).
fn division_magic(d: u64) -> Option<(i64, u8)> {
    let divisor = u128::from(d);
    for shift in 0..=d.ilog2() {
        let scale = 1_u128 << (64 + shift);
        let magic = scale.div_ceil(divisor);
        let error = magic * divisor - scale;
        if error < (1_u128 << (shift + 1)) {
            return Some((u64::try_from(magic).ok()? as i64, shift as u8));
        }
    }
    None
}

fn comparison(op: BinOp) -> Option<Cond> {
    match op {
        BinOp::Eq => Some(Cond::Equal),
        BinOp::Ne => Some(Cond::NotEqual),
        BinOp::Gt => Some(Cond::Greater),
        BinOp::Ge => Some(Cond::GreaterEqual),
        BinOp::Lt => Some(Cond::Less),
        BinOp::Le => Some(Cond::LessEqual),
        _ => None,
    }
}

fn accumulator(op: BinOp) -> Option<Accumulate> {
    match op {
        BinOp::Add => Some(Accumulate::Add),
        BinOp::Sub => Some(Accumulate::Sub),
        BinOp::BitAnd => Some(Accumulate::And),
        BinOp::BitOr => Some(Accumulate::Or),
        BinOp::BitXor => Some(Accumulate::Xor),
        _ => None,
    }
}

// Only this side-effect-free shape skips ordinary lowering. A negation that
// would itself overflow deliberately falls through to the checked emitter.
fn int_literal(expr: &Expr) -> Option<i64> {
    match &expr.kind {
        ExprKind::Literal(Literal::Int(n)) => Some(*n),
        ExprKind::Unary {
            op: UnOp::Neg,
            expr,
        } => match &expr.kind {
            ExprKind::Literal(Literal::Int(n)) => n.checked_neg(),
            _ => None,
        },
        _ => None,
    }
}
