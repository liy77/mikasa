//! Atomic primitives for the Rust-transpiled Mikasa backend.
//!
//! These are genuine platform atomic operations with Rust's memory-ordering
//! semantics, not ordinary integers wrapped in a library facade.
pub use std::sync::atomic::{
    compiler_fence, fence, AtomicBool, AtomicI16, AtomicI32, AtomicI64, AtomicI8, AtomicIsize,
    AtomicPtr, AtomicU16, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering,
};

/// Atomic counter using Mikasa's default signed integer type.
pub type AtomicInt = AtomicI64;
/// Unsigned 64-bit atomic counter.
pub type AtomicUInt = AtomicU64;

// The direct-native x86-64 backend exposes this same bounded process-global
// bank. Index-based access is intentional; there is no raw pointer ABI.
static CELLS: [AtomicI64; 64] = [const { AtomicI64::new(0) }; 64];

fn cell(index: i64) -> &'static AtomicI64 {
    usize::try_from(index)
        .ok()
        .and_then(|index| CELLS.get(index))
        .expect("atomic index must be 0..63")
}

pub fn atomic_load(index: i64) -> i64 {
    cell(index).load(Ordering::SeqCst)
}

pub fn atomic_store(index: i64, value: i64) {
    cell(index).store(value, Ordering::SeqCst);
}

pub fn atomic_swap(index: i64, value: i64) -> i64 {
    cell(index).swap(value, Ordering::SeqCst)
}

pub fn atomic_fetch_add(index: i64, value: i64) -> i64 {
    cell(index).fetch_add(value, Ordering::SeqCst)
}

pub fn atomic_fetch_sub(index: i64, value: i64) -> i64 {
    cell(index).fetch_sub(value, Ordering::SeqCst)
}

pub fn atomic_compare_exchange(index: i64, expected: i64, value: i64) -> bool {
    cell(index)
        .compare_exchange(expected, value, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

pub fn atomic_fence() {
    fence(Ordering::SeqCst);
}

// The bank's named ordered operations accept no raw pointer or runtime
// ordering code; invalid load/store order combinations cannot be expressed.
pub fn atomic_load_relaxed(index: i64) -> i64 {
    cell(index).load(Ordering::Relaxed)
}

pub fn atomic_load_acquire(index: i64) -> i64 {
    cell(index).load(Ordering::Acquire)
}

pub fn atomic_store_relaxed(index: i64, value: i64) {
    cell(index).store(value, Ordering::Relaxed);
}

pub fn atomic_store_release(index: i64, value: i64) {
    cell(index).store(value, Ordering::Release);
}

pub fn atomic_fetch_and(index: i64, value: i64) -> i64 {
    cell(index).fetch_and(value, Ordering::SeqCst)
}

pub fn atomic_fetch_or(index: i64, value: i64) -> i64 {
    cell(index).fetch_or(value, Ordering::SeqCst)
}

pub fn atomic_fetch_xor(index: i64, value: i64) -> i64 {
    cell(index).fetch_xor(value, Ordering::SeqCst)
}

pub fn atomic_fetch_nand(index: i64, value: i64) -> i64 {
    cell(index).fetch_nand(value, Ordering::SeqCst)
}

pub fn atomic_fetch_min(index: i64, value: i64) -> i64 {
    cell(index).fetch_min(value, Ordering::SeqCst)
}

pub fn atomic_fetch_max(index: i64, value: i64) -> i64 {
    cell(index).fetch_max(value, Ordering::SeqCst)
}

pub fn atomic_compare_exchange_value(index: i64, expected: i64, value: i64) -> i64 {
    match cell(index).compare_exchange(expected, value, Ordering::SeqCst, Ordering::SeqCst) {
        Ok(old) | Err(old) => old,
    }
}

pub fn atomic_fence_acquire() {
    fence(Ordering::Acquire);
}

pub fn atomic_fence_release() {
    fence(Ordering::Release);
}

pub fn atomic_fence_acq_rel() {
    fence(Ordering::AcqRel);
}
