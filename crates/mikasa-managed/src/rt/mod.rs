//! Runtime of the managed AOT profile.

pub mod bank;
pub(crate) mod guarded;
mod heap;
pub(crate) mod host;
mod invariant;
mod json;
mod libs;
pub(crate) mod memory;
mod methods;
#[cfg(feature = "crypto")]
mod pqc;
#[cfg(not(feature = "crypto"))]
#[path = "pqc_off.rs"]
mod pqc;
mod reflect;
mod sync;
mod uihost;

pub use libs::set_args;
pub use uihost::{glass as ui_glass, register_ui_host, UiHostTable};

enum Entry {
    Direct(libs::Builtin),
    Host(String, String),
}

use crate::abi::*;
use heap::*;
use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::sync::{Condvar, Mutex};

pub type Code = extern "C" fn(V, u64, *const V) -> V;

#[repr(C)]
pub struct Context {
    pub dispatch: extern "C" fn(u64, u64, u64, u64) -> V,
    pub globals: *mut V,
    pub consts: *const V,
    pub base: usize,
    /// Nonzero when a loop should call the safepoint.
    pub poll: *const u64,
    pub fast: [extern "C" fn(u64, u64, u64, u64) -> V; 80],
}

/// Set while a thread waits for the lock or the collector is due.
static POLL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn poll_on() {
    POLL.store(1, std::sync::atomic::Ordering::Relaxed);
}

pub struct Rt {
    pub meta: Meta,
    pub ctx: Box<Context>,
    pub globals: Vec<V>,
    pub consts: Vec<V>,
    pub names: HashMap<String, u32>,
    pub methods: Vec<HashMap<u32, u32>>,
    fields: Vec<HashMap<u32, usize>>,
    seen: Vec<(u64, usize)>,
    positions: Vec<Option<usize>>,
    builtins: Vec<Entry>,
    pub roots: Vec<V>,
    pub stacks: Vec<(u64, usize, usize)>,
    pub test_failed: usize,
    pub tests_run: usize,
    pub current_test: String,
}

struct Global(UnsafeCell<Option<Rt>>);
unsafe impl Sync for Global {}
static RT: Global = Global(UnsafeCell::new(None));

#[allow(clippy::mut_from_ref)]
pub fn rt() -> &'static mut Rt {
    unsafe { (*RT.0.get()).as_mut().expect("runtime") }
}

// ---- one managed thread at a time ----

struct Gil {
    state: Mutex<Turn>,
    free: Condvar,
}
struct Turn {
    held: bool,
    /// Interface threads waiting for the lock.
    urgent: usize,
    /// Until when the lock is kept for the interface thread in its tick, even while that
    /// thread is inside a short system call.
    kept: Option<std::time::Instant>,
}
static GIL: Gil = Gil {
    state: Mutex::new(Turn {
        held: false,
        urgent: 0,
        kept: None,
    }),
    free: Condvar::new(),
};

static WAITING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How long an interface tick goes ahead of other threads before sharing again.
const TICK_SLICE: std::time::Duration = std::time::Duration::from_millis(4);

impl Turn {
    fn kept_for(&self) -> Option<std::time::Duration> {
        self.kept
            .and_then(|end| end.checked_duration_since(std::time::Instant::now()))
            .filter(|left| !left.is_zero())
    }
}

pub fn acquire() {
    use std::sync::atomic::Ordering::Relaxed;
    HELD.with(|h| h.set(true));
    let mut turn = GIL.state.lock().unwrap();
    // Past its slice a tick shares like any other thread.
    let front = FRONT.with(|f| f.get()) && (!TICK.with(|t| t.get()) || turn.kept_for().is_some());
    if front {
        if turn.held {
            turn.urgent += 1;
            WAITING.fetch_add(1, Relaxed);
            poll_on();
            while turn.held {
                turn = GIL.free.wait(turn).unwrap();
            }
            turn.urgent -= 1;
            WAITING.fetch_sub(1, Relaxed);
        }
    } else {
        let mut counted = false;
        loop {
            let kept = turn.kept_for();
            if !turn.held && turn.urgent == 0 && kept.is_none() {
                break;
            }
            if let Some(left) = kept {
                // The tick is left alone for its slice; afterwards it is asked to share.
                turn = GIL.free.wait_timeout(turn, left).unwrap().0;
                continue;
            }
            if !counted {
                counted = true;
                WAITING.fetch_add(1, Relaxed);
            }
            if turn.held {
                poll_on();
            }
            turn = GIL.free.wait(turn).unwrap();
        }
        if counted {
            WAITING.fetch_sub(1, Relaxed);
        }
    }
    turn.held = true;
}

pub fn release() {
    HELD.with(|h| h.set(false));
    let mut turn = GIL.state.lock().unwrap();
    turn.held = false;
    if turn.urgent > 0 || turn.kept.is_some() {
        GIL.free.notify_all();
    } else {
        GIL.free.notify_one();
    }
}

/// Marks the calling thread as the one driving an interface, inside a tick or between ticks.
pub(crate) fn in_tick(on: bool) {
    FRONT.with(|f| f.set(true));
    TICK.with(|t| t.set(on));
    keep_for_tick(on);
}

fn keep_for_tick(on: bool) {
    let mut turn = GIL.state.lock().unwrap();
    turn.kept = on.then(|| std::time::Instant::now() + TICK_SLICE);
    if !on {
        GIL.free.notify_all();
    }
}

thread_local! {
    static TID: u64 = {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(1);
        N.fetch_add(1, Ordering::Relaxed)
    };
    static TOP: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The thread serves an interface and takes the lock ahead of the others.
    static FRONT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TICK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn enter_thread() {
    #[cfg(windows)]
    let top = unsafe {
        extern "system" {
            fn GetCurrentThreadStackLimits(low: *mut usize, high: *mut usize);
        }
        let (mut lo, mut hi) = (0, 0);
        GetCurrentThreadStackLimits(&mut lo, &mut hi);
        hi
    };
    #[cfg(target_os = "linux")]
    let top = unsafe {
        extern "C" {
            fn pthread_self() -> usize;
            fn pthread_getattr_np(thread: usize, attr: *mut [u64; 8]) -> i32;
            fn pthread_attr_getstack(
                attr: *const [u64; 8],
                low: *mut usize,
                size: *mut usize,
            ) -> i32;
            fn pthread_attr_destroy(attr: *mut [u64; 8]) -> i32;
        }
        let mut attr = [0u64; 8];
        let (mut low, mut size) = (0, 0);
        assert_eq!(
            pthread_getattr_np(pthread_self(), &mut attr),
            0,
            "stack bounds"
        );
        pthread_attr_getstack(&attr, &mut low, &mut size);
        pthread_attr_destroy(&mut attr);
        low + size
    };
    #[cfg(target_os = "macos")]
    let top = unsafe {
        extern "C" {
            fn pthread_self() -> usize;
            fn pthread_get_stackaddr_np(thread: usize) -> usize;
        }
        pthread_get_stackaddr_np(pthread_self())
    };
    TOP.with(|t| t.set(top));
}

/// The registers a call preserves. Compiled code may keep a value only in one of them, so
/// they are written to the stack before it is scanned.
#[inline(always)]
fn registers() -> [u64; 12] {
    let mut kept = [0u64; 12];
    #[cfg(target_arch = "x86_64")]
    // SAFETY: only stores to `kept`.
    unsafe {
        std::arch::asm!(
            "mov [{at}], rbx",
            "mov [{at} + 8], rbp",
            "mov [{at} + 16], rsi",
            "mov [{at} + 24], rdi",
            "mov [{at} + 32], r12",
            "mov [{at} + 40], r13",
            "mov [{at} + 48], r14",
            "mov [{at} + 56], r15",
            at = in(reg) kept.as_mut_ptr(),
            options(nostack, preserves_flags),
        );
    }
    #[cfg(target_arch = "aarch64")]
    // SAFETY: only stores to `kept`.
    unsafe {
        std::arch::asm!(
            "stp x19, x20, [{at}]",
            "stp x21, x22, [{at}, #16]",
            "stp x23, x24, [{at}, #32]",
            "stp x25, x26, [{at}, #48]",
            "stp x27, x28, [{at}, #64]",
            "str x29, [{at}, #80]",
            at = in(reg) kept.as_mut_ptr(),
            options(nostack, preserves_flags),
        );
    }
    kept
}

/// Runs blocking work while other managed threads go on.
pub fn blocking<T>(f: impl FnOnce() -> T) -> T {
    let kept = registers();
    let lo = std::hint::black_box(&kept).as_ptr() as usize;
    let id = TID.with(|t| *t);
    let top = TOP.with(|t| t.get());
    rt().stacks.push((id, lo, top));
    release();
    let out = f();
    acquire();
    let stacks = &mut rt().stacks;
    if let Some(i) = stacks.iter().rposition(|s| s.0 == id) {
        stacks.remove(i);
    }
    out
}

/// Waits for something another managed thread may bring about.
pub(crate) fn waiting<T>(f: impl FnOnce() -> T) -> T {
    if TICK.with(|t| t.get()) {
        keep_for_tick(false);
    }
    blocking(f)
}

#[inline(never)]
fn safepoint() {
    use std::sync::atomic::Ordering::Relaxed;
    POLL.store(0, Relaxed);
    if WAITING.load(Relaxed) > 0 {
        let (urgent, kept) = {
            let turn = GIL.state.lock().unwrap();
            (turn.urgent > 0, turn.kept_for().is_some())
        };
        let tick = TICK.with(|t| t.get());
        if tick && kept && !urgent {
            poll_on();
        } else if urgent && !FRONT.with(|f| f.get()) {
            // Taking the lock again waits until the interface has had it.
            blocking(|| ());
        } else {
            blocking(std::thread::yield_now);
        }
    }
    if WAITING.load(std::sync::atomic::Ordering::Relaxed) > 0 {
        poll_on();
    }
    if !heap::due() {
        return;
    }
    let kept = registers();
    let spill = std::hint::black_box(&kept);
    let r = rt();
    let mut roots = r.globals.clone();
    roots.extend_from_slice(&r.consts);
    roots.extend_from_slice(&r.roots);
    libs::roots(&mut roots);
    let mut stacks: Vec<(usize, usize)> = r.stacks.iter().map(|s| (s.1, s.2)).collect();
    let lo = spill.as_ptr() as usize;
    stacks.push((lo, TOP.with(|t| t.get())));
    heap::collect(roots, &stacks);
}

/// Keeps a value alive across calls into managed code.
pub struct Root(V);
impl Root {
    pub fn new(v: V) -> Root {
        let roots = &mut rt().roots;
        roots.push(v);
        Root(v)
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        // Other threads may have kept values above this one meanwhile.
        let roots = &mut rt().roots;
        if let Some(i) = roots.iter().rposition(|x| *x == self.0) {
            roots.remove(i);
        }
    }
}

/// Runs managed code for a caller outside it, such as a window procedure.
pub fn enter_foreign(f: impl FnOnce() -> i64) -> i64 {
    if HELD.with(|h| h.get()) {
        return f();
    }
    if TOP.with(|t| t.get()) == 0 {
        enter_thread();
    }
    // Callbacks answer windows and devices, which should not queue behind background work.
    FRONT.with(|f| f.set(true));
    acquire();
    let out = f();
    release();
    out
}

pub fn fail(msg: impl AsRef<str>) -> ! {
    let r = rt();
    if r.meta.tests {
        eprintln!("test \"{}\" failed: {}", r.current_test, msg.as_ref());
    } else {
        eprintln!("runtime error: {}", msg.as_ref());
    }
    std::process::exit(101)
}

// ---- values ----

pub fn int(i: i64) -> V {
    small(i).unwrap_or_else(|| alloc(Obj::Int(i)))
}
pub fn float(f: f64) -> V {
    alloc(Obj::Float(f))
}
pub fn string(s: impl Into<String>) -> V {
    alloc(Obj::Str(s.into()))
}
pub fn list(xs: Vec<V>) -> V {
    alloc(Obj::List(xs))
}
pub fn tuple(xs: Vec<V>) -> V {
    alloc(Obj::Tuple(xs))
}
/// `Ok(v)`: a box only when `v` is itself an `Ok` or an `Err`.
pub fn okay(v: V) -> V {
    if is_ptr(v) && matches!(obj(v), Obj::Err(_) | Obj::Okay(_)) {
        alloc(Obj::Okay(v))
    } else {
        v
    }
}
pub fn ok_value(v: V) -> V {
    match is_ptr(v).then(|| obj(v)) {
        Some(Obj::Okay(inner)) => *inner,
        _ => v,
    }
}
pub fn err(v: V) -> V {
    alloc(Obj::Err(v))
}
pub fn err_str(s: impl Into<String>) -> V {
    err(string(s))
}
pub fn opt(v: Option<V>) -> V {
    v.unwrap_or(NULL)
}
pub fn native(n: impl Native + 'static) -> V {
    alloc(Obj::Native(Box::new(n)))
}

pub fn as_int(v: V) -> Option<i64> {
    if is_small(v) {
        return Some(unsmall(v));
    }
    if is_ptr(v) {
        if let Obj::Int(i) = obj(v) {
            return Some(*i);
        }
    }
    None
}
pub fn as_float(v: V) -> Option<f64> {
    if let Some(i) = as_int(v) {
        return Some(i as f64);
    }
    if is_ptr(v) {
        if let Obj::Float(f) = obj(v) {
            return Some(*f);
        }
    }
    None
}
pub fn is_float(v: V) -> bool {
    is_ptr(v) && matches!(obj(v), Obj::Float(_))
}
pub fn as_str<'a>(v: V) -> Option<&'a str> {
    if is_ptr(v) {
        if let Obj::Str(s) = obj(v) {
            return Some(s.as_str());
        }
    }
    None
}
pub fn want_int(v: V) -> i64 {
    as_int(v)
        .or_else(|| as_float(v).map(|f| f as i64))
        .unwrap_or_else(|| fail(format!("expected int, got {}", kind(v))))
}
pub fn want_float(v: V) -> f64 {
    as_float(v).unwrap_or_else(|| fail(format!("expected number, got {}", kind(v))))
}
pub fn want_str<'a>(v: V) -> &'a str {
    as_str(v).unwrap_or_else(|| fail(format!("expected str, got {}", kind(v))))
}
pub fn want_usize(v: V) -> usize {
    let i = want_int(v);
    if i < 0 {
        fail(format!("negative index {i}"));
    }
    i as usize
}
pub fn items<'a>(v: V) -> Option<&'a mut Vec<V>> {
    if !is_ptr(v) {
        return None;
    }
    match obj(v) {
        Obj::List(xs) | Obj::Tuple(xs) => Some(xs),
        _ => None,
    }
}
pub fn want_items<'a>(v: V) -> &'a mut Vec<V> {
    items(v).unwrap_or_else(|| fail(format!("expected list, got {}", kind(v))))
}
pub fn map_of<'a>(v: V) -> Option<&'a mut Map> {
    if !is_ptr(v) {
        return None;
    }
    match obj(v) {
        Obj::Map(m) | Obj::Set(m) => Some(m),
        _ => None,
    }
}
pub fn is_err(v: V) -> bool {
    is_ptr(v) && matches!(obj(v), Obj::Err(_))
}
pub fn truth(v: V) -> bool {
    match v {
        TRUE => true,
        FALSE | NULL => false,
        _ => fail(format!("expected bool, got {}", kind(v))),
    }
}

pub fn kind(v: V) -> String {
    match v {
        NULL => "null".into(),
        TRUE | FALSE => "bool".into(),
        _ if is_small(v) => "int".into(),
        _ if !is_ptr(v) => "invalid".into(),
        _ => match obj(v) {
            Obj::Str(_) => "str".into(),
            Obj::Int(_) => "int".into(),
            Obj::Float(_) => "float".into(),
            Obj::List(_) => "list".into(),
            Obj::Tuple(_) => "tuple".into(),
            Obj::Map(_) => "map".into(),
            Obj::Set(_) => "set".into(),
            Obj::Record(c, _) => rt().meta.classes[*c as usize].name.clone(),
            Obj::Variant(i, _) => rt().meta.variants[*i as usize].owner.clone(),
            Obj::Closure(..) => "closure".into(),
            Obj::Cell(_) => "cell".into(),
            Obj::Err(_) => "error".into(),
            Obj::Okay(_) => "ok".into(),
            Obj::Bytes(_) => "bytes".into(),
            Obj::Iter(_) => "iterator".into(),
            Obj::Range(..) => "range".into(),
            Obj::Native(n) => n.kind().into(),
        },
    }
}

pub fn show(v: V) -> String {
    match v {
        NULL => return "null".into(),
        TRUE => return "true".into(),
        FALSE => return "false".into(),
        _ => {}
    }
    if let Some(i) = as_int(v) {
        return i.to_string();
    }
    if !is_ptr(v) {
        return "<invalid>".into();
    }
    match obj(v) {
        Obj::Str(s) => s.clone(),
        Obj::Float(f) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                format!("{f:.1}")
            } else {
                f.to_string()
            }
        }
        Obj::List(xs) => format!(
            "[{}]",
            xs.iter().map(|x| quote(*x)).collect::<Vec<_>>().join(", ")
        ),
        Obj::Tuple(xs) => format!(
            "({})",
            xs.iter().map(|x| quote(*x)).collect::<Vec<_>>().join(", ")
        ),
        Obj::Map(m) => format!(
            "{{{}}}",
            m.entries
                .iter()
                .map(|(k, x)| format!("{}: {}", quote(*k), quote(*x)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Obj::Set(m) => format!(
            "{{{}}}",
            m.entries
                .iter()
                .map(|(k, _)| quote(*k))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Obj::Record(c, xs) => {
            let info = &rt().meta.classes[*c as usize];
            let body = info
                .fields
                .iter()
                .zip(xs.iter())
                .map(|(n, x)| format!("{n}: {}", quote(*x)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{} {{ {body} }}", info.name)
        }
        Obj::Variant(i, xs) => {
            let info = &rt().meta.variants[*i as usize];
            if xs.is_empty() {
                info.name.clone()
            } else {
                format!(
                    "{}({})",
                    info.name,
                    xs.iter().map(|x| quote(*x)).collect::<Vec<_>>().join(", ")
                )
            }
        }
        Obj::Err(e) => format!("Err({})", quote(*e)),
        Obj::Okay(v) => format!("Ok({})", quote(*v)),
        Obj::Bytes(b) => format!("<{} bytes>", b.len()),
        Obj::Range(a, b) => format!("{a}..{b}"),
        _ => format!("<{}>", kind(v)),
    }
}

fn quote(v: V) -> String {
    match as_str(v) {
        Some(s) => format!("{s:?}"),
        None => show(v),
    }
}

pub fn equal(a: V, b: V) -> bool {
    if a == b {
        return true;
    }
    if let (Some(x), Some(y)) = (as_int(a), as_int(b)) {
        return x == y;
    }
    if is_float(a) || is_float(b) {
        return matches!((as_float(a), as_float(b)), (Some(x), Some(y)) if x == y);
    }
    if !is_ptr(a) || !is_ptr(b) {
        return false;
    }
    let all =
        |x: &Vec<V>, y: &Vec<V>| x.len() == y.len() && x.iter().zip(y).all(|(p, q)| equal(*p, *q));
    match (obj(a), obj(b)) {
        (Obj::Str(x), Obj::Str(y)) => x == y,
        (Obj::List(x), Obj::List(y)) | (Obj::Tuple(x), Obj::Tuple(y)) => all(x, y),
        (Obj::Record(c, x), Obj::Record(d, y)) | (Obj::Variant(c, x), Obj::Variant(d, y)) => {
            c == d && all(x, y)
        }
        (Obj::Map(x), Obj::Map(y)) | (Obj::Set(x), Obj::Set(y)) => {
            x.entries.len() == y.entries.len()
                && x.entries
                    .iter()
                    .all(|(k, v)| y.get(*k).is_some_and(|w| equal(*v, w)))
        }
        (Obj::Err(x), Obj::Err(y)) | (Obj::Okay(x), Obj::Okay(y)) => equal(*x, *y),
        (Obj::Bytes(x), Obj::Bytes(y)) => x == y,
        (Obj::Range(p, q), Obj::Range(r, s)) => p == r && q == s,
        _ => false,
    }
}

pub fn compare(a: V, b: V) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    if let (Some(x), Some(y)) = (as_int(a), as_int(b)) {
        return x.cmp(&y);
    }
    if let (Some(x), Some(y)) = (as_float(a), as_float(b)) {
        return x.partial_cmp(&y).unwrap_or(Equal);
    }
    if let (Some(x), Some(y)) = (as_str(a), as_str(b)) {
        return x.cmp(y);
    }
    if let (Some(x), Some(y)) = (items(a), items(b)) {
        for (p, q) in x.iter().zip(y.iter()) {
            let o = compare(*p, *q);
            if o != Equal {
                return o;
            }
        }
        return x.len().cmp(&y.len());
    }
    if matches!(a, TRUE | FALSE) && matches!(b, TRUE | FALSE) {
        return a.cmp(&b);
    }
    if a == NULL || b == NULL {
        return (a != NULL).cmp(&(b != NULL));
    }
    if is_ptr(a) && is_ptr(b) {
        // Records order by their fields, as a derived `Ord` does.
        if let (Obj::Variant(i, x), Obj::Variant(j, y)) | (Obj::Record(i, x), Obj::Record(j, y)) =
            (obj(a), obj(b))
        {
            return (*i).cmp(&*j).then_with(|| {
                x.iter()
                    .zip(y.iter())
                    .map(|(p, q)| compare(*p, *q))
                    .find(|o| *o != Equal)
                    .unwrap_or(Equal)
            });
        }
    }
    fail(format!("cannot compare {} and {}", kind(a), kind(b)))
}

pub fn clone_value(v: V) -> V {
    if !is_ptr(v) {
        return v;
    }
    match obj(v) {
        Obj::List(xs) => list(xs.clone()),
        Obj::Tuple(xs) => tuple(xs.clone()),
        Obj::Map(m) => alloc(Obj::Map(m.clone())),
        Obj::Set(m) => alloc(Obj::Set(m.clone())),
        Obj::Record(c, xs) => alloc(Obj::Record(*c, xs.clone())),
        Obj::Bytes(b) => alloc(Obj::Bytes(b.clone())),
        _ => v,
    }
}

pub fn call(f: V, args: &[V]) -> V {
    if is_ptr(f) {
        if let Obj::Closure(code, _) = obj(f) {
            let code = *code;
            let _keep = Root::new(f);
            let buf = args.to_vec();
            let _args = Root::new(list(buf.clone()));
            return invoke(code, f, &buf);
        }
    }
    fail(format!("{} is not callable", kind(f)))
}

pub fn code_at(offset: u32, env: V, args: &[V]) -> V {
    invoke(rt().ctx.base + offset as usize, env, args)
}

/// Calls generated code with r15 holding the runtime context.
pub fn invoke(code: usize, env: V, args: &[V]) -> V {
    let ctx = &*rt().ctx as *const Context as usize;
    enter_with(code, ctx, env, args.len() as u64, args.as_ptr() as usize)
}

pub fn default_of(d: Default) -> V {
    match d {
        Default::Null => NULL,
        Default::Int => int(0),
        Default::Float => float(0.0),
        Default::Bool => FALSE,
        Default::Str => string(""),
        Default::List => list(Vec::new()),
        Default::Map => alloc(Obj::Map(Map::default())),
        Default::Set => alloc(Obj::Set(Map::default())),
        Default::Bytes => alloc(Obj::Bytes(Vec::new())),
    }
}

fn args<'a>(p: u64, n: u64) -> &'a [V] {
    if n == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(p as *const V, n as usize) }
    }
}

fn int_shift(op: u64, x: i64, y: i64) -> i64 {
    let by = mikasa_syntax::expr::shift(y)
        .unwrap_or_else(|| fail("shift amount must be from 0 to 63"));
    if op == op::SHL {
        x << by
    } else {
        x >> by
    }
}

fn arith(op: u64, a: V, b: V) -> V {
    if let (Some(x), Some(y)) = (as_int(a), as_int(b)) {
        return int(match op {
            op::ADD => x
                .checked_add(y)
                .unwrap_or_else(|| fail("integer addition overflow")),
            op::SUB => x
                .checked_sub(y)
                .unwrap_or_else(|| fail("integer subtraction overflow")),
            op::MUL => x
                .checked_mul(y)
                .unwrap_or_else(|| fail("integer multiplication overflow")),
            op::DIV => {
                if y == 0 {
                    fail("division by zero")
                }
                x.wrapping_div(y)
            }
            op::REM => {
                if y == 0 {
                    fail("remainder by zero")
                }
                x.wrapping_rem(y)
            }
            op::BAND => x & y,
            op::BOR => x | y,
            op::BXOR => x ^ y,
            op::SHL | op::SHR => int_shift(op, x, y),
            _ => unreachable!(),
        });
    }
    if op == op::ADD {
        if as_str(a).is_some() || as_str(b).is_some() {
            return string(show(a) + &show(b));
        }
        if let (Some(x), Some(y)) = (items(a), items(b)) {
            let mut out = x.clone();
            out.extend_from_slice(y);
            return list(out);
        }
    }
    if matches!(a, TRUE | FALSE) && matches!(b, TRUE | FALSE) {
        let (x, y) = (a == TRUE, b == TRUE);
        match op {
            op::BAND => return boolean(x & y),
            op::BOR => return boolean(x | y),
            op::BXOR => return boolean(x ^ y),
            _ => {}
        }
    }
    let (Some(x), Some(y)) = (as_float(a), as_float(b)) else {
        fail(format!("invalid arithmetic on {} and {}", kind(a), kind(b)))
    };
    float(match op {
        op::ADD => x + y,
        op::SUB => x - y,
        op::MUL => x * y,
        op::DIV => x / y,
        op::REM => x % y,
        _ => fail("bitwise operator on float"),
    })
}

pub fn index(base: V, i: V) -> V {
    if is_small(i) && is_ptr(base) {
        if let Obj::List(xs) | Obj::Tuple(xs) = obj(base) {
            if let Some(v) = xs.get(unsmall(i) as usize) {
                return *v;
            }
        }
    }
    let base = sync::inner(base);
    if base == NULL {
        return NULL;
    }
    if is_ptr(i) {
        if let Obj::Range(a, b) = obj(i) {
            return slice(base, *a, *b);
        }
    }
    if let Some(xs) = items(base) {
        let n = want_usize(i);
        return *xs
            .get(n)
            .unwrap_or_else(|| fail(format!("index {n} out of bounds for length {}", xs.len())));
    }
    if let Some(m) = map_of(base) {
        return m.get(i).unwrap_or(NULL);
    }
    if is_ptr(base) {
        match obj(base) {
            Obj::Bytes(b) => {
                let n = want_usize(i);
                return int(*b.get(n).unwrap_or_else(|| fail("byte index out of bounds")) as i64);
            }
            Obj::Record(c, xs) => {
                let name = want_str(i);
                let info = &rt().meta.classes[*c as usize];
                return info
                    .fields
                    .iter()
                    .position(|f| f == name)
                    .map_or(NULL, |p| xs[p]);
            }
            Obj::Str(s) => {
                let n = want_usize(i);
                return int(*s
                    .as_bytes()
                    .get(n)
                    .unwrap_or_else(|| fail("str index out of bounds"))
                    as i64);
            }
            _ => {}
        }
    }
    fail(format!("cannot index {}", kind(base)))
}

fn set_index(base: V, i: V, v: V) {
    if is_small(i) && is_ptr(base) {
        if let Obj::List(xs) | Obj::Tuple(xs) = obj(base) {
            if let Some(slot) = xs.get_mut(unsmall(i) as usize) {
                *slot = v;
                return;
            }
        }
    }
    let base = sync::inner(base);
    if let Some(m) = map_of(base) {
        m.insert(i, v);
        return;
    }
    if let Some(xs) = items(base) {
        let n = want_usize(i);
        if n >= xs.len() {
            fail(format!("index {n} out of bounds for length {}", xs.len()));
        }
        xs[n] = v;
        return;
    }
    if is_ptr(base) {
        if let Obj::Bytes(b) = obj(base) {
            let n = want_usize(i);
            b[n] = want_int(v) as u8;
            return;
        }
    }
    fail(format!("cannot assign into {}", kind(base)))
}

fn length(base: V) -> i64 {
    if let Some(s) = as_str(base) {
        return s.len() as i64;
    }
    if let Some(xs) = items(base) {
        return xs.len() as i64;
    }
    if is_ptr(base) {
        if let Obj::Bytes(x) = obj(base) {
            return x.len() as i64;
        }
    }
    fail(format!("cannot slice {}", kind(base)))
}

pub fn slice(base: V, a: i64, b: i64) -> V {
    if a < 0 || b < a {
        fail(format!("invalid slice {a}..{b}"));
    }
    let (a, b) = (a as usize, b as usize);
    if let Some(s) = as_str(base) {
        return match s.get(a..b) {
            Some(p) => string(p),
            None => fail(format!("invalid str slice {a}..{b} of length {}", s.len())),
        };
    }
    if let Some(xs) = items(base) {
        return match xs.get(a..b) {
            Some(p) => list(p.to_vec()),
            None => fail(format!(
                "invalid list slice {a}..{b} of length {}",
                xs.len()
            )),
        };
    }
    if is_ptr(base) {
        if let Obj::Bytes(x) = obj(base) {
            return alloc(Obj::Bytes(x[a..b].to_vec()));
        }
    }
    fail(format!("cannot slice {}", kind(base)))
}

#[inline]
fn slot_of(r: &mut Rt, class: u32, name: u32) -> Option<usize> {
    let key = ((class as u64) << 32) | name as u64;
    let at = (class.wrapping_mul(31).wrapping_add(name) & 1023) as usize;
    let hit = r.seen[at];
    if hit.0 == key {
        return Some(hit.1);
    }
    let p = *r.fields[class as usize].get(&name)?;
    r.seen[at] = (key, p);
    Some(p)
}

pub fn field(base: V, name: u32) -> V {
    let r = rt();
    if is_ptr(base) {
        match obj(base) {
            Obj::Record(c, xs) => {
                if let Some(p) = slot_of(r, *c, name) {
                    return xs[p];
                }
            }
            Obj::Tuple(xs) | Obj::List(xs) => {
                if let Some(p) = r.positions[name as usize] {
                    return xs[p];
                }
            }
            _ => {}
        }
    }
    let base = sync::inner(base);
    let n = &r.meta.names[name as usize];
    if is_ptr(base) {
        match obj(base) {
            Obj::Record(c, xs) => {
                if let Some(p) = r.fields[*c as usize].get(&name) {
                    return xs[*p];
                }
            }
            Obj::Tuple(xs) | Obj::List(xs) => {
                if let Some(p) = r.positions[name as usize] {
                    return xs[p];
                }
            }
            Obj::Map(m) => return m.get_str(n).unwrap_or(NULL),
            _ => {}
        }
    }
    fail(format!("{} has no field {n}", kind(base)))
}

fn record_write(class: u32, values: &mut [V], at: usize, v: V) {
    let info = &rt().meta.classes[class as usize];
    if info.rules.is_empty() {
        values[at] = v;
    } else if !invariant::write(class, values, at, v) {
        fail(format!("type invariant failed for {}", info.name));
    }
}

fn set_field(base: V, name: u32, v: V) {
    let r = rt();
    if is_ptr(base) {
        if let Obj::Record(c, xs) = obj(base) {
            if let Some(p) = slot_of(r, *c, name) {
                return record_write(*c, xs, p, v);
            }
        }
    }
    let base = sync::inner(base);
    let n = &r.meta.names[name as usize];
    if is_ptr(base) {
        match obj(base) {
            Obj::Record(c, xs) => {
                if let Some(p) = r.fields[*c as usize].get(&name) {
                    return record_write(*c, xs, *p, v);
                }
            }
            Obj::Tuple(xs) | Obj::List(xs) => {
                if let Some(p) = r.positions[name as usize] {
                    xs[p] = v;
                    return;
                }
            }
            Obj::Map(m) => {
                m.insert(string(n.clone()), v);
                return;
            }
            _ => {}
        }
    }
    fail(format!("{} has no field {n}", kind(base)))
}

pub fn iterate(v: V) -> Vec<V> {
    let v = sync::inner(v);
    if !is_ptr(v) {
        fail(format!("cannot iterate {}", kind(v)));
    }
    match obj(v) {
        Obj::List(xs) | Obj::Tuple(xs) => xs.clone(),
        Obj::Map(m) => m.entries.iter().map(|(k, x)| tuple(vec![*k, *x])).collect(),
        Obj::Set(m) => m.entries.iter().map(|(k, _)| *k).collect(),
        Obj::Range(a, b) => (*a..*b).map(int).collect(),
        Obj::Str(s) => s.chars().map(|c| string(c.to_string())).collect(),
        Obj::Bytes(b) => b.iter().map(|x| int(*x as i64)).collect(),
        Obj::Iter(it) => it.items[it.at..].to_vec(),
        _ => fail(format!("cannot iterate {}", kind(v))),
    }
}

pub fn format(argv: &[V]) -> V {
    let f = want_str(argv[0]);
    let mut rest = argv[1..].iter();
    let mut out = String::new();
    let mut chars = f.char_indices().peekable();
    let mut next = 0usize;
    while let Some((i, c)) = chars.next() {
        match c {
            '{' => {
                if chars.peek().map(|p| p.1) == Some('{') {
                    chars.next();
                    out.push('{');
                    continue;
                }
                let Some(end) = f[i..].find('}') else {
                    out.push('{');
                    continue;
                };
                let spec = &f[i + 1..i + end];
                while chars.peek().is_some_and(|p| p.0 <= i + end) {
                    chars.next();
                }
                let (pos, spec) = spec.split_once(':').unwrap_or((spec, ""));
                let v = if pos.is_empty() {
                    next += 1;
                    rest.next().copied().unwrap_or(NULL)
                } else if let Ok(n) = pos.parse::<usize>() {
                    argv.get(n + 1).copied().unwrap_or(NULL)
                } else {
                    out.push_str(&f[i..=i + end]);
                    continue;
                };
                let _ = next;
                out.push_str(&formatted(v, spec));
            }
            '}' if chars.peek().map(|p| p.1) == Some('}') => {
                chars.next();
                out.push('}');
            }
            _ => out.push(c),
        }
    }
    string(out)
}

fn formatted(v: V, spec: &str) -> String {
    if spec.is_empty() {
        return show(v);
    }
    if spec == "?" || spec == "#?" {
        return quote(v);
    }
    let mut s = spec;
    let mut fill = ' ';
    let mut align = None;
    let cs: Vec<char> = s.chars().collect();
    if cs.len() > 1 && matches!(cs[1], '<' | '>' | '^') {
        fill = cs[0];
        align = Some(cs[1]);
        s = &s[cs[0].len_utf8() + 1..];
    } else if let Some(c) = cs.first().filter(|c| matches!(c, '<' | '>' | '^')) {
        align = Some(*c);
        s = &s[1..];
    }
    let plus = s.starts_with('+');
    if plus {
        s = &s[1..];
    }
    let alt = s.starts_with('#');
    if alt {
        s = &s[1..];
    }
    if s.starts_with('0') && align.is_none() {
        fill = '0';
        align = Some('>');
        s = &s[1..];
    }
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    let width: usize = digits.parse().unwrap_or(0);
    s = &s[digits.len()..];
    let mut prec = None;
    if let Some(r) = s.strip_prefix('.') {
        let d: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
        prec = d.parse::<usize>().ok();
        s = &r[d.len()..];
    }
    let mut body = match s {
        "x" => format!("{}{:x}", if alt { "0x" } else { "" }, want_int(v)),
        "X" => format!("{}{:X}", if alt { "0x" } else { "" }, want_int(v)),
        "b" => format!("{:b}", want_int(v)),
        "o" => format!("{:o}", want_int(v)),
        "e" => format!("{:e}", want_float(v)),
        "?" => quote(v),
        _ => match prec {
            Some(p) if as_str(v).is_some() => want_str(v).chars().take(p).collect(),
            Some(p) => format!("{:.*}", p, want_float(v)),
            None => show(v),
        },
    };
    if plus && as_float(v).is_some_and(|x| x >= 0.0) {
        body.insert(0, '+');
    }
    let n = body.chars().count();
    if n >= width {
        return body;
    }
    let pad = width - n;
    let rep = |k: usize| fill.to_string().repeat(k);
    match align.unwrap_or(if as_str(v).is_some() { '<' } else { '>' }) {
        '<' => body + &rep(pad),
        '^' => rep(pad / 2) + &body + &rep(pad - pad / 2),
        _ => rep(pad) + &body,
    }
}

extern "C" fn fast_index(_: u64, a: u64, b: u64, _: u64) -> V {
    index(a, b)
}
extern "C" fn fast_set_index(_: u64, a: u64, b: u64, c: u64) -> V {
    set_index(a, b, c);
    NULL
}
extern "C" fn fast_field(_: u64, a: u64, b: u64, _: u64) -> V {
    field(a, b as u32)
}
extern "C" fn fast_set_field(_: u64, a: u64, b: u64, c: u64) -> V {
    set_field(a, b as u32, c);
    NULL
}
extern "C" fn fast_arith(o: u64, a: u64, b: u64, _: u64) -> V {
    arith(o, a, b)
}
extern "C" fn fast_tuple(_: u64, a: u64, b: u64, _: u64) -> V {
    *want_items(a)
        .get(b as usize)
        .unwrap_or_else(|| fail("tuple index out of bounds"))
}

fn fast_table() -> [extern "C" fn(u64, u64, u64, u64) -> V; 80] {
    let mut t: [extern "C" fn(u64, u64, u64, u64) -> V; 80] = [dispatch; 80];
    for o in (op::ADD..=op::REM).chain(op::BAND..=op::SHR) {
        t[o as usize] = fast_arith;
    }
    t[op::INDEX as usize] = fast_index;
    t[op::SET_INDEX as usize] = fast_set_index;
    t[op::FIELD as usize] = fast_field;
    t[op::SET_FIELD as usize] = fast_set_field;
    t[op::TUPLE_GET as usize] = fast_tuple;
    t
}

extern "C" fn dispatch(o: u64, a: u64, b: u64, c: u64) -> V {
    use std::cmp::Ordering::*;
    match o {
        op::ADD..=op::REM | op::BAND..=op::SHR => arith(o, a, b),
        op::EQ => boolean(equal(a, b)),
        op::NE => boolean(!equal(a, b)),
        op::LT => boolean(compare(a, b) == Less),
        op::LE => boolean(compare(a, b) != Greater),
        op::GT => boolean(compare(a, b) == Greater),
        op::GE => boolean(compare(a, b) != Less),
        op::NEG => match as_int(a) {
            Some(i) => int(i.wrapping_neg()),
            None => float(-want_float(a)),
        },
        op::NOT => match as_int(a) {
            Some(i) => int(!i),
            None => boolean(!truth(a)),
        },
        op::TRUTH => truth(a) as u64,
        op::INDEX => index(a, b),
        op::SET_INDEX => {
            set_index(a, b, c);
            NULL
        }
        op::SLICE => {
            let end = if c == NULL { length(a) } else { want_int(c) };
            slice(a, want_int(b), end)
        }
        op::SLICE_INCL => slice(a, want_int(b), want_int(c) + 1),
        op::FIELD => field(a, b as u32),
        op::SET_FIELD => {
            set_field(a, b as u32, c);
            NULL
        }
        op::LIST => list(args(a, b).to_vec()),
        op::TUPLE => tuple(args(a, b).to_vec()),
        op::OBJECT => {
            let mut m = Map::default();
            for p in args(a, b).chunks(2) {
                m.insert(p[0], json::to_json(p[1]));
            }
            alloc(Obj::Map(m))
        }
        op::RECORD => {
            let info = &rt().meta.classes[a as usize];
            // A checked record starts empty: its rules apply once every field is in.
            let values = if info.rules.is_empty() {
                info.defaults.clone().into_iter().map(default_of).collect()
            } else {
                vec![NULL; info.fields.len()]
            };
            alloc(Obj::Record(a as u32, values))
        }
        op::VARIANT => alloc(Obj::Variant(a as u32, args(b, c).to_vec())),
        op::IS_VARIANT => {
            boolean(is_ptr(a) && matches!(obj(a), Obj::Variant(i, _) if *i as u64 == b))
        }
        op::PAYLOAD => match obj(a) {
            Obj::Variant(_, xs) => xs[b as usize],
            _ => fail("not a variant"),
        },
        op::CLOSURE => alloc(Obj::Closure(
            rt().ctx.base + a as usize,
            args(b, c).to_vec(),
        )),
        op::CELL => alloc(Obj::Cell(a)),
        op::CELL_GET => match obj(a) {
            Obj::Cell(v) => *v,
            _ => fail("not a cell"),
        },
        op::CELL_SET => {
            if let Obj::Cell(v) = obj(a) {
                *v = b;
            }
            NULL
        }
        op::CAPTURE => match obj(a) {
            Obj::Closure(_, xs) => xs[b as usize],
            _ => fail("not a closure"),
        },
        op::CALL => call(a, args(b, c)),
        op::METHOD => methods::call_method(a as u32, args(b, c)),
        op::BUILTIN => match &rt().builtins[a as usize] {
            Entry::Direct(f) => f(args(b, c)),
            Entry::Host(m, f) => host::call(m, f, args(b, c)),
        },
        op::DEREF => sync::deref(a),
        op::SET_DEREF => {
            sync::set_deref(a, b);
            NULL
        }
        op::RELEASE => {
            if a != b {
                sync::unlock(a);
            }
            NULL
        }
        op::DEFAULT => default_of(Default::from_code(a)),
        op::UNBOX => match b {
            kernel::FLOAT => want_float(a).to_bits(),
            kernel::BOOL => truth(a) as u64,
            _ => want_int(a) as u64,
        },
        op::BOX => match b {
            kernel::FLOAT => float(f64::from_bits(a)),
            kernel::BOOL => boolean(a != 0),
            _ => int(a as i64),
        },
        op::MATH => {
            let (x, y) = (f64::from_bits(b), f64::from_bits(c));
            match kernel::MATH.get(a as usize).copied().unwrap_or("") {
                "sin" => x.sin(),
                "cos" => x.cos(),
                "tan" => x.tan(),
                "asin" => x.asin(),
                "acos" => x.acos(),
                "atan" => x.atan(),
                "atan2" => x.atan2(y),
                "exp" => x.exp(),
                "ln" => x.ln(),
                "log2" => x.log2(),
                "log10" => x.log10(),
                "pow" => x.powf(y),
                "hypot" => x.hypot(y),
                "floor" => x.floor(),
                "ceil" => x.ceil(),
                "round" => x.round(),
                "trunc" => x.trunc(),
                "rem" => x % y,
                _ => fail("unknown kernel math function"),
            }
            .to_bits()
        }
        op::CONCAT => string(args(a, b).iter().map(|v| show(*v)).collect::<String>()),
        op::FORMAT => format(args(a, b)),
        op::ERR => err(a),
        op::OK => okay(a),
        op::OK_VALUE => ok_value(a),
        op::IS_ERR => boolean(is_err(a)),
        op::ERR_VALUE => match obj(a) {
            Obj::Err(e) => *e,
            _ => fail("not an error"),
        },
        op::ITER => {
            if is_ptr(a) {
                if let Obj::Range(x, y) = obj(a) {
                    return alloc(Obj::Iter(Iter {
                        items: Vec::new(),
                        at: 0,
                        range: Some((*x, *y)),
                    }));
                }
            }
            alloc(Obj::Iter(Iter {
                items: iterate(a),
                at: 0,
                range: None,
            }))
        }
        op::ITER_DONE => match obj(a) {
            Obj::Iter(it) => boolean(match it.range {
                Some((x, y)) => x >= y,
                None => it.at >= it.items.len(),
            }),
            _ => fail("not an iterator"),
        },
        op::ITER_NEXT => match obj(a) {
            Obj::Iter(it) => match &mut it.range {
                Some((x, _)) => {
                    *x += 1;
                    int(*x - 1)
                }
                None => {
                    it.at += 1;
                    it.items[it.at - 1]
                }
            },
            _ => fail("not an iterator"),
        },
        op::CAST_INT => match a {
            TRUE => int(1),
            FALSE => int(0),
            _ => match as_str(a) {
                Some(s) => int(s.chars().next().map_or(0, |c| c as i64)),
                None => int(want_int(a)),
            },
        },
        op::CAST_FLOAT => float(want_float(a)),
        op::FAIL => fail(show(a)),
        op::CONTRACT => fail(format!("contract failed: {}", show(a))),
        op::NO_MATCH => fail(format!("no match arm for {}", quote(a))),
        op::SAFEPOINT => {
            safepoint();
            NULL
        }
        op::IS_RECORD => {
            boolean(is_ptr(a) && matches!(obj(a), Obj::Record(c, _) if *c as u64 == b))
        }
        op::LEN_IS => boolean(items(a).is_some_and(|x| x.len() as u64 == b)),
        op::ARITY => fail(format!("{} expects {b} arguments, got {c}", show(a))),
        op::CLONE => clone_value(a),
        op::RANGE => alloc(Obj::Range(want_int(a), want_int(b))),
        op::RANGE_INCL => alloc(Obj::Range(want_int(a), want_int(b).saturating_add(1))),
        op::IS_NONE => boolean(a == NULL),
        op::TUPLE_GET => *want_items(a)
            .get(b as usize)
            .unwrap_or_else(|| fail("tuple index out of bounds")),
        op::TEST_BEGIN => {
            let r = rt();
            r.current_test = show(a);
            r.tests_run += 1;
            NULL
        }
        op::TEST_END => {
            println!("ok  {}", rt().current_test);
            NULL
        }
        _ => fail(format!("unknown runtime operation {o}")),
    }
}

#[cfg(windows)]
fn map_code(code: &[u8]) -> usize {
    extern "system" {
        fn VirtualAlloc(at: *mut u8, size: usize, kind: u32, protect: u32) -> *mut u8;
        fn VirtualProtect(at: *mut u8, size: usize, protect: u32, old: *mut u32) -> i32;
        fn FlushInstructionCache(p: isize, at: *const u8, size: usize) -> i32;
        fn GetCurrentProcess() -> isize;
    }
    unsafe {
        let p = VirtualAlloc(std::ptr::null_mut(), code.len().max(1), 0x3000, 0x04);
        assert!(!p.is_null(), "cannot map code");
        std::ptr::copy_nonoverlapping(code.as_ptr(), p, code.len());
        let mut old = 0;
        VirtualProtect(p, code.len().max(1), 0x20, &mut old);
        FlushInstructionCache(GetCurrentProcess(), p, code.len());
        p as usize
    }
}

#[cfg(not(windows))]
fn map_code(_: &[u8]) -> usize {
    panic!("the managed AOT profile runs on Windows x86-64")
}

/// Runs a compiled image. Returns the process exit code.
pub fn run(code: &[u8], meta: Meta) -> i32 {
    let code = code.to_vec();
    let worker = std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || start(&code, meta))
        .expect("thread");
    worker.join().unwrap_or(101)
}

fn start(code: &[u8], meta: Meta) -> i32 {
    start_at(map_code(code), meta)
}

/// Run the managed entry directly from a statically linked native image.
///
/// # Safety
/// The caller must provide a trusted executable image with matching offsets,
/// ABI and metadata. The image must remain loaded until process exit. Like
/// run(), this owns the runtime for the lifetime of the process.
pub unsafe fn run_linked(base: usize, meta: Meta) -> i32 {
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(move || start_at(base, meta))
        .expect("managed worker")
        .join()
        .unwrap_or(101)
}

fn start_at(base: usize, meta: Meta) -> i32 {
    acquire();
    enter_thread();
    let mut builtins = Vec::new();
    for name in &meta.builtins {
        if let Some(f) = libs::lookup(name) {
            builtins.push(Entry::Direct(f));
        } else if let Some((m, f)) = host::linked(name) {
            builtins.push(Entry::Host(m.into(), f.into()));
        } else {
            eprintln!("runtime has no {name}");
            return 101;
        }
    }
    let names: HashMap<String, u32> = meta
        .names
        .iter()
        .enumerate()
        .map(|(i, n)| (n.clone(), i as u32))
        .collect();
    let fields = meta
        .classes
        .iter()
        .map(|c| {
            let mut m = HashMap::new();
            for (i, f) in c.fields.iter().enumerate() {
                if let Some(id) = names.get(f) {
                    m.entry(*id).or_insert(i);
                }
            }
            m
        })
        .collect();
    let positions = meta.names.iter().map(|n| n.parse::<usize>().ok()).collect();
    let methods = meta
        .classes
        .iter()
        .map(|c| c.methods.iter().copied().collect())
        .collect();
    let mut globals = vec![UNINIT; meta.globals as usize];
    let mut consts: Vec<V> = meta
        .consts
        .iter()
        .map(|c| match c {
            Const::Str(s) => string(s.clone()),
            Const::Int(i) => int(*i),
            Const::Float(f) => float(*f),
            Const::Variant(i) => alloc(Obj::Variant(*i, Vec::new())),
            Const::Func(o) => alloc(Obj::Closure(base + *o as usize, Vec::new())),
        })
        .collect();
    let ctx = Box::new(Context {
        dispatch,
        globals: globals.as_mut_ptr(),
        consts: consts.as_mut_ptr(),
        base,
        poll: POLL.as_ptr(),
        fast: fast_table(),
    });
    let entry = meta.entry;
    let ctx_ptr = &*ctx as *const Context as usize;
    unsafe {
        *RT.0.get() = Some(Rt {
            meta,
            ctx,
            globals,
            consts,
            names,
            methods,
            fields,
            seen: vec![(u64::MAX, 0); 1024],
            positions,
            builtins,
            roots: Vec::new(),
            stacks: Vec::new(),
            test_failed: 0,
            tests_run: 0,
            current_test: String::new(),
        });
    }
    let slot = crate::CONTEXT_SLOT.load(std::sync::atomic::Ordering::SeqCst) as *mut usize;
    if !slot.is_null() {
        // SAFETY: the linked program passed the address of its own variable.
        unsafe { *slot = ctx_ptr };
    }
    let out = enter_with(base + entry as usize, ctx_ptr, 0, 0, 0);
    let r = rt();
    if r.meta.tests {
        println!("{} tests passed", r.tests_run - r.test_failed);
    }
    as_int(out).map_or(0, |i| i as i32)
}

/// Calls the entry with r15 holding the runtime context.
#[cfg(all(windows, target_arch = "x86_64"))]
fn enter_with(code: usize, ctx: usize, env: u64, argc: u64, argv: usize) -> V {
    let out: u64;
    unsafe {
        std::arch::asm!(
            "mov r15, {ctx}",
            "sub rsp, 32",
            "call r10",
            "add rsp, 32",
            ctx = in(reg) ctx,
            in("r10") code,
            in("rcx") env,
            in("rdx") argc,
            in("r8") argv,
            out("r15") _,
            lateout("rax") out,
            clobber_abi("C"),
        );
    }
    out
}

/// Only programs linked through LLVM run here, and they reach the context by its symbol.
#[cfg(not(all(windows, target_arch = "x86_64")))]
fn enter_with(code: usize, _: usize, env: u64, argc: u64, argv: usize) -> V {
    // SAFETY: `code` is the address of a function of the linked program, which takes these.
    let entry: extern "C" fn(u64, u64, usize) -> V = unsafe { std::mem::transmute(code) };
    entry(env, argc, argv)
}

pub fn known_builtin(name: &str) -> bool {
    libs::lookup(name).is_some() || host::split(name).is_some()
}

#[cfg(test)]
mod shift_tests {
    use crate::abi::op;

    fn try_shift(op: u64, x: i64, y: i64) -> Result<i64, &'static str> {
        let by = mikasa_syntax::expr::shift(y).ok_or("shift amount must be from 0 to 63")?;
        Ok(if op == op::SHL {
            x << by
        } else {
            x >> by
        })
    }

    #[test]
    fn shift_rejects_out_of_range_amounts() {
        for bad in [64, -1, 63_i64 + 1] {
            assert!(try_shift(op::SHL, 1, bad).is_err(), "bad={bad}");
        }
    }

    #[test]
    fn shift_matches_vm_for_valid_amounts() {
        assert_eq!(try_shift(op::SHL, 1, 10).unwrap(), 1024);
        assert_eq!(try_shift(op::SHR, -8, 2).unwrap(), -2);
    }
}
