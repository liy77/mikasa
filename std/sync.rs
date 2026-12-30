// Synchronization and thread communication for Rust-transpiled Mikasa.
//
// The types retain Rust's Send/Sync bounds, RAII guards and poisoning
// semantics. There is no hidden global state or simulated locking.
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

// Cells are disjoint from the public atomic bank. The shared Mikasa code
// implements ownership checks, channel queues, waiters and reference counts.
use std::sync::atomic::{AtomicI64, Ordering};
static SYNC_CELLS: [AtomicI64; 3280] = [const { AtomicI64::new(0) }; 3280];
static NEXT_TID: AtomicI64 = AtomicI64::new(1);
thread_local! {static TID:i64=NEXT_TID.fetch_add(1,Ordering::Relaxed);}
fn sync_tid() -> i64 {
    TID.with(|id| *id)
}
pub fn current_thread_id() -> i64 {
    sync_tid()
}
fn sync_fail() -> ! {
    panic!("invalid synchronization operation")
}
fn sync_load(slot: i64) -> i64 {
    SYNC_CELLS[slot as usize].load(Ordering::SeqCst)
}
static SYNC_SLEEPERS: AtomicI64 = AtomicI64::new(0);
static SYNC_PARK: (std::sync::Mutex<()>, std::sync::Condvar) =
    (std::sync::Mutex::new(()), std::sync::Condvar::new());
fn sync_written() {
    if SYNC_SLEEPERS.load(Ordering::SeqCst) != 0 {
        let _held = SYNC_PARK.0.lock().unwrap_or_else(|e| e.into_inner());
        SYNC_PARK.1.notify_all();
    }
}
fn sync_store(slot: i64, value: i64) {
    SYNC_CELLS[slot as usize].store(value, Ordering::SeqCst);
    sync_written();
}
fn sync_cas(slot: i64, old: i64, new: i64) -> bool {
    let done = SYNC_CELLS[slot as usize]
        .compare_exchange(old, new, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok();
    if done {
        sync_written();
    }
    done
}
// Spins briefly, then sleeps until some cell changes.
fn sync_wait(slot: i64, seen: i64) {
    let cell = &SYNC_CELLS[slot as usize];
    for _ in 0..200 {
        if cell.load(Ordering::SeqCst) != seen {
            return;
        }
        std::hint::spin_loop();
    }
    SYNC_SLEEPERS.fetch_add(1, Ordering::SeqCst);
    let held = SYNC_PARK.0.lock().unwrap_or_else(|e| e.into_inner());
    if cell.load(Ordering::SeqCst) == seen {
        drop(SYNC_PARK.1.wait(held));
    } else {
        drop(held);
    }
    SYNC_SLEEPERS.fetch_sub(1, Ordering::SeqCst);
}
pub fn join<T>(handle: JoinHandle<T>) -> T {
    handle.join().expect("worker failed")
}

// Mark guards thread-affine even though the slot is an integer. Moving a
// guard into another thread would break the native owner check.
macro_rules! guard {
    ($ty:ident,$new:ident,$acquire:ident,$get:ident,$release:ident) => {
        pub struct $ty(i64, std::marker::PhantomData<std::rc::Rc<()>>);
        impl $ty {
            pub fn get(&self) -> i64 {
                $get(self.0)
            }
        }
        impl Drop for $ty {
            fn drop(&mut self) {
                $release(self.0)
            }
        }
        pub fn $new(slot: i64) -> $ty {
            $ty($acquire(slot), std::marker::PhantomData)
        }
    };
}
guard!(
    SlotGuard,
    mutex_guard,
    take_mutex_guard,
    guard_mutex_get,
    guard_mutex_release
);
guard!(
    ReadGuard,
    rwlock_read_guard,
    take_rwlock_read_guard,
    guard_read_get,
    guard_read_release
);
guard!(
    WriteGuard,
    rwlock_write_guard,
    take_rwlock_write_guard,
    guard_write_get,
    guard_write_release
);
impl SlotGuard {
    pub fn set(&self, value: i64) {
        guard_mutex_set(self.0, value)
    }
    pub fn wait(&self, condition: i64) {
        guard_mutex_wait(self.0, condition)
    }
}
impl WriteGuard {
    pub fn set(&self, value: i64) {
        guard_write_set(self.0, value)
    }
}

pub fn once_call(slot: i64, input: i64, init: fn(i64) -> i64) -> i64 {
    if once_begin(slot) {
        once_finish(slot, init(input));
    }
    once_get(slot)
}

pub fn spawn_arc<T: Send + Sync + 'static>(
    value: &Arc<T>,
    worker: fn(Arc<T>) -> i64,
) -> JoinHandle<i64> {
    spawn_with(Arc::clone(value), worker)
}
pub trait ArcValue<T> {
    fn get(&self) -> T;
}
macro_rules! arc_value {
    ($ty:ty) => {
        impl ArcValue<$ty> for Arc<$ty> {
            fn get(&self) -> $ty {
                self.as_ref().clone()
            }
        }
    };
}
arc_value!(i64);
arc_value!(bool);
arc_value!(String);
arc_value!(&'static str);

pub trait ArcElements<T> {
    fn get(&self, index: i64) -> T;
    fn len(&self) -> i64;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
impl<T: Copy> ArcElements<T> for Arc<Vec<T>> {
    fn get(&self, index: i64) -> T {
        self.as_ref()[usize::try_from(index).expect("negative Arc index")]
    }
    fn len(&self) -> i64 {
        self.as_ref().len() as i64
    }
}
