//! `@atomic` and `@sync`.

use super::libs::Builtin;
use super::*;
use std::any::Any;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;

fn arg(a: &[V], i: usize) -> V {
    *a.get(i)
        .unwrap_or_else(|| fail(format!("missing argument {}", i + 1)))
}
fn n(a: &[V], i: usize) -> i64 {
    want_int(arg(a, i))
}

static mut KEPT: Vec<V> = Vec::new();

#[allow(static_mut_refs)]
fn kept() -> &'static mut Vec<V> {
    unsafe { &mut KEPT }
}

pub fn roots(out: &mut Vec<V>) {
    out.extend_from_slice(kept());
    out.extend_from_slice(handlers());
}

type Handler = extern "system" fn(i64, i64, i64, i64, i64, i64) -> i64;

static mut HANDLERS: Vec<V> = Vec::new();

#[allow(static_mut_refs)]
fn handlers() -> &'static mut Vec<V> {
    unsafe { &mut HANDLERS }
}

extern "system" fn handler<const N: usize>(a: i64, b: i64, c: i64, d: i64, e: i64, f: i64) -> i64 {
    enter_foreign(|| {
        let target = handlers()[N];
        let args = [int(a), int(b), int(c), int(d), int(e), int(f)];
        let out = call(target, &args);
        as_int(out).unwrap_or(0)
    })
}

macro_rules! handlers {
    ($($n:literal)*) => { [$(handler::<$n> as Handler),*] };
}

static ENTRIES: [Handler; 32] = handlers!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31);

/// The address of a C function that runs `f` with its first six arguments.
fn callback(f: V) -> V {
    let all = handlers();
    if all.len() == ENTRIES.len() {
        fail("sync::callback: at most 32 callbacks");
    }
    all.push(f);
    int(ENTRIES[all.len() - 1] as usize as i64)
}

macro_rules! native_impl {
    ($t:ty, $k:literal) => {
        fn kind(&self) -> &'static str {
            $k
        }
        fn as_any(&mut self) -> &mut dyn Any {
            self
        }
    };
}

fn pause() {
    waiting(|| std::thread::sleep(Duration::from_micros(200)));
}

pub fn lookup(name: &str) -> Option<Builtin> {
    Some(match name {
        "atomic::AtomicInt::new"
        | "atomic::AtomicI64::new"
        | "atomic::AtomicUInt::new"
        | "atomic::AtomicU64::new"
        | "atomic::AtomicI32::new"
        | "atomic::AtomicU32::new"
        | "atomic::AtomicIsize::new"
        | "atomic::AtomicUsize::new"
        | "atomic::AtomicI8::new"
        | "atomic::AtomicU8::new"
        | "atomic::AtomicI16::new"
        | "atomic::AtomicU16::new"
        | "atomic::AtomicPtr::new" => |a| {
            native(Counter(AtomicI64::new(
                a.first().map_or(0, |v| want_int(*v)),
            )))
        },
        "atomic::AtomicBool::new" => {
            |a| native(Flag(AtomicBool::new(a.first().is_some_and(|v| truth(*v)))))
        }
        "atomic::fence" | "atomic::compiler_fence" => |_| {
            std::sync::atomic::fence(SeqCst);
            NULL
        },
        "sync::spawn" | "sync::thread::spawn" => |a| spawn(arg(a, 0), None),
        "sync::spawn_with" | "sync::spawn_arc" => |a| spawn(arg(a, 1), Some(arg(a, 0))),
        "sync::callback" => |a| callback(arg(a, 0)),
        "sync::join" => |a| {
            let h = arg(a, 0);
            match native_of::<Join>(h) {
                Some(j) => j.call("join", &[]).unwrap_or(NULL),
                None => fail(format!("join expects a JoinHandle, got {}", kind(h))),
            }
        },
        "sync::kind_of" => |a| string(kind(arg(a, 0))),
        "sync::yield_now" | "sync::thread::yield_now" => |_| {
            waiting(std::thread::yield_now);
            NULL
        },
        "sync::thread::sleep" => |a| {
            let ns = nanos(arg(a, 0));
            waiting(|| std::thread::sleep(Duration::from_nanos(ns)));
            NULL
        },
        "sync::current_thread_id" => |_| int(TID.with(|t| *t) as i64),
        "sync::current" | "sync::thread::current" => |_| native(Thread(TID.with(|t| *t))),
        "sync::Arc::new" => |a| arg(a, 0),
        "sync::Arc::downgrade" => |a| native(Weak(arg(a, 0))),
        "sync::Weak::new" => |_| native(Weak(NULL)),
        "sync::Barrier::new" => |a| {
            native(Barrier {
                parties: n(a, 0),
                arrived: 0,
                round: Arc::new(AtomicU64::new(0)),
            })
        },
        "sync::Condvar::new" => |_| {
            native(Condvar {
                waiters: VecDeque::new(),
                woken: Vec::new(),
                next: 0,
            })
        },
        "sync::Once::new" => |_| native(Once(None)),
        "sync::Mutex::new" => |a| {
            native(Lock {
                value: arg(a, 0),
                held: Arc::new(AtomicBool::new(false)),
            })
        },
        "sync::RwLock::new" => |a| {
            native(Lock {
                value: arg(a, 0),
                held: Arc::new(AtomicBool::new(false)),
            })
        },
        "sync::OnceLock::new" => |_| native(Once(None)),
        "sync::channel" | "sync::mpsc::channel" => |_| channel(usize::MAX),
        "sync::sync_channel" | "sync::mpsc::sync_channel" => {
            |a| channel(want_usize(arg(a, 0)).max(1))
        }
        _ => return bank::lookup(name),
    })
}

struct Thread(u64);
impl Native for Thread {
    native_impl!(Thread, "Thread");
    fn call(&mut self, m: &str, _: &[V]) -> Option<V> {
        (m == "id").then(|| int(self.0 as i64))
    }
}

struct Weak(V);
impl Native for Weak {
    native_impl!(Weak, "Weak");
    fn roots(&self, out: &mut Vec<V>) {
        out.push(self.0);
    }
    fn call(&mut self, m: &str, _: &[V]) -> Option<V> {
        (m == "upgrade").then_some(self.0)
    }
}

struct Barrier {
    parties: i64,
    arrived: i64,
    // Shared: waiters watch it while others call into this same barrier.
    round: Arc<AtomicU64>,
}
impl Native for Barrier {
    native_impl!(Barrier, "Barrier");
    fn call(&mut self, m: &str, _: &[V]) -> Option<V> {
        if m != "wait" {
            return None;
        }
        self.arrived += 1;
        if self.arrived >= self.parties {
            self.arrived = 0;
            self.round.fetch_add(1, SeqCst);
            return Some(native(Leader(true)));
        }
        let shared = self.round.clone();
        let round = shared.load(SeqCst);
        while shared.load(SeqCst) == round {
            pause();
        }
        Some(native(Leader(false)))
    }
}
struct Leader(bool);
impl Native for Leader {
    native_impl!(Leader, "BarrierWaitResult");
    fn call(&mut self, m: &str, _: &[V]) -> Option<V> {
        (m == "is_leader").then(|| boolean(self.0))
    }
}

struct Condvar {
    waiters: VecDeque<u64>,
    woken: Vec<u64>,
    next: u64,
}
impl Native for Condvar {
    native_impl!(Condvar, "Condvar");
    fn call(&mut self, m: &str, a: &[V]) -> Option<V> {
        Some(match m {
            "notify_one" => {
                if let Some(t) = self.waiters.pop_front() {
                    self.woken.push(t);
                }
                NULL
            }
            "notify_all" => {
                self.woken.extend(self.waiters.drain(..));
                NULL
            }
            "wait" | "wait_timeout" => {
                let g = arg(a, 0);
                let Some(guard) = native_of::<Guard>(g) else {
                    fail("Condvar::wait expects a MutexGuard")
                };
                let Some(h) = guard.held.take() else {
                    fail("guard was already released")
                };
                let limit = (m == "wait_timeout").then(|| Duration::from_nanos(nanos(arg(a, 1))));
                self.next += 1;
                let t = self.next;
                self.waiters.push_back(t);
                h.store(false, SeqCst);
                let start = std::time::Instant::now();
                let mut timed_out = false;
                while !self.woken.contains(&t) {
                    if limit.is_some_and(|l| start.elapsed() >= l) {
                        timed_out = true;
                        self.waiters.retain(|x| *x != t);
                        break;
                    }
                    pause();
                }
                self.woken.retain(|x| *x != t);
                while h.swap(true, SeqCst) {
                    pause();
                }
                native_of::<Guard>(g).unwrap().held = Some(h);
                if limit.is_some() {
                    tuple(vec![g, native(TimedOut(timed_out))])
                } else {
                    g
                }
            }
            _ => return None,
        })
    }
}
struct TimedOut(bool);
impl Native for TimedOut {
    native_impl!(TimedOut, "WaitTimeoutResult");
    fn call(&mut self, m: &str, _: &[V]) -> Option<V> {
        (m == "timed_out").then(|| boolean(self.0))
    }
}

fn nanos(v: V) -> u64 {
    if is_ptr(v) {
        if let Obj::Record(_, xs) = obj(v) {
            return xs.first().and_then(|x| as_int(*x)).unwrap_or(0).max(0) as u64;
        }
    }
    want_int(v).max(0) as u64 * 1_000_000
}

struct Join {
    done: Arc<AtomicBool>,
    result: Arc<AtomicU64>,
}
impl Native for Join {
    native_impl!(Join, "JoinHandle");
    fn roots(&self, out: &mut Vec<V>) {
        out.push(self.result.load(SeqCst));
    }
    fn call(&mut self, m: &str, _: &[V]) -> Option<V> {
        Some(match m {
            "is_finished" => boolean(self.done.load(SeqCst)),
            "join" => {
                let d = self.done.clone();
                waiting(|| {
                    while !d.load(SeqCst) {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                });
                self.result.load(SeqCst)
            }
            _ => return None,
        })
    }
}

fn spawn(f: V, input: Option<V>) -> V {
    let done = Arc::new(AtomicBool::new(false));
    let result = Arc::new(AtomicU64::new(NULL));
    let t = native(Join {
        done: done.clone(),
        result: result.clone(),
    });
    let held: Vec<V> = [f, t].into_iter().chain(input).collect();
    kept().extend_from_slice(&held);
    std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(move || {
            acquire();
            enter_thread();
            let r = match input {
                Some(x) => call(f, &[x]),
                None => call(f, &[]),
            };
            result.store(r, SeqCst);
            done.store(true, SeqCst);
            let k = kept();
            for x in held {
                if let Some(i) = k.iter().position(|y| *y == x) {
                    k.remove(i);
                }
            }
            release();
        })
        .expect("thread");
    t
}

struct Flag(AtomicBool);
impl Native for Flag {
    native_impl!(Flag, "AtomicBool");
    fn call(&mut self, m: &str, a: &[V]) -> Option<V> {
        let x = || truth(arg(a, 0));
        Some(match m {
            "load" | "into_inner" => boolean(self.0.load(SeqCst)),
            "store" => {
                self.0.store(x(), SeqCst);
                NULL
            }
            "swap" => boolean(self.0.swap(x(), SeqCst)),
            "fetch_and" => boolean(self.0.fetch_and(x(), SeqCst)),
            "fetch_or" => boolean(self.0.fetch_or(x(), SeqCst)),
            "fetch_xor" => boolean(self.0.fetch_xor(x(), SeqCst)),
            "fetch_nand" => boolean(self.0.fetch_nand(x(), SeqCst)),
            "compare_exchange" | "compare_exchange_weak" => {
                match self
                    .0
                    .compare_exchange(x(), truth(arg(a, 1)), SeqCst, SeqCst)
                {
                    Ok(v) => boolean(v),
                    Err(v) => err(boolean(v)),
                }
            }
            _ => return None,
        })
    }
}

struct Counter(AtomicI64);
impl Native for Counter {
    native_impl!(Counter, "AtomicInt");
    fn call(&mut self, m: &str, a: &[V]) -> Option<V> {
        let c = &self.0;
        Some(match m {
            "load" | "into_inner" => int(c.load(SeqCst)),
            "store" => {
                c.store(n(a, 0), SeqCst);
                NULL
            }
            "swap" => int(c.swap(n(a, 0), SeqCst)),
            "fetch_add" => int(c.fetch_add(n(a, 0), SeqCst)),
            "fetch_sub" => int(c.fetch_sub(n(a, 0), SeqCst)),
            "fetch_and" => int(c.fetch_and(n(a, 0), SeqCst)),
            "fetch_or" => int(c.fetch_or(n(a, 0), SeqCst)),
            "fetch_xor" => int(c.fetch_xor(n(a, 0), SeqCst)),
            "fetch_nand" => int(c.fetch_nand(n(a, 0), SeqCst)),
            "fetch_max" => int(c.fetch_max(n(a, 0), SeqCst)),
            "fetch_min" => int(c.fetch_min(n(a, 0), SeqCst)),
            "compare_exchange" | "compare_exchange_weak" => {
                match c.compare_exchange(n(a, 0), n(a, 1), SeqCst, SeqCst) {
                    Ok(v) => int(v),
                    Err(v) => err(int(v)),
                }
            }
            _ => return None,
        })
    }
}

struct Lock {
    value: V,
    held: Arc<AtomicBool>,
}
impl Native for Lock {
    native_impl!(Lock, "Mutex");
    fn roots(&self, out: &mut Vec<V>) {
        out.push(self.value);
    }
    fn call(&mut self, m: &str, a: &[V]) -> Option<V> {
        Some(match m {
            "lock" | "read" | "write" => {
                let h = self.held.clone();
                while h.swap(true, SeqCst) {
                    pause();
                }
                native(Guard {
                    owner: a[0],
                    held: Some(h),
                })
            }
            "try_lock" | "try_read" | "try_write" => {
                if self.held.swap(true, SeqCst) {
                    err_str("WouldBlock")
                } else {
                    native(Guard {
                        owner: a[0],
                        held: Some(self.held.clone()),
                    })
                }
            }
            "into_inner" | "get_mut" => self.value,
            _ => return None,
        })
    }
}

struct Guard {
    owner: V,
    held: Option<Arc<AtomicBool>>,
}
impl Native for Guard {
    native_impl!(Guard, "MutexGuard");
    fn roots(&self, out: &mut Vec<V>) {
        out.push(self.owner);
    }
    fn call(&mut self, m: &str, a: &[V]) -> Option<V> {
        match m {
            "get" => Some(deref(self.owner)),
            "set" => {
                set_deref(self.owner, arg(a, 0));
                Some(NULL)
            }
            _ => None,
        }
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(h) = self.held.take() {
            h.store(false, SeqCst);
        }
    }
}

pub(super) fn native_of<'a, T: 'static>(v: V) -> Option<&'a mut T> {
    if !is_ptr(v) {
        return None;
    }
    match obj(v) {
        Obj::Native(x) => x.as_any().downcast_mut::<T>(),
        _ => None,
    }
}

/// The value a guard stands for, or `v` itself.
pub fn inner(v: V) -> V {
    match native_of::<Guard>(v) {
        Some(g) => deref(g.owner),
        None => v,
    }
}

pub fn is_lock_guard(v: V) -> bool {
    native_of::<Guard>(v).is_some()
}

pub fn is_guard(v: V) -> bool {
    native_of::<Guard>(v).is_some() || native_of::<bank::Held>(v).is_some()
}

pub fn deref(v: V) -> V {
    if let Some(g) = native_of::<Guard>(v) {
        return deref(g.owner);
    }
    match native_of::<Lock>(v) {
        Some(l) => l.value,
        None => v,
    }
}

pub fn set_deref(v: V, x: V) {
    let owner = match native_of::<Guard>(v) {
        Some(g) => g.owner,
        None => v,
    };
    match native_of::<Lock>(owner) {
        Some(l) => l.value = x,
        None => fail(format!("cannot assign through {}", kind(v))),
    }
}

pub fn release_guard(v: V) {
    if let Some(h) = native_of::<bank::Held>(v) {
        h.release();
    } else if let Some(g) = native_of::<Guard>(v) {
        if let Some(h) = g.held.take() {
            h.store(false, SeqCst);
        }
    } else if let Some(e) = native_of::<End>(v) {
        let q = native_of::<Queue>(e.q).unwrap();
        if e.tx {
            q.senders = 0;
        } else {
            q.receivers = 0;
        }
    }
}

pub fn unlock(v: V) {
    if is_guard(v) {
        release_guard(v);
    }
}

pub fn is_lock(v: V) -> bool {
    native_of::<Lock>(v).is_some()
}

struct Once(Option<V>);
impl Native for Once {
    native_impl!(Once, "OnceLock");
    fn roots(&self, out: &mut Vec<V>) {
        out.extend(self.0);
    }
    fn call(&mut self, m: &str, a: &[V]) -> Option<V> {
        Some(match m {
            "set" => match self.0 {
                Some(_) => err(arg(a, 0)),
                None => {
                    self.0 = Some(arg(a, 0));
                    NULL
                }
            },
            "get" => opt(self.0),
            "is_completed" => boolean(self.0.is_some()),
            "call_once" => {
                if self.0.is_none() {
                    self.0 = Some(NULL);
                    call(arg(a, 0), &[]);
                }
                NULL
            }
            "get_or_init" => match self.0 {
                Some(v) => v,
                None => {
                    let v = call(arg(a, 0), &[]);
                    self.0 = Some(v);
                    v
                }
            },
            _ => return None,
        })
    }
}

fn channel(limit: usize) -> V {
    let q = native(Queue {
        items: VecDeque::new(),
        limit,
        senders: 1,
        receivers: 1,
    });
    tuple(vec![
        native(End { q, tx: true }),
        native(End { q, tx: false }),
    ])
}

struct Queue {
    items: VecDeque<V>,
    limit: usize,
    senders: usize,
    receivers: usize,
}
impl Native for Queue {
    native_impl!(Queue, "Channel");
    fn roots(&self, out: &mut Vec<V>) {
        out.extend(self.items.iter().copied());
    }
    fn call(&mut self, _: &str, _: &[V]) -> Option<V> {
        None
    }
}

struct End {
    q: V,
    tx: bool,
}
impl Native for End {
    native_impl!(End, "Sender");
    fn roots(&self, out: &mut Vec<V>) {
        out.push(self.q);
    }
    fn call(&mut self, m: &str, a: &[V]) -> Option<V> {
        let q = self.q;
        let queue = move || native_of::<Queue>(q).unwrap();
        Some(match (self.tx, m) {
            (true, "send") => {
                let v = arg(a, 0);
                while queue().items.len() >= queue().limit && queue().receivers > 0 {
                    pause();
                }
                if queue().receivers == 0 {
                    err(v)
                } else {
                    queue().items.push_back(v);
                    NULL
                }
            }
            (true, "try_send") => {
                let v = arg(a, 0);
                if queue().receivers == 0 || queue().items.len() >= queue().limit {
                    err(v)
                } else {
                    queue().items.push_back(v);
                    NULL
                }
            }
            (false, "try_recv") => match queue().items.pop_front() {
                Some(v) => v,
                None => err_str(if queue().senders == 0 {
                    "Disconnected"
                } else {
                    "Empty"
                }),
            },
            (false, "recv" | "recv_timeout") => {
                let limit = (m == "recv_timeout").then(|| Duration::from_nanos(nanos(arg(a, 0))));
                let start = std::time::Instant::now();
                loop {
                    if let Some(v) = queue().items.pop_front() {
                        break v;
                    }
                    if queue().senders == 0 {
                        break err_str("Disconnected");
                    }
                    if limit.is_some_and(|l| start.elapsed() >= l) {
                        break err_str("Timeout");
                    }
                    pause();
                }
            }
            _ => return None,
        })
    }
}
