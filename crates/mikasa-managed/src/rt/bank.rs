//! The named atomic bank and scalar sync slots of `@atomic` and `@sync`.

use super::libs::Builtin;
use super::*;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};

static BANK: [AtomicI64; 64] = [const { AtomicI64::new(0) }; 64];

fn arg(a: &[V], i: usize) -> V {
    *a.get(i)
        .unwrap_or_else(|| fail(format!("missing argument {}", i + 1)))
}
fn n(a: &[V], i: usize) -> i64 {
    want_int(arg(a, i))
}
fn cell(a: &[V]) -> &'static AtomicI64 {
    let i = n(a, 0);
    BANK.get(i as usize)
        .filter(|_| i >= 0)
        .unwrap_or_else(|| fail(format!("atomic index {i} is outside 0..=63")))
}
fn slot(a: &[V], i: usize) -> usize {
    let s = n(a, i);
    if !(0..16).contains(&s) {
        fail(format!("sync slot {s} is outside 0..=15"));
    }
    s as usize
}
fn me() -> u64 {
    TID.with(|t| *t)
}
fn wait() {
    blocking(|| std::thread::sleep(std::time::Duration::from_micros(100)));
}

#[derive(Default)]
struct Mutex {
    owner: u64,
    value: i64,
}
#[derive(Default)]
struct Rw {
    readers: Vec<u64>,
    writer: u64,
    value: i64,
}
#[derive(Default)]
struct Once {
    state: u8,
    value: i64,
}
#[derive(Default)]
struct Barrier {
    parties: i64,
    arrived: i64,
    round: u64,
}
#[derive(Default)]
struct Cond {
    waiters: VecDeque<u64>,
    woken: Vec<u64>,
    next: u64,
}
#[derive(Default)]
struct Chan {
    items: VecDeque<i64>,
    closed: bool,
}
#[derive(Default)]
struct Shared {
    generation: i64,
    strong: i64,
    weak: i64,
    value: i64,
}

struct Slots {
    mutex: [Mutex; 16],
    rw: [Rw; 16],
    once: [Once; 16],
    barrier: [Barrier; 16],
    cond: [Cond; 16],
    chan: [Chan; 16],
    arc: [Shared; 16],
}

static mut SLOTS: Option<Slots> = None;

#[allow(static_mut_refs)]
fn s() -> &'static mut Slots {
    unsafe {
        SLOTS.get_or_insert_with(|| Slots {
            mutex: std::default::Default::default(),
            rw: std::default::Default::default(),
            once: std::default::Default::default(),
            barrier: std::default::Default::default(),
            cond: std::default::Default::default(),
            chan: std::default::Default::default(),
            arc: std::default::Default::default(),
        })
    }
}

fn lock(i: usize) {
    while s().mutex[i].owner != 0 {
        wait();
    }
    s().mutex[i].owner = me();
}
fn owned(i: usize) -> &'static mut Mutex {
    let m = &mut s().mutex[i];
    if m.owner != me() {
        fail(format!("mutex {i} is not held by this thread"));
    }
    m
}
fn try_read(i: usize) -> bool {
    let r = &mut s().rw[i];
    if r.writer != 0 {
        return false;
    }
    r.readers.push(me());
    true
}
fn read(i: usize) {
    while !try_read(i) {
        wait();
    }
}
fn unread(i: usize) {
    let r = &mut s().rw[i];
    match r.readers.iter().position(|t| *t == me()) {
        Some(k) => {
            r.readers.remove(k);
        }
        None => fail(format!("rwlock {i} is not read by this thread")),
    }
}
fn try_write(i: usize) -> bool {
    let r = &mut s().rw[i];
    if r.writer != 0 || !r.readers.is_empty() {
        return false;
    }
    r.writer = me();
    true
}
fn write(i: usize) {
    while !try_write(i) {
        wait();
    }
}
fn writer(i: usize) -> &'static mut Rw {
    let r = &mut s().rw[i];
    if r.writer != me() {
        fail(format!("rwlock {i} is not written by this thread"));
    }
    r
}
fn cond_wait(c: usize, m: usize) {
    owned(m);
    let cv = &mut s().cond[c];
    cv.next += 1;
    let ticket = cv.next;
    cv.waiters.push_back(ticket);
    owned(m).owner = 0;
    while !s().cond[c].woken.contains(&ticket) {
        wait();
    }
    s().cond[c].woken.retain(|t| *t != ticket);
    lock(m);
}
fn notify(c: usize) -> bool {
    let cv = &mut s().cond[c];
    match cv.waiters.pop_front() {
        Some(t) => {
            cv.woken.push(t);
            true
        }
        None => false,
    }
}
fn push(c: usize, v: i64) -> bool {
    let ch = &mut s().chan[c];
    if ch.closed || ch.items.len() >= 16 {
        return false;
    }
    ch.items.push_back(v);
    true
}
fn pop(c: usize) -> V {
    let ch = &mut s().chan[c];
    match ch.items.pop_front() {
        Some(v) => int(v),
        None => err(int(if ch.closed { 2 } else { 1 })),
    }
}
fn handle(i: usize, weak: bool) -> i64 {
    (s().arc[i].generation * 16 + i as i64) * 2 + weak as i64
}
fn shared(h: i64, weak: bool) -> (usize, &'static mut Shared) {
    let i = ((h / 2) % 16) as usize;
    let a = &mut s().arc[i];
    if h < 32
        || (h % 2 == 1) != weak
        || a.generation != h / 32
        || (if weak { a.weak } else { a.strong }) <= 0
    {
        fail(format!("invalid Arc handle {h}"));
    }
    (i, a)
}

macro_rules! rmw {
    ($f:ident) => {
        |a| int(cell(a).$f(n(a, 1), SeqCst))
    };
}

pub fn lookup(name: &str) -> Option<Builtin> {
    Some(match name {
        "atomic::atomic_load" | "atomic::atomic_load_relaxed" | "atomic::atomic_load_acquire" => {
            |a| int(cell(a).load(SeqCst))
        }
        "atomic::atomic_store"
        | "atomic::atomic_store_relaxed"
        | "atomic::atomic_store_release" => |a| {
            cell(a).store(n(a, 1), SeqCst);
            NULL
        },
        "atomic::atomic_swap" => rmw!(swap),
        "atomic::atomic_fetch_add" => rmw!(fetch_add),
        "atomic::atomic_fetch_sub" => rmw!(fetch_sub),
        "atomic::atomic_fetch_and" => rmw!(fetch_and),
        "atomic::atomic_fetch_or" => rmw!(fetch_or),
        "atomic::atomic_fetch_xor" => rmw!(fetch_xor),
        "atomic::atomic_fetch_nand" => rmw!(fetch_nand),
        "atomic::atomic_fetch_min" => rmw!(fetch_min),
        "atomic::atomic_fetch_max" => rmw!(fetch_max),
        "atomic::atomic_compare_exchange" => |a| {
            boolean(
                cell(a)
                    .compare_exchange(n(a, 1), n(a, 2), SeqCst, SeqCst)
                    .is_ok(),
            )
        },
        "atomic::atomic_compare_exchange_value" => {
            |a| match cell(a).compare_exchange(n(a, 1), n(a, 2), SeqCst, SeqCst) {
                Ok(v) | Err(v) => int(v),
            }
        }
        "atomic::atomic_fence"
        | "atomic::atomic_fence_acquire"
        | "atomic::atomic_fence_release"
        | "atomic::atomic_fence_acq_rel" => |_| {
            std::sync::atomic::fence(SeqCst);
            NULL
        },

        "sync::mutex_lock" => |a| {
            lock(slot(a, 0));
            NULL
        },
        "sync::mutex_try_lock" => |a| {
            let m = &mut s().mutex[slot(a, 0)];
            if m.owner != 0 {
                return FALSE;
            }
            m.owner = me();
            TRUE
        },
        "sync::mutex_unlock" => |a| {
            owned(slot(a, 0)).owner = 0;
            NULL
        },
        "sync::mutex_get" => |a| int(owned(slot(a, 0)).value),
        "sync::mutex_set" => |a| {
            owned(slot(a, 0)).value = n(a, 1);
            NULL
        },

        "sync::rwlock_read" => |a| {
            let i = slot(a, 0);
            read(i);
            let v = s().rw[i].value;
            unread(i);
            int(v)
        },
        "sync::rwlock_write" => |a| {
            let i = slot(a, 0);
            write(i);
            let r = writer(i);
            r.value = n(a, 1);
            r.writer = 0;
            NULL
        },
        "sync::rwlock_add" => |a| {
            let i = slot(a, 0);
            write(i);
            let r = writer(i);
            r.value = r
                .value
                .checked_add(n(a, 1))
                .unwrap_or_else(|| fail("rwlock_add overflow"));
            r.writer = 0;
            int(r.value)
        },
        "sync::rwlock_read_lock" => |a| {
            read(slot(a, 0));
            NULL
        },
        "sync::rwlock_try_read_lock" => |a| boolean(try_read(slot(a, 0))),
        "sync::rwlock_read_unlock" => |a| {
            unread(slot(a, 0));
            NULL
        },
        "sync::rwlock_read_get" => |a| {
            let i = slot(a, 0);
            if !s().rw[i].readers.contains(&me()) {
                fail(format!("rwlock {i} is not read by this thread"));
            }
            int(s().rw[i].value)
        },
        "sync::rwlock_write_lock" => |a| {
            write(slot(a, 0));
            NULL
        },
        "sync::rwlock_try_write_lock" => |a| boolean(try_write(slot(a, 0))),
        "sync::rwlock_write_unlock" => |a| {
            writer(slot(a, 0)).writer = 0;
            NULL
        },
        "sync::rwlock_write_get" => |a| int(writer(slot(a, 0)).value),
        "sync::rwlock_write_set" => |a| {
            writer(slot(a, 0)).value = n(a, 1);
            NULL
        },

        "sync::mutex_guard" => |a| {
            let i = slot(a, 0);
            lock(i);
            native(Held(Some((0, i))))
        },
        "sync::rwlock_read_guard" => |a| {
            let i = slot(a, 0);
            read(i);
            native(Held(Some((1, i))))
        },
        "sync::rwlock_write_guard" => |a| {
            let i = slot(a, 0);
            write(i);
            native(Held(Some((2, i))))
        },

        "sync::once_set" => |a| {
            let i = slot(a, 0);
            while s().once[i].state == 1 {
                wait();
            }
            let o = &mut s().once[i];
            if o.state == 2 {
                return FALSE;
            }
            o.state = 2;
            o.value = n(a, 1);
            TRUE
        },
        "sync::once_is_initialized" => |a| boolean(s().once[slot(a, 0)].state == 2),
        "sync::once_get" => |a| {
            let i = slot(a, 0);
            while s().once[i].state == 1 {
                wait();
            }
            if s().once[i].state != 2 {
                fail(format!("once slot {i} is empty"));
            }
            int(s().once[i].value)
        },
        "sync::once_call" => |a| {
            let i = slot(a, 0);
            while s().once[i].state == 1 {
                wait();
            }
            if s().once[i].state == 0 {
                s().once[i].state = 1;
                let v = want_int(call(arg(a, 2), &[arg(a, 1)]));
                s().once[i].value = v;
                s().once[i].state = 2;
            }
            int(s().once[i].value)
        },

        "sync::barrier_wait" => |a| {
            let i = slot(a, 0);
            let parties = n(a, 1);
            let b = &mut s().barrier[i];
            if !(1..=65).contains(&parties) || (b.parties != 0 && b.parties != parties) {
                fail(format!("invalid barrier party count {parties}"));
            }
            b.parties = parties;
            b.arrived += 1;
            if b.arrived == parties {
                b.arrived = 0;
                b.round += 1;
                return TRUE;
            }
            let round = b.round;
            while s().barrier[i].round == round {
                wait();
            }
            FALSE
        },
        "sync::condvar_wait" => |a| {
            cond_wait(slot(a, 0), slot(a, 1));
            NULL
        },
        "sync::condvar_notify_one" => |a| boolean(notify(slot(a, 0))),
        "sync::condvar_notify_all" => |a| {
            let c = slot(a, 0);
            let mut k = 0;
            while notify(c) {
                k += 1;
            }
            int(k)
        },

        "sync::channel_try_send" => |a| boolean(push(slot(a, 0), n(a, 1))),
        "sync::channel_send" => |a| {
            let c = slot(a, 0);
            loop {
                if s().chan[c].closed {
                    return FALSE;
                }
                if push(c, n(a, 1)) {
                    return TRUE;
                }
                wait();
            }
        },
        "sync::channel_try_recv" => |a| pop(slot(a, 0)),
        "sync::channel_recv" => |a| {
            let c = slot(a, 0);
            while s().chan[c].items.is_empty() && !s().chan[c].closed {
                wait();
            }
            pop(c)
        },
        "sync::channel_close" => |a| {
            s().chan[slot(a, 0)].closed = true;
            NULL
        },
        "sync::channel_is_closed" => |a| boolean(s().chan[slot(a, 0)].closed),

        "sync::arc_new" => |a| {
            let Some(i) = s().arc.iter().position(|x| x.strong == 0 && x.weak == 0) else {
                fail("no free Arc slot")
            };
            let x = &mut s().arc[i];
            x.generation += 1;
            x.strong = 1;
            x.value = n(a, 0);
            int(handle(i, false))
        },
        "sync::arc_clone" => |a| {
            let h = n(a, 0);
            shared(h, false).1.strong += 1;
            int(h)
        },
        "sync::arc_get" => |a| int(shared(n(a, 0), false).1.value),
        "sync::arc_drop" => |a| {
            shared(n(a, 0), false).1.strong -= 1;
            NULL
        },
        "sync::arc_downgrade" => |a| {
            let (i, x) = shared(n(a, 0), false);
            x.weak += 1;
            int(handle(i, true))
        },
        "sync::weak_clone" => |a| {
            let h = n(a, 0);
            shared(h, true).1.weak += 1;
            int(h)
        },
        "sync::weak_drop" => |a| {
            shared(n(a, 0), true).1.weak -= 1;
            NULL
        },
        "sync::weak_upgrade" => |a| {
            let (i, x) = shared(n(a, 0), true);
            if x.strong == 0 {
                return int(0);
            }
            x.strong += 1;
            int(handle(i, false))
        },
        _ => return None,
    })
}

pub struct Held(Option<(u8, usize)>);
impl Held {
    pub fn release(&mut self) {
        match self.0.take() {
            Some((0, i)) => owned(i).owner = 0,
            Some((1, i)) => unread(i),
            Some((_, i)) => writer(i).writer = 0,
            None => {}
        }
    }
}
impl Native for Held {
    fn kind(&self) -> &'static str {
        "guard"
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
    fn call(&mut self, m: &str, a: &[V]) -> Option<V> {
        let (k, i) = self.0.unwrap_or_else(|| fail("guard was already released"));
        Some(match (k, m) {
            (0, "get") => int(owned(i).value),
            (0, "set") => {
                owned(i).value = n(a, 0);
                NULL
            }
            (0, "wait") => {
                cond_wait(slot(a, 0), i);
                NULL
            }
            (1, "get") => int(s().rw[i].value),
            (2, "get") => int(writer(i).value),
            (2, "set") => {
                writer(i).value = n(a, 0);
                NULL
            }
            _ => return None,
        })
    }
}
