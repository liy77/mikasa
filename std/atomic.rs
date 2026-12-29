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

static BANK: atomic_bank::Bank = atomic_bank::Bank::new();
pub fn atomic_load(index: i64) -> i64 {
    BANK.atomic_load(index)
}
pub fn atomic_store(index: i64, value: i64) {
    BANK.atomic_store(index, value)
}
pub fn atomic_swap(index: i64, value: i64) -> i64 {
    BANK.atomic_swap(index, value)
}
pub fn atomic_fetch_add(index: i64, value: i64) -> i64 {
    BANK.atomic_fetch_add(index, value)
}
pub fn atomic_fetch_sub(index: i64, value: i64) -> i64 {
    BANK.atomic_fetch_sub(index, value)
}
pub fn atomic_compare_exchange(index: i64, expected: i64, value: i64) -> bool {
    BANK.atomic_compare_exchange(index, expected, value)
}
pub fn atomic_fence() {
    BANK.atomic_fence()
}
pub fn atomic_load_relaxed(index: i64) -> i64 {
    BANK.atomic_load_relaxed(index)
}
pub fn atomic_load_acquire(index: i64) -> i64 {
    BANK.atomic_load_acquire(index)
}
pub fn atomic_store_relaxed(index: i64, value: i64) {
    BANK.atomic_store_relaxed(index, value)
}
pub fn atomic_store_release(index: i64, value: i64) {
    BANK.atomic_store_release(index, value)
}
pub fn atomic_fetch_and(index: i64, value: i64) -> i64 {
    BANK.atomic_fetch_and(index, value)
}
pub fn atomic_fetch_or(index: i64, value: i64) -> i64 {
    BANK.atomic_fetch_or(index, value)
}
pub fn atomic_fetch_xor(index: i64, value: i64) -> i64 {
    BANK.atomic_fetch_xor(index, value)
}
pub fn atomic_fetch_nand(index: i64, value: i64) -> i64 {
    BANK.atomic_fetch_nand(index, value)
}
pub fn atomic_fetch_min(index: i64, value: i64) -> i64 {
    BANK.atomic_fetch_min(index, value)
}
pub fn atomic_fetch_max(index: i64, value: i64) -> i64 {
    BANK.atomic_fetch_max(index, value)
}
pub fn atomic_compare_exchange_value(index: i64, expected: i64, value: i64) -> i64 {
    BANK.atomic_compare_exchange_value(index, expected, value)
}
pub fn atomic_fence_acquire() {
    BANK.atomic_fence_acquire()
}
pub fn atomic_fence_release() {
    BANK.atomic_fence_release()
}
pub fn atomic_fence_acq_rel() {
    BANK.atomic_fence_acq_rel()
}
