//! Dynamic ahead-of-time compilation. Every statement and expression becomes
//! x86-64 machine code; control flow, integer arithmetic and conditions run
//! inline, and the remaining operations call the runtime that the interpreter
//! uses, so both give the same results.

mod asm;
mod compile;
mod package;

pub(crate) use package::hosted_executable;
pub use package::{compress, run_packed, share_runtime, shared_runtime, supported};

use super::{check_phantom_assignment, phantom_type, type_label, type_matches};
use super::{FuncDef, Interpreter, Outcome};
use crate::bytecode::WasmModule;
use crate::env::Env;
use crate::error::RuntimeError;
use crate::value::{ClosureData, Value};
use mikasa_syntax::ast::Span;
use mikasa_syntax::expr::{AssignOp, BinOp, Block, Expr, ExprKind, Literal, Pattern, Type, UnOp};
use mikasa_syntax::program::{Item, Program};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

type Scope = Rc<RefCell<Env>>;

const HEAP: u64 = 3;
const INT: u64 = 1;
const BOOL: u64 = 2;
const UNIT: u64 = 0;

const OP_SITE: u32 = 0;
const OP_ENTER: u32 = 1;
const OP_LEAVE: u32 = 2;
const OP_OPEN: u32 = 3;
const OP_FLUSH: u32 = 4;
const OP_DEFER: u32 = 5;
const OP_RESULT: u32 = 6;
const OP_DROP: u32 = 7;
const OP_MOVE: u32 = 8;

const DONE: i32 = 0;
const RETURNED: i32 = 1;
const BROKE: i32 = 2;
const CONTINUED: i32 = 3;
const FAILED: i32 = -1;

/// Operand slots of all running functions together.
const SLOTS: usize = 1 << 18;
const CALLS: usize = 20_000;

#[derive(Serialize, Deserialize, Clone, Copy)]
enum Test {
    If,
    While,
    Guard,
    Ternary,
    AndLeft,
    AndRight,
    OrLeft,
    OrRight,
    /// A match guard: anything but `true` is false.
    Arm,
}

#[derive(Serialize, Deserialize)]
enum Target {
    Name(String),
    Tuple(Vec<Target>),
    Other(Span),
}

#[derive(Serialize, Deserialize)]
enum Part {
    Text(String),
    Value,
}

/// The constant operands of one runtime call.
#[derive(Serialize, Deserialize)]
enum Op {
    Fail(String),
    Float(f64),
    Text(String),
    Template(Vec<Part>),
    Load(String),
    Path(Vec<String>),
    Unary(UnOp),
    Binary(BinOp),
    Test(Test),
    Coalesce,
    Assign(String, AssignOp),
    AssignField(String, AssignOp, Span),
    AssignIndex(AssignOp, Span),
    Destructure(Vec<Target>),
    Array(u32),
    Tuple(u32),
    Index,
    SliceCheck,
    SliceBound(bool),
    Slice(bool),
    Member(String, bool),
    MutableField(String, bool, Span),
    CheckRecord(String, Vec<String>, bool),
    Record(String, Vec<String>, bool),
    Cast(Type),
    /// Opens a scope when the pattern matches.
    Arm(Pattern),
    /// Matches in the current scope.
    Matches(Pattern),
    Closure(Vec<String>, u32),
    Try,
    /// `let x = e?`; the inner span is for functions that return a Result.
    LetTry(Span),
    Debug(String, bool),
    Gateway(String, u32),
    Call(String, u32, Vec<Option<String>>),
    Method(String, u32, bool),
    ReadLine(u32, Option<String>, bool),
    CallPath(Vec<String>, u32),
    Let(String, bool, Option<Type>),
    Step(String, bool),
    Range(bool),
    Items,
    Next(Option<String>),
}

#[derive(Serialize, Deserialize)]
struct Site {
    op: Op,
    span: Span,
}

#[derive(Serialize, Deserialize, Clone, Copy)]
struct Entry {
    offset: u32,
    slots: u32,
}

/// What the machine code needs beside itself.
#[derive(Serialize, Deserialize)]
struct Meta {
    /// Declarations without bodies; contracts stay.
    items: Vec<Item>,
    wasm: Vec<WasmModule>,
    entries: Vec<Entry>,
    functions: Vec<(Option<String>, String, u32)>,
    sites: Vec<Site>,
    access: Access,
}

/// Which operations of the native gateway a program may use.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Access {
    /// Only what standalone native code does by itself.
    None,
    /// Also library calls that compute in memory.
    Local,
    /// Every host service.
    Host,
}

/// A compiled program.
pub struct Image {
    code: Vec<u8>,
    meta: Meta,
    /// Mistakes found while compiling that would fail when reached.
    faults: Vec<String>,
}

/// Compiles a resolved program.
pub fn compile(program: &Program, wasm: Vec<WasmModule>, access: Access) -> Result<Image, String> {
    compile::program(program, wasm, access)
}

impl Image {
    pub fn faults(&self) -> &[String] {
        &self.faults
    }

    pub fn code(&self) -> &[u8] {
        &self.code
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Slot {
    tag: u64,
    bits: i64,
}

/// Executable memory shared by the threads of one program.
struct Code {
    at: *mut u8,
    len: usize,
}

// SAFETY: the mapping is read-only and executable after construction.
unsafe impl Send for Code {}
unsafe impl Sync for Code {}

#[cfg(windows)]
mod memory {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn VirtualAlloc(at: *mut c_void, len: usize, kind: u32, protect: u32) -> *mut c_void;
        fn VirtualProtect(at: *mut c_void, len: usize, protect: u32, old: *mut u32) -> i32;
        fn VirtualFree(at: *mut c_void, len: usize, kind: u32) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
        fn FlushInstructionCache(process: *mut c_void, at: *const c_void, len: usize) -> i32;
    }

    pub fn map(code: &[u8], len: usize) -> Option<*mut u8> {
        // SAFETY: a fresh private mapping of `len` bytes, at least `code.len()`.
        unsafe {
            let at = VirtualAlloc(std::ptr::null_mut(), len, 0x3000, 0x04);
            if at.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(code.as_ptr(), at.cast(), code.len());
            let mut old = 0;
            if VirtualProtect(at, len, 0x20, &mut old) == 0 {
                VirtualFree(at, 0, 0x8000);
                return None;
            }
            FlushInstructionCache(GetCurrentProcess(), at, len);
            Some(at.cast())
        }
    }

    pub fn unmap(at: *mut u8, _len: usize) {
        // SAFETY: `at` came from `map` and nothing runs in it any more.
        unsafe { VirtualFree(at.cast(), 0, 0x8000) };
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod memory {
    pub fn map(code: &[u8], len: usize) -> Option<*mut u8> {
        // SAFETY: a fresh private mapping of `len` bytes, at least `code.len()`.
        unsafe {
            let at = libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            );
            if at == libc::MAP_FAILED {
                return None;
            }
            std::ptr::copy_nonoverlapping(code.as_ptr(), at.cast(), code.len());
            if libc::mprotect(at, len, libc::PROT_READ | libc::PROT_EXEC) != 0 {
                libc::munmap(at, len);
                return None;
            }
            Some(at.cast())
        }
    }

    pub fn unmap(at: *mut u8, len: usize) {
        // SAFETY: `at` came from `map` and nothing runs in it any more.
        unsafe { libc::munmap(at.cast(), len) };
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod memory {
    pub fn map(_: &[u8], _: usize) -> Option<*mut u8> {
        None
    }
    pub fn unmap(_: *mut u8, _: usize) {}
}

impl Drop for Code {
    fn drop(&mut self) {
        memory::unmap(self.at, self.len);
    }
}

struct Loaded {
    code: Code,
    meta: Meta,
    program: Program,
}

enum Items {
    Range(i64, i64, bool),
    List(std::vec::IntoIter<Value>),
}

impl Items {
    fn next(&mut self) -> Option<Value> {
        match self {
            Items::List(list) => list.next(),
            Items::Range(next, end, inclusive) => {
                if *next > *end || (*next == *end && !*inclusive) {
                    return None;
                }
                let value = *next;
                if value == *end {
                    *inclusive = false;
                } else {
                    *next += 1;
                }
                Some(Value::Int(value))
            }
        }
    }
}

/// The state of one running program.
pub(super) struct Machine {
    loaded: Arc<Loaded>,
    slots: *mut Slot,
    pool: Vec<Value>,
    top: usize,
    calls: usize,
    scopes: Vec<Scope>,
    defers: Vec<Vec<u32>>,
    items: HashMap<usize, Items>,
    result: Value,
    error: Option<RuntimeError>,
}

impl Drop for Machine {
    fn drop(&mut self) {
        // SAFETY: `slots` came from `Box::into_raw` in `Machine::new`.
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(self.slots, SLOTS)) });
    }
}

#[cfg(target_arch = "x86_64")]
mod abi {
    use super::Context;
    pub type Dispatch = extern "win64" fn(*mut Context, u32, u32, u32) -> i64;
    pub type Function = extern "win64" fn(*mut Context) -> i64;
    pub extern "win64" fn enter_runtime(c: *mut Context, op: u32, site: u32, depth: u32) -> i64 {
        super::dispatch(c, op, site, depth)
    }
}
#[cfg(not(target_arch = "x86_64"))]
mod abi {
    use super::Context;
    pub type Dispatch = extern "C" fn(*mut Context, u32, u32, u32) -> i64;
    pub type Function = extern "C" fn(*mut Context) -> i64;
    pub extern "C" fn enter_runtime(c: *mut Context, op: u32, site: u32, depth: u32) -> i64 {
        super::dispatch(c, op, site, depth)
    }
}
use abi::{enter_runtime, Dispatch, Function};

#[repr(C)]
struct Context {
    dispatch: Dispatch,
    slots: *mut Slot,
    interp: *mut Interpreter,
    base: usize,
}

fn fail<T>(message: impl Into<String>, span: Span) -> Result<T, RuntimeError> {
    Err(RuntimeError::new(message, span))
}

impl Machine {
    fn new(loaded: Arc<Loaded>) -> Box<Self> {
        let slots = vec![Slot { tag: UNIT, bits: 0 }; SLOTS].into_boxed_slice();
        Box::new(Self {
            loaded,
            slots: Box::into_raw(slots).cast(),
            pool: Vec::new(),
            top: 0,
            calls: 0,
            scopes: Vec::new(),
            defers: Vec::new(),
            items: HashMap::new(),
            result: Value::Unit,
            error: None,
        })
    }

    pub(super) fn allows(&self, code: i64) -> Result<(), String> {
        let access = self.loaded.meta.access;
        if access == Access::Host
            || (crate::portable_host::FIRST..=crate::portable_host::LAST).contains(&code)
            || (access == Access::Local && crate::hosted_native_services::local_operation(code))
        {
            Ok(())
        } else {
            Err("external host access requires explicit permission via --services".into())
        }
    }

    /// The classic network libraries need the same grant as the gateway.
    pub(super) fn allows_module(&self, module: &str) -> Result<(), String> {
        if self.loaded.meta.access != Access::Host && matches!(module, "net" | "ws" | "http") {
            return Err(format!(
                "network access of `{module}` requires explicit permission via --services"
            ));
        }
        Ok(())
    }

    fn slot(&self, at: usize) -> Slot {
        assert!(at < SLOTS);
        // SAFETY: in bounds, and no reference into the slots is alive.
        unsafe { self.slots.add(at).read() }
    }

    fn put(&mut self, at: usize, value: Value) {
        assert!(at < SLOTS);
        let (tag, bits) = match value {
            Value::Int(n) => (INT, n),
            Value::Bool(b) => (BOOL, i64::from(b)),
            Value::Unit => (UNIT, 0),
            other => {
                self.pool[at] = other;
                (HEAP, 0)
            }
        };
        if tag != HEAP && !matches!(self.pool[at], Value::Unit) {
            self.pool[at] = Value::Unit;
        }
        // SAFETY: in bounds, and no reference into the slots is alive.
        unsafe { self.slots.add(at).write(Slot { tag, bits }) };
    }

    fn take(&mut self, at: usize) -> Value {
        let slot = self.slot(at);
        match slot.tag {
            INT => Value::Int(slot.bits),
            BOOL => Value::Bool(slot.bits != 0),
            UNIT => Value::Unit,
            _ => std::mem::replace(&mut self.pool[at], Value::Unit),
        }
    }

    fn peek(&mut self, at: usize) -> Value {
        let value = self.take(at);
        self.put(at, value.clone());
        value
    }

    fn take_all(&mut self, at: usize, count: u32) -> Vec<Value> {
        (at..at + count as usize).map(|i| self.take(i)).collect()
    }

    fn scope(&self) -> Scope {
        Rc::clone(self.scopes.last().expect("a running function has a scope"))
    }
}

fn dispatch(context: *mut Context, op: u32, site: u32, depth: u32) -> i64 {
    // SAFETY: `run_compiled` owns the context and lends the interpreter for
    // the duration of the call; no other reference to it is in use.
    let (interp, at) = unsafe { (&mut *(*context).interp, (*context).base + depth as usize) };
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        interp.compiled_op(op, site, at)
    }))
    .unwrap_or_else(|_| fail("internal error in the Mikasa runtime", Span::default()));
    match done {
        Ok(answer) => i64::from(answer),
        Err(error) => {
            interp.machine().error = Some(error);
            i64::from(FAILED)
        }
    }
}

fn inner(payload: &[Value]) -> Value {
    payload.first().cloned().unwrap_or(Value::Unit)
}

fn destructure(
    targets: &[Target],
    value: Value,
    env: &Scope,
    span: Span,
) -> Result<(), RuntimeError> {
    let Value::Tuple(items) = value else {
        return fail(
            format!("destructuring expects a tuple, got {}", value.type_name()),
            span,
        );
    };
    if items.len() != targets.len() {
        return fail(
            format!(
                "tuple of {} elements for {} targets",
                items.len(),
                targets.len()
            ),
            span,
        );
    }
    for (target, value) in targets.iter().zip(items) {
        match target {
            Target::Name(name) => {
                if !env.borrow_mut().set(name, value.clone()) {
                    env.borrow_mut().define(name.clone(), value);
                }
            }
            Target::Tuple(inner) => destructure(inner, value, env, span)?,
            Target::Other(at) => return fail("unsupported destructuring target", *at),
        }
    }
    Ok(())
}

fn test(kind: Test, value: &Value, span: Span) -> Result<bool, RuntimeError> {
    if let Some(b) = value.as_bool() {
        return Ok(b);
    }
    let ty = value.type_name();
    let message = match kind {
        Test::Arm => return Ok(false),
        Test::If => "`if` condition is not bool".to_owned(),
        Test::While => "`while` condition is not bool".to_owned(),
        Test::Guard => "`guard` condition is not bool".to_owned(),
        Test::Ternary => format!("ternary condition is not bool (got {ty})"),
        Test::AndLeft => format!("operator And invalid for {ty} and <rhs>"),
        Test::OrLeft => format!("operator Or invalid for {ty} and <rhs>"),
        Test::AndRight => format!("operator And invalid for bool and {ty}"),
        Test::OrRight => format!("operator Or invalid for bool and {ty}"),
    };
    fail(message, span)
}

fn placeholder() -> Expr {
    Expr::new(ExprKind::Literal(Literal::Int(0)), Span::default())
}

impl Interpreter {
    fn machine(&mut self) -> &mut Machine {
        self.compiled.as_mut().expect("compiled code is running")
    }

    pub(super) fn enter_compiled(&mut self, globals: &Scope) -> Result<Outcome, RuntimeError> {
        let loaded = Arc::clone(&self.machine().loaded);
        for (owner, name, code) in &loaded.meta.functions {
            let table = match owner {
                Some(owner) => self.methods.get_mut(owner),
                None => Some(&mut self.funcs),
            };
            let def: Option<&mut FuncDef> = table
                .and_then(|table| table.get_mut(name))
                .and_then(Rc::get_mut);
            match def {
                Some(def) => def.code = Some(*code as usize),
                None => {
                    return fail(
                        format!("compiled function `{name}` has no declaration"),
                        Span::default(),
                    )
                }
            }
        }
        self.run_compiled(0, globals)
    }

    pub(super) fn run_compiled(
        &mut self,
        code: usize,
        scope: &Scope,
    ) -> Result<Outcome, RuntimeError> {
        let m = self.machine();
        let Some(&entry) = m.loaded.meta.entries.get(code) else {
            return fail("invalid compiled function", Span::default());
        };
        let base = m.top;
        let end = base + entry.slots as usize + 1;
        if end > SLOTS || m.calls >= CALLS {
            return fail("stack overflow", Span::default());
        }
        if m.pool.len() < end {
            m.pool.resize(end, Value::Unit);
        }
        m.top = end;
        m.calls += 1;
        let (scopes, defers) = (m.scopes.len(), m.defers.len());
        m.scopes.push(Rc::clone(scope));
        let mut context = Context {
            dispatch: enter_runtime,
            // SAFETY: `base` is inside the slots.
            slots: unsafe { m.slots.add(base) },
            interp: std::ptr::null_mut(),
            base,
        };
        // SAFETY: entries are checked against the length of the code when it
        // is loaded, and each starts with the prologue of `Asm::enter`.
        let function: Function =
            unsafe { std::mem::transmute(m.loaded.code.at.add(entry.offset as usize)) };
        context.interp = self;
        let status = function(&mut context) as i32;
        let m = self.machine();
        m.scopes.truncate(scopes);
        m.defers.truncate(defers);
        m.pool[base..end].fill(Value::Unit);
        if !m.items.is_empty() {
            m.items.retain(|at, _| *at < base);
        }
        m.top = base;
        m.calls -= 1;
        let value = std::mem::replace(&mut m.result, Value::Unit);
        match status {
            DONE => Ok(Outcome::Normal(value)),
            RETURNED => Ok(Outcome::Return(value)),
            BROKE => Ok(Outcome::Break),
            CONTINUED => Ok(Outcome::Continue),
            _ => Err(m
                .error
                .take()
                .unwrap_or_else(|| RuntimeError::new("compiled code failed", Span::default()))),
        }
    }

    fn compiled_op(&mut self, op: u32, site: u32, at: usize) -> Result<bool, RuntimeError> {
        let m = self.machine();
        match op {
            OP_SITE => {
                let loaded = Arc::clone(&m.loaded);
                let Some(site) = loaded.meta.sites.get(site as usize) else {
                    return fail("invalid compiled site", Span::default());
                };
                return self.compiled_site(&site.op, site.span, at);
            }
            OP_ENTER => {
                let child = Env::child(&m.scope());
                m.scopes.push(child);
            }
            OP_LEAVE => {
                m.scopes.pop();
            }
            OP_OPEN => m.defers.push(Vec::new()),
            OP_DEFER => {
                if let Some(frame) = m.defers.last_mut() {
                    frame.push(site);
                }
            }
            OP_FLUSH => {
                let frame = m.defers.pop().unwrap_or_default();
                let scope = m.scope();
                let pending = m.error.take();
                let result = std::mem::replace(&mut m.result, Value::Unit);
                for body in frame.into_iter().rev() {
                    self.run_compiled(body as usize, &scope)?;
                }
                let m = self.machine();
                m.error = pending;
                m.result = result;
            }
            OP_RESULT => m.result = m.take(at),
            OP_DROP => {
                m.take(at);
            }
            OP_MOVE => {
                let value = m.take(at);
                m.put(at - site as usize, value);
            }
            _ => return fail("invalid compiled operation", Span::default()),
        }
        Ok(false)
    }

    fn compiled_site(&mut self, op: &Op, span: Span, at: usize) -> Result<bool, RuntimeError> {
        let value = match op {
            Op::Fail(message) => return fail(message.clone(), span),
            Op::Float(x) => Value::Float(*x),
            Op::Text(text) => Value::Str(text.clone()),
            Op::Template(parts) => {
                let m = self.machine();
                let mut text = String::new();
                let mut next = at;
                for part in parts {
                    match part {
                        Part::Text(t) => text.push_str(t),
                        Part::Value => {
                            text.push_str(&m.take(next).to_string());
                            next += 1;
                        }
                    }
                }
                Value::Str(text)
            }
            Op::Load(name) => {
                let found = self
                    .machine()
                    .scopes
                    .last()
                    .and_then(|s| s.borrow().get(name));
                match found {
                    Some(value) => value,
                    None if name == "None" => Value::none(),
                    None => return fail(format!("variable `{name}` not defined"), span),
                }
            }
            Op::Path(segments) => {
                if let [ty, variant] = segments.as_slice() {
                    if self
                        .nullary_variants
                        .contains(&(ty.clone(), variant.clone()))
                    {
                        self.machine().put(
                            at,
                            Value::Enum {
                                ty: ty.clone(),
                                variant: variant.clone(),
                                payload: vec![],
                            },
                        );
                        return Ok(false);
                    }
                }
                match crate::intrinsics::path_value(segments) {
                    Some(value) => value,
                    None => {
                        return fail(
                            format!("path `{}` not supported as a value", segments.join("::")),
                            span,
                        )
                    }
                }
            }
            Op::Unary(op) => {
                let value = self.machine().take(at);
                self.eval_unary(*op, value, span)?
            }
            Op::Binary(op) => {
                let m = self.machine();
                let (l, r) = (m.take(at), m.take(at + 1));
                self.eval_binary(*op, l, r, span)?
            }
            Op::Test(kind) => {
                let value = self.machine().take(at);
                return test(*kind, &value, span);
            }
            Op::Coalesce => {
                let m = self.machine();
                let value = match m.take(at) {
                    Value::Enum {
                        variant, payload, ..
                    } if matches!(variant.as_str(), "Some" | "Ok") => inner(&payload),
                    Value::Enum { variant, .. } if matches!(variant.as_str(), "None" | "Err") => {
                        return Ok(false)
                    }
                    Value::Unit => return Ok(false),
                    other => other,
                };
                m.put(at, value);
                return Ok(true);
            }
            Op::Assign(name, op) => {
                let m = self.machine();
                let (value, env) = (m.take(at), m.scope());
                self.assign_name(name, *op, value, &env, span)?
            }
            Op::AssignField(field, op, place) => {
                let m = self.machine();
                let (value, recv) = (m.take(at), m.take(at + 1));
                self.assign_field(recv, field, *op, value, *place, span)?
            }
            Op::AssignIndex(op, place) => {
                let m = self.machine();
                let (value, recv, index) = (m.take(at), m.take(at + 1), m.take(at + 2));
                self.assign_index(recv, index, *op, value, *place, span)?
            }
            Op::Destructure(targets) => {
                let m = self.machine();
                let (value, env) = (m.take(at), m.scope());
                destructure(targets, value, &env, span)?;
                Value::Unit
            }
            Op::Array(count) => {
                Value::Vec(Rc::new(RefCell::new(self.machine().take_all(at, *count))))
            }
            Op::Tuple(count) => Value::Tuple(self.machine().take_all(at, *count)),
            Op::Index => {
                let m = self.machine();
                let (base, index) = (m.take(at), m.take(at + 1));
                match index {
                    Value::Str(key) => self.index_str(base, &key, span)?,
                    other => self.index_value(base, other, span)?,
                }
            }
            Op::SliceCheck => {
                let base = self.machine().peek(at);
                if !matches!(base, Value::Vec(_)) {
                    return fail(format!("cannot slice {}", base.type_name()), span);
                }
                return Ok(false);
            }
            Op::SliceBound(start) => match self.machine().peek(at) {
                Value::Int(n) if n >= 0 => return Ok(false),
                other => {
                    let side = if *start { "start" } else { "end" };
                    return fail(
                        format!(
                            "slice {side} must be a non-negative int, got {}",
                            other.type_name()
                        ),
                        span,
                    );
                }
            },
            Op::Slice(inclusive) => {
                let m = self.machine();
                let (Value::Vec(items), Value::Int(start), Value::Int(end)) =
                    (m.take(at), m.take(at + 1), m.take(at + 2))
                else {
                    return fail("invalid slice", span);
                };
                let (start, mut end) = (start as usize, end as usize);
                if *inclusive {
                    end = end.saturating_add(1);
                }
                let items = items.borrow();
                if start > end || end > items.len() {
                    return fail(
                        format!(
                            "slice {start}..{end} is out of bounds for length {}",
                            items.len()
                        ),
                        span,
                    );
                }
                Value::Vec(Rc::new(RefCell::new(items[start..end].to_vec())))
            }
            Op::Member(field, optional) => {
                let base = self.machine().take(at);
                self.member_value(base, field, *optional, span)?
            }
            Op::MutableField(field, optional, place) => {
                let recv = self.machine().take(at);
                if matches!(&recv, Value::Struct { name, .. } if self.invariant_types.contains_key(name))
                {
                    return fail("mutable field references are not supported on invariant types; use a checked setter", span);
                }
                self.member_value(recv, field, *optional, *place)?
            }
            Op::CheckRecord(name, fields, spread) => {
                let fields: Vec<_> = fields.iter().map(|f| (f.clone(), placeholder())).collect();
                self.check_record(name, &fields, *spread, span)?;
                return Ok(false);
            }
            Op::Record(name, fields, spread) => {
                let values = self.machine().take_all(at, fields.len() as u32);
                let pairs = fields.iter().cloned().zip(values);
                if name == "json" {
                    use crate::stdlib_ext::{json_to_value, value_to_json};
                    Value::Struct {
                        name: "object".into(),
                        fields: Rc::new(RefCell::new(
                            pairs
                                .map(|(k, v)| (k, json_to_value(&value_to_json(&v))))
                                .collect(),
                        )),
                    }
                } else {
                    self.make_record(name, pairs.collect(), *spread, span)?
                }
            }
            Op::Cast(ty) => {
                let value = self.machine().take(at);
                self.cast(value, ty, span)?
            }
            Op::Arm(pattern) => {
                let m = self.machine();
                let (value, scope) = (m.peek(at), Env::child(&m.scope()));
                if !self.match_pattern(pattern, &value, &scope) {
                    return Ok(false);
                }
                self.machine().scopes.push(scope);
                return Ok(true);
            }
            Op::Matches(pattern) => {
                let m = self.machine();
                let (value, scope) = (m.take(at), m.scope());
                return Ok(self.match_pattern(pattern, &value, &scope));
            }
            Op::Closure(params, code) => Value::Closure(Rc::new(ClosureData {
                params: params.clone(),
                body: placeholder(),
                env: self.machine().scope(),
                code: Some(*code as usize),
            })),
            Op::Try => match self.machine().take(at) {
                Value::Enum {
                    variant, payload, ..
                } if matches!(variant.as_str(), "Ok" | "Some") => inner(&payload),
                Value::Enum { variant, .. } => return fail(format!("`?` em `{variant}`"), span),
                other => other,
            },
            Op::LetTry(inside) => {
                let returns = self.returns_result;
                let m = self.machine();
                match m.take(at) {
                    Value::Enum {
                        ty,
                        variant,
                        payload,
                    } if returns && ty == "Result" && variant == "Err" => {
                        m.result = Value::Enum {
                            ty,
                            variant,
                            payload,
                        };
                        return Ok(true);
                    }
                    Value::Enum {
                        variant, payload, ..
                    } if matches!(variant.as_str(), "Ok" | "Some") => inner(&payload),
                    Value::Enum { variant, .. } if returns => {
                        return fail(format!("question mark on {variant}"), *inside)
                    }
                    Value::Enum { variant, .. } => {
                        return fail(format!("`?` em `{variant}`"), span)
                    }
                    other => other,
                }
            }
            Op::Debug(site, shown) => {
                if *shown {
                    let value = self.machine().peek(at);
                    self.emit_err(
                        &format!("{site} {} = {}", value.type_name(), value.debug_view()),
                        true,
                    );
                } else {
                    self.emit_err(site, true);
                }
                return Ok(false);
            }
            Op::Gateway(name, count) => {
                let Some(op) = crate::native_ir::service::Op::named(name) else {
                    return fail("invalid gateway operation", span);
                };
                let mut words = [0i64; 5];
                let mut bad = false;
                for (i, value) in self.machine().take_all(at, *count).into_iter().enumerate() {
                    match value {
                        Value::Int(n) => {
                            if let Some(word) = words.get_mut(i) {
                                *word = n;
                            }
                        }
                        _ => bad = true,
                    }
                }
                self.gateway_call(op, &words, *count as usize, bad, span)?
            }
            Op::Call(name, count, places) => {
                let m = self.machine();
                let (args, env) = (m.take_all(at, *count), m.scope());
                self.call_named(name, args, span, || (&env, places.clone()))?
            }
            Op::Method(name, count, optional) => {
                let m = self.machine();
                let (recv, args) = (m.take(at), m.take_all(at + 1, *count));
                match (*optional, recv) {
                    (true, Value::Enum { variant, .. }) if variant == "None" => Value::none(),
                    (
                        true,
                        Value::Enum {
                            variant,
                            mut payload,
                            ..
                        },
                    ) if variant == "Some" => {
                        let inner = payload.pop().unwrap_or(Value::Unit);
                        crate::interp::chained(self.call_method(inner, name, args, span)?)
                    }
                    (_, recv) => self.call_method(recv, name, args, span)?,
                }
            }
            Op::ReadLine(count, target, stdin) => {
                let m = self.machine();
                let (recv, args, env) = (m.take(at), m.take_all(at + 1, *count), m.scope());
                if !*stdin && self.declares(&recv, "read_line") {
                    self.call_method(recv, "read_line", args, span)?
                } else {
                    let target: Vec<Expr> = target
                        .iter()
                        .map(|name| Expr::new(ExprKind::Ident(name.clone()), span))
                        .collect();
                    self.intrinsic_read_line(&target, &env)?
                }
            }
            Op::CallPath(segments, count) => {
                let args = self.machine().take_all(at, *count);
                self.call_path(segments, args, span)?
            }
            Op::Let(name, mutable, ty) => {
                let m = self.machine();
                let (value, env) = (m.take(at), m.scope());
                if let Some(ty) = ty {
                    if phantom_type(ty).is_some() && !type_matches(ty, &value) {
                        return fail(
                            format!("expected {}, got {}", type_label(ty), value.type_name()),
                            span,
                        );
                    }
                }
                let previous = if *mutable {
                    None
                } else {
                    env.borrow().get(name)
                };
                if let Some(previous) = previous {
                    check_phantom_assignment(&previous, &value, span)?;
                    env.borrow_mut().set(name, value);
                } else {
                    env.borrow_mut().define(name.clone(), value);
                }
                return Ok(false);
            }
            Op::Step(name, inc) => {
                let env = self.machine().scope();
                let current = env.borrow().get(name);
                let next = match current {
                    None => return fail(format!("variable `{name}` not defined"), span),
                    Some(Value::Int(n)) => {
                        let next = if *inc {
                            n.checked_add(1)
                        } else {
                            n.checked_sub(1)
                        };
                        match next {
                            Some(n) => Value::Int(n),
                            None => return fail("integer overflow", span),
                        }
                    }
                    Some(other) => {
                        return fail(
                            format!("++/-- requires int, got {}", other.type_name()),
                            span,
                        )
                    }
                };
                env.borrow_mut().set(name, next);
                return Ok(false);
            }
            Op::Range(inclusive) => {
                let m = self.machine();
                let (Value::Int(start), Value::Int(end)) = (m.take(at), m.take(at + 1)) else {
                    return fail("integer endpoints required in a for range", span);
                };
                m.items.insert(at, Items::Range(start, end, *inclusive));
                return Ok(false);
            }
            Op::Items => {
                let m = self.machine();
                match m.take(at) {
                    Value::Vec(items) => {
                        let list = items.borrow().clone().into_iter();
                        m.items.insert(at, Items::List(list));
                        return Ok(false);
                    }
                    value => {
                        return fail(
                            format!(
                                "for expects a vector or integer range, got {}",
                                value.type_name()
                            ),
                            span,
                        )
                    }
                }
            }
            Op::Next(name) => {
                let m = self.machine();
                let Some(value) = m.items.get_mut(&at).and_then(Items::next) else {
                    m.items.remove(&at);
                    return Ok(false);
                };
                let scope = Env::child(&m.scope());
                if let Some(name) = name {
                    scope.borrow_mut().define(name.clone(), value);
                }
                m.scopes.push(scope);
                return Ok(true);
            }
        };
        self.machine().put(at, value);
        Ok(false)
    }
}

fn load(image: Image) -> Result<Arc<Loaded>, String> {
    if !supported() {
        return Err("dynamic native code requires x86-64 on Windows or Linux".into());
    }
    let Image { code, meta, .. } = image;
    if meta.entries.is_empty()
        || meta
            .entries
            .iter()
            .any(|e| e.offset as usize >= code.len() || e.slots as usize >= SLOTS)
    {
        return Err("the compiled program is damaged".into());
    }
    let len = code.len().next_multiple_of(4096);
    let at = memory::map(&code, len).ok_or("cannot map executable memory")?;
    let program = Program {
        items: meta.items.clone(),
        errors: Vec::new(),
        source: String::new(),
    };
    Ok(Arc::new(Loaded {
        code: Code { at, len },
        meta,
        program,
    }))
}

fn execute(loaded: Arc<Loaded>, mut interp: Interpreter) -> Result<Value, RuntimeError> {
    for module in &loaded.meta.wasm {
        interp
            .register_wasm_bytes(&module.names, &module.bytes)
            .map_err(|e| RuntimeError::new(e, Span::default()))?;
    }
    if loaded
        .meta
        .functions
        .iter()
        .any(|(owner, name, _)| owner.is_none() && name == "__mikasa_dispatch")
    {
        let shared = Arc::clone(&loaded);
        interp.gateway.portable.register(Arc::new(move |session| {
            let mut worker = Interpreter::new();
            worker.gateway.portable = session;
            worker.compiled = Some(Machine::new(Arc::clone(&shared)));
            worker
                .run_program_inner(&shared.program)
                .map_err(|e| format!("{e:?}"))?;
            worker.gateway.portable.output()
        }));
    }
    interp.compiled = Some(Machine::new(Arc::clone(&loaded)));
    interp.run_program_inner(&loaded.program)
}

/// Runs a compiled program on this thread and returns what it printed.
pub fn capture(image: Image) -> Result<String, String> {
    let out = Rc::new(RefCell::new(String::new()));
    execute(load(image)?, Interpreter::with_output(Rc::clone(&out))).map_err(|e| e.message)?;
    let text = out.borrow().clone();
    Ok(text)
}

/// Runs a compiled program as the process and returns its exit status.
/// `timeout` in seconds ends the process; zero waits without limit.
pub fn run(image: Image, args: Vec<String>, timeout: u64) -> Result<i32, String> {
    let loaded = load(image)?;
    crate::script_args::set(args);
    let (send, done) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("mikasa".into())
        .stack_size(512 << 20)
        .spawn(move || {
            let result = execute(loaded, Interpreter::new()).map(|_| ());
            let _ = send.send(result);
        })
        .map_err(|e| format!("cannot start the program: {e}"))?;
    let result = if timeout == 0 {
        done.recv()
            .map_err(|_| "the program stopped unexpectedly")?
    } else {
        match done.recv_timeout(std::time::Duration::from_secs(timeout)) {
            Ok(result) => result,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                return Err("native program timed out".into())
            }
            Err(_) => return Err("the program stopped unexpectedly".into()),
        }
    };
    use std::io::Write;
    let _ = std::io::stdout().flush();
    match result {
        Ok(()) => Ok(0),
        Err(e) => {
            eprintln!(
                "mikasa: runtime error @ {}..{}: {}",
                e.span.start, e.span.end, e.message
            );
            Ok(1)
        }
    }
}

fn empty_block(span: Span) -> Block {
    Block {
        stmts: Vec::new(),
        tail: None,
        span,
    }
}

#[cfg(all(test, target_arch = "x86_64", any(windows, target_os = "linux")))]
mod tests;
