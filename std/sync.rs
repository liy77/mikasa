//! Synchronization and thread communication for Rust-transpiled Mikasa.
//!
//! The types retain Rust's Send/Sync bounds, RAII guards and poisoning
//! semantics. There is no hidden global state or simulated locking.
pub use std::sync::mpsc::{
    self, channel, sync_channel, Receiver, Sender, SyncSender, TryRecvError, TrySendError,
};
pub use std::sync::{
    Arc, Barrier, BarrierWaitResult, Condvar, LockResult, Mutex, MutexGuard, Once, OnceLock,
    PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard, TryLockError, TryLockResult, Weak,
};
pub use std::thread::{self, current, spawn, yield_now, JoinHandle, Thread};

/// Spawn a named worker with an owned input. This also works without closure
/// capture syntax; Rust verifies that both input and output are Send + 'static.
pub fn spawn_with<T, R>(input: T, worker: fn(T) -> R) -> JoinHandle<R>
where
    T: Send + 'static,
    R: Send + 'static,
{
    spawn(move || worker(input))
}
