//! Atomic primitives for the Rust-transpiled Mikasa backend.
//!
//! These are genuine platform atomic operations with Rust's memory-ordering
//! semantics, not ordinary integers wrapped in a library facade.
pub use std::sync::atomic::{
    compiler_fence, fence, AtomicBool, AtomicI16, AtomicI32, AtomicI64, AtomicI8, AtomicIsize,
    AtomicU16, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering,
};

/// Atomic counter using Mikasa's default signed integer type.
pub type AtomicInt = AtomicI64;
/// Unsigned 64-bit atomic counter.
pub type AtomicUInt = AtomicU64;
