//! Heap objects and the collector.

use crate::abi::*;
use std::collections::{HashMap, HashSet};

pub enum Obj {
    Str(String),
    Int(i64),
    Float(f64),
    List(Vec<V>),
    Tuple(Vec<V>),
    Map(Map),
    Set(Map),
    Record(u32, Vec<V>),
    Variant(u32, Vec<V>),
    Closure(usize, Vec<V>),
    Cell(V),
    Err(V),
    /// An `Ok` holding a result.
    Okay(V),
    Bytes(Vec<u8>),
    Iter(Iter),
    Range(i64, i64),
    Native(Box<dyn Native>),
}

pub trait Native {
    fn kind(&self) -> &'static str;
    fn call(&mut self, method: &str, args: &[V]) -> Option<V>;
    fn roots(&self, _out: &mut Vec<V>) {}
    fn as_any(&mut self) -> &mut dyn std::any::Any;
}

pub struct Iter {
    pub items: Vec<V>,
    pub at: usize,
    pub range: Option<(i64, i64)>,
}

#[derive(Default, Clone)]
pub struct Map {
    pub entries: Vec<(V, V)>,
    index: HashMap<Key, usize>,
}

#[derive(Hash, PartialEq, Eq, Clone)]
enum Key {
    Int(i64),
    Str(String),
    Word(u64),
    Tuple(Vec<Key>),
}

fn key(v: V) -> Key {
    if is_small(v) {
        return Key::Int(unsmall(v));
    }
    if !is_ptr(v) {
        return Key::Word(v);
    }
    match obj(v) {
        Obj::Str(s) => Key::Str(s.clone()),
        Obj::Int(i) => Key::Int(*i),
        Obj::Float(f) => Key::Word(f.to_bits() ^ 0x5555),
        Obj::Tuple(xs) => Key::Tuple(xs.iter().map(|x| key(*x)).collect()),
        Obj::Variant(id, xs) => {
            let mut k = vec![Key::Word(*id as u64)];
            k.extend(xs.iter().map(|x| key(*x)));
            Key::Tuple(k)
        }
        _ => Key::Word(v),
    }
}

impl Map {
    pub fn get(&self, k: V) -> Option<V> {
        self.index.get(&key(k)).map(|i| self.entries[*i].1)
    }
    pub fn get_str(&self, k: &str) -> Option<V> {
        self.index
            .get(&Key::Str(k.to_owned()))
            .map(|i| self.entries[*i].1)
    }
    pub fn insert(&mut self, k: V, v: V) -> Option<V> {
        let kk = key(k);
        if let Some(i) = self.index.get(&kk) {
            let old = self.entries[*i].1;
            self.entries[*i].1 = v;
            return Some(old);
        }
        self.index.insert(kk, self.entries.len());
        self.entries.push((k, v));
        None
    }
    pub fn remove(&mut self, k: V) -> Option<V> {
        let i = self.index.remove(&key(k))?;
        let (_, old) = self.entries.remove(i);
        for at in self.index.values_mut() {
            if *at > i {
                *at -= 1;
            }
        }
        Some(old)
    }
    pub fn clear(&mut self) {
        self.entries.clear();
        self.index.clear();
    }
    pub fn retain(&mut self, keep: &[bool]) {
        let old = std::mem::take(&mut self.entries);
        self.index.clear();
        for ((k, v), keep) in old.into_iter().zip(keep) {
            if *keep {
                self.insert(k, v);
            }
        }
    }
}

#[derive(Default)]
struct PtrHash(u64);
impl std::hash::Hasher for PtrHash {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 = (self.0 ^ *b as u64).wrapping_mul(0x100_0000_01b3);
        }
    }
    fn write_usize(&mut self, v: usize) {
        let x = (v as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = x ^ (x >> 29);
    }
}
type PtrSet = HashSet<usize, std::hash::BuildHasherDefault<PtrHash>>;

struct Heap {
    all: Vec<*mut Obj>,
    live: PtrSet,
    since: usize,
    limit: usize,
    /// Bytes allocated since the last collection, and how many may pile up.
    bytes: usize,
    budget: usize,
}

/// Garbage a program may hold before a collection, however few objects it is:
/// a frame of long strings and lists weighs far more than its object count says.
const MIN_BUDGET: usize = 24 << 20;

/// What one object costs, counting the buffer it owns when it is allocated.
fn weight(o: &Obj) -> usize {
    let buffer = match o {
        Obj::Str(s) => s.capacity(),
        Obj::Bytes(b) => b.capacity(),
        Obj::List(xs)
        | Obj::Tuple(xs)
        | Obj::Record(_, xs)
        | Obj::Variant(_, xs)
        | Obj::Closure(_, xs) => xs.capacity() * std::mem::size_of::<V>(),
        Obj::Map(m) | Obj::Set(m) => m.entries.capacity() * 48,
        Obj::Iter(it) => it.items.capacity() * std::mem::size_of::<V>(),
        _ => 0,
    };
    std::mem::size_of::<Obj>() + buffer
}

static mut HEAP: Option<Heap> = None;

#[allow(static_mut_refs)]
fn heap() -> &'static mut Heap {
    unsafe {
        HEAP.get_or_insert_with(|| Heap {
            all: Vec::new(),
            live: PtrSet::default(),
            since: 0,
            limit: 400_000,
            bytes: 0,
            budget: MIN_BUDGET,
        })
    }
}

pub fn alloc(o: Obj) -> V {
    let size = weight(&o);
    let p = Box::into_raw(Box::new(o));
    let h = heap();
    h.all.push(p);
    h.live.insert(p as usize);
    h.since += 1;
    h.bytes += size;
    if h.since > h.limit || h.bytes > h.budget {
        super::poll_on();
    }
    p as V
}

#[inline]
#[allow(clippy::mut_from_ref)]
pub fn obj<'a>(v: V) -> &'a mut Obj {
    unsafe { &mut *(v as *mut Obj) }
}

pub fn due() -> bool {
    let h = heap();
    h.since > h.limit || h.bytes > h.budget
}

/// Capacity that grew on an existing object without a new allocation.
pub fn grow(delta: usize) {
    if delta == 0 {
        return;
    }
    let h = heap();
    h.bytes = h.bytes.saturating_add(delta);
    if h.since > h.limit || h.bytes > h.budget {
        super::poll_on();
    }
}

pub(crate) fn vec_capacity_growth<T>(before: usize, after: &Vec<T>) {
    let cap = after.capacity();
    if cap > before {
        grow((cap - before) * std::mem::size_of::<T>());
    }
}

fn children(o: &Obj, out: &mut Vec<V>) {
    match o {
        Obj::List(xs)
        | Obj::Tuple(xs)
        | Obj::Record(_, xs)
        | Obj::Variant(_, xs)
        | Obj::Closure(_, xs) => out.extend_from_slice(xs),
        Obj::Map(m) | Obj::Set(m) => {
            for (k, v) in &m.entries {
                out.push(*k);
                out.push(*v);
            }
        }
        Obj::Cell(v) | Obj::Err(v) | Obj::Okay(v) => out.push(*v),
        Obj::Iter(it) => out.extend_from_slice(&it.items),
        Obj::Native(n) => n.roots(out),
        _ => {}
    }
}

/// Marks from `roots` and the given stack ranges, then frees the rest.
pub fn collect(roots: Vec<V>, stacks: &[(usize, usize)]) {
    let h = heap();
    let mut marked =
        PtrSet::with_capacity_and_hasher(h.all.len() / 2, std::default::Default::default());
    let mut work = roots;
    for &(lo, hi) in stacks {
        let mut at = lo & !7;
        while at + 8 <= hi {
            let w = unsafe { *(at as *const u64) };
            if is_ptr(w) {
                work.push(w);
            }
            at += 8;
        }
    }
    while let Some(v) = work.pop() {
        if !is_ptr(v) {
            continue;
        }
        let p = v as usize;
        if !h.live.contains(&p) || !marked.insert(p) {
            continue;
        }
        children(obj(v), &mut work);
    }
    let mut kept = Vec::with_capacity(marked.len());
    for p in h.all.drain(..) {
        if marked.contains(&(p as usize)) {
            kept.push(p);
        } else {
            h.live.remove(&(p as usize));
            unsafe { drop(Box::from_raw(p)) };
        }
    }
    h.all = kept;
    h.since = 0;
    h.bytes = 0;
    let live: usize = h.all.iter().map(|p| weight(unsafe { &**p })).sum();
    h.budget = live.max(MIN_BUDGET);
    h.limit = (h.all.len() * 2).max(400_000);
}

#[cfg(test)]
mod tests {
    #[test]
    fn in_place_growth_counts_toward_the_byte_budget() {
        let heap = super::Heap {
            all: Vec::new(),
            live: Default::default(),
            since: 0,
            limit: 400_000,
            bytes: 0,
            budget: 64,
        };
        unsafe { super::HEAP = Some(heap) };
        super::grow(100);
        assert!(super::due());
        unsafe { super::HEAP = None };
    }
}
