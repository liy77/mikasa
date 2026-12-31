# Atomic and sync standard libraries

[Português (Brasil)](../pt-br/concurrency.md)
Mikasa exposes real Rust standard-library concurrency primitives in its
**Rust-transpiled backend**, and hardware atomics plus OS synchronization in the
**Mikasa Native backend** on Linux and Windows x86-64. No VM counter
or ordinary integer is substituted for an atomic. The generated Rust
library crates use only Rust's standard library (no third-party packages).

| Module | Exports |
| --- | --- |
| `atomic` | `AtomicInt` (`AtomicI64`, matching Mikasa `int`), `AtomicUInt` (`AtomicU64`), `AtomicBool`, signed and unsigned 8/16/32/64-bit/platform-size atomic types, `AtomicPtr<T>`, `Ordering`, `fence`, `compiler_fence` |
| `sync` | `Arc`, `Weak`, `Mutex`, `RwLock` and their guards, poisoning and try-lock results, `Barrier`, `Condvar`, `Once`, `OnceLock`, `channel`, `sync_channel`, channel sender/receiver/error types, `mpsc`, `thread`, `spawn`, `spawn_with`, `JoinHandle`, `Thread`, `current`, `yield_now` |

The numeric atomics provide the Rust methods `new`, `load`, `store`,
`swap`, `fetch_add`, `fetch_sub`, bitwise fetch operations,
`compare_exchange` and `compare_exchange_weak`. Operations take explicit
`Ordering` values: `Relaxed`, `Acquire`, `Release`, `AcqRel`,
`SeqCst`. Use valid orderings for each method; Rust enforces the method's
ordering constraints (some invalid orderings panic). Loads accept Relaxed, Acquire and SeqCst; stores accept Relaxed, Release and SeqCst. Compare-exchange failure order cannot be Release or AcqRel. Fences cannot be Relaxed. AtomicPtr<T> is a real Rust atomic pointer with no ownership of its pointee; dereferencing it requires Rust safety guarantees. Read-modify-write
addition/subtraction wraps as in Rust.

```mikasa
import { AtomicInt, Ordering } from @atomic
import { Arc, spawn_with } from @sync

func int increment(counter: Arc<AtomicInt>) {
    for i in 0..1000 {
        counter.fetch_add(1, Ordering::Relaxed)
    }
    return 0
}

func main() {
    counter = Arc::new(AtomicInt::new(0))
    first = spawn_with(counter.clone(), increment)
    second = spawn_with(counter.clone(), increment)
    first.join().unwrap()
    second.join().unwrap()
    println(counter.load(Ordering::SeqCst))
}
```

The two workers have separate OS threads and share one atomic via `Arc`. The
program prints `2000` after joining them. `spawn_with(input, worker)` takes ownership
of a value and a named function; the generated Rust checks both argument and
result `Send + 'static`. `Arc` alone does not make arbitrary data mutable or
thread-safe. Use atomic values or locking where shared mutation is needed.

`Mutex::lock` and `RwLock::read/write` produce Rust RAII guards. Drop the guard
before acquiring the same lock again. Lock poisoning, thread panics, channel
disconnection and try-lock failure are real Rust results and should normally be
handled instead of unwrapped; the example unwraps only to make its normal path
easy to follow. `OnceLock` initializes a value once. `channel` is unbounded,
`sync_channel` is bounded and can block the sender. Do not wait indefinitely
for a worker or a receiver that cannot make progress.

See [the runnable example](../../examples/mikasa/atomic-sync.mika) for counters,
flags, locks, one-time initialization and channel communication.

Mikasa Native also runs this example. It supports a subset of these types over `int` values, described in [AOT coverage](aot-stdlib-coverage.md).

| Backend | Support |
| --- | --- |
| Rust transpilation | Real Rust atomics, sharing, threads and synchronization on supported host targets |
| Astra VM (source) | Named bank and synchronization operations |
| Mikasa Native on Linux/Windows x86-64 | Named atomic bank and native scalar sync APIs below; real OS threads |
| JIT | Named operations with a separate instance per worker |
| Astra VM with checked ownership | Named bank and synchronization operations, including checked source packages |

Ordinary Rust ownership and `Send`/`Sync` checking applies to this host-backed
surface; it is not a checked Astra heap or a static proof of deadlock freedom.
No support for concurrency is implied by `mikasa check` alone. The existing
capability checker continues to treat new opaque host calls as unverified.

Bare module names `atomic` and `sync` are reserved; a project-local module with
the same filename must be imported through an explicit file path.


## Direct-native atomic bank (ELF and PE, x86-64)

The AOT compiler does not expose `Ordering`, generic atomic types or pointer atomics; unsupported imports fail explicitly. The original seven functions remain SeqCst. The AOT compiler supports 21 named functions from `atomic`, with the same
low-level functions also available in the Rust-transpiled backend:

| Function | Semantics |
| --- | --- |
| `atomic_load(index: int) -> int` | Load the current value |
| `atomic_load_relaxed(index)` / `atomic_load_acquire(index)` | Aligned qword MOV load; x86-64 TSO supplies acquire ordering without the SeqCst fence |
| `atomic_store_relaxed(index,value)` / `atomic_store_release(index,value)` | Aligned qword MOV store; x86-64 TSO supplies release ordering without locked XCHG |
| `atomic_store(index: int, value: int) -> void` | Store a value |
| `atomic_swap(index: int, value: int) -> int` | Replace and return the previous value |
| `atomic_fetch_add(index: int, value: int) -> int` | Return old value and add, wrapping at the signed 64-bit boundary |
| `atomic_fetch_sub(index: int, value: int) -> int` | Return old value and subtract, wrapping at the signed 64-bit boundary |
| `atomic_compare_exchange(index: int, expected: int, value: int) -> bool` | Atomically replace if equal, returning success |
| `atomic_fence() -> void` | Full sequentially consistent memory fence |

The bank contains **64 zero-initialized, naturally aligned i64 cells per
process**; indices are checked to be in `0..=63` before memory access. Cells
are process-global (shared by functions, not shared across different
processes) and the bank resides in separate, zero-filled writable,
non-executable storage. The original seven operations use sequentially consistent
ordering: a fenced aligned load, implicit-LOCK x86-64 `XCHG`,
`LOCK XADD`, `LOCK CMPXCHG` or `MFENCE`. No untyped pointers or
addresses escape to Mikasa code. Invalid indices terminate the process
with a diagnostic. Do not assign the same cell index to unrelated
subsystems.

Ten additional named functions bring the bank to 21 exports. `atomic_fetch_and/or/xor/nand/min/max(index,value)` return the prior cell value using a real SeqCst CAS loop; min/max compare signed i64 values. `atomic_compare_exchange_value(index,expected,value)` returns the observed value on either success or mismatch. `atomic_fence_acquire()`, `atomic_fence_release()` and `atomic_fence_acq_rel()` preserve instruction ordering under x86-64 TSO without MFENCE; `atomic_fence()` remains SeqCst. The generic Ordering enum remains Rust-only. See the [concurrent example](../../examples/native/atomic_extended.mika).


```mikasa
import { atomic_load, atomic_store, atomic_fetch_add } from @atomic

func int add() {
    return atomic_fetch_add(0, 3)
}

func main() {
    atomic_store(0, 5)
    println(add())         // 5 (the previous value)
    println(atomic_load(0)) // 8
}
```

Build a standalone executable using `mikasa vm build --native main.mika`;
optionally select `--target linux-x86_64` or `--target windows-x86_64`.
See [the native example](../../examples/native/atomic_bank.mika) for every
operation. AOT does not use Cargo, Rust-transpiled code, or a host library to
execute these operations.

The named bank operations do not expose Rust AtomicInt objects or arbitrary shared
pointers. They work in native OS threads through the sync API below.
Native source locks do not support
this AOT bank. Atomic reads, writes and fences remain effectful.


## Direct-native synchronization (Mikasa Native x86-64)

Import named functions from sync. Astra emits real concurrent OS threads using
Windows CreateThread/WaitOnAddress or Linux clone/futex. Each of the 64 worker
slots starts one OS thread, with its own stack, the first time it is needed and
keeps that thread parked for later spawns, so spawning again is a handoff to an
existing thread. There is no generated Rust, interpreter, or host toolchain
dependency. The atomic bank above is shared by all threads. Synchronization
metadata has its own inaccessible RW/NX bank and uses SeqCst hardware atomics.

| Family | Native named imports |
| --- | --- |
| Threads | spawn(worker), spawn_with(input, worker), join(handle), yield_now(), current_thread_id() |
| Mutex | mutex_lock(slot), mutex_try_lock(slot), mutex_unlock(slot), mutex_get(slot), mutex_set(slot, value) |
| RwLock | rwlock_read(slot), rwlock_write(slot, value), rwlock_add(slot, delta), rwlock_read_lock/try_read_lock/read_unlock/read_get(slot), rwlock_write_lock/try_write_lock/write_unlock/write_get(slot), rwlock_write_set(slot, value) |
| Once and OnceLock | once_call(slot, input, worker), once_set(slot, value), once_get(slot), once_is_initialized(slot) |
| Barrier | barrier_wait(slot, parties) |
| Condvar | condvar_wait(slot, mutex_slot), condvar_notify_one(slot), condvar_notify_all(slot) |
| Bounded FIFO | channel_send(slot, value), channel_try_send(slot, value), channel_recv(slot), channel_try_recv(slot), channel_close(slot), channel_is_closed(slot) |
| Scalar Arc and Weak | arc_new(value), arc_clone(handle), arc_get(handle), arc_drop(handle), arc_downgrade(handle), weak_clone(handle), weak_upgrade(handle), weak_drop(handle) |

- Up to 64 simultaneously live workers (plus the main thread). A worker
  receives a copied int or no input and returns int. Use a named function,
  not a captured closure. Join returns its result and releases the slot.
  Every spawn gets a new handle and a new `current_thread_id()`, even when the
  OS thread is reused. Stale or invalid handles trap. An unjoined worker is terminated
  when the process exits. Native fatal errors terminate the entire process.
- Each slot-based primitive family separately provides 16 zero-initialized
  slots (0 through 15). Mutex and write guards check ownership by thread identity;
  explicit read guards register readers. Release explicit locks yourself.
  Try-lock functions return bool. rwlock_add returns the new checked value.
- once_set returns whether it initialized; once_call invokes the named int
  initializer once and returns its published value, even to other callers.
  once_get traps on an empty slot. Barrier parties (1 through 65) are fixed
  on first use; it is reusable, and only the last arrival returns true.
- condvar_wait releases the owned mutex and reacquires it before returning.
  Always use a predicate in a loop. Notifications target registered waiters;
  notify_one returns success and notify_all returns the number notified.
- Each channel is a 16-message bounded multi-producer/multi-consumer FIFO
  of int. Send returns false on closure; try_send also returns false if full.
  Receive returns Result<int,int>: Err(1) is empty (try), Err(2) is closed
  and drained. Closing prevents further sends but preserves queued messages.
- Arc owns an immutable scalar, including a slot number if desired; explicit
  clone/drop track strong references and downgrade/weak_clone/weak_drop track
  weak references. weak_upgrade returns a new strong reference, or zero if
  expired. Generation and kind checks prevent stale handles; copying a raw
  handle does not retain it. Release exactly one reference per clone.
- The native text arena and vector heap budget use atomic reservations.
  Workers may allocate their own checked vectors and text, but arbitrary
  heap pointers, borrowed references, arbitrary Rust guards, shared file/stream
  state and arbitrary Send/Sync objects are not transferable. There is no
  Rust panic/poisoning model or automatic generic RAII. Native synchronization
  is effectful and is not supported in native source locks.
  A blocked thread spins briefly, yields, and then sleeps in the kernel until
  the state it waits for changes. Lock waiters give way early, while channel
  waiters (and, on Linux, barrier and condvar waiters) spin longer. Reads of an int or bool Arc take no lock. Fairness and deadlock
  freedom are not guaranteed.

Build and run [the native sync demonstration](../../examples/native/sync.mika) with
`astra native examples/native/sync.mika -o sync.exe` on Windows or choose
the Linux x86-64 target. It checks two concurrent counter workers, reusable
barriers, condition notifications, FIFO communication, reference lifetimes
and post-join results.

### Measured speedup

[compare.py](../../scripts/benchmarks/threads/compare.py) compares the code generated before and after worker reuse, sleeping waits and the accompanying code generation work. Each figure is the old median time divided by the new one over nine samples. These microbenchmarks isolate single operations, so whole programs gain less. Building text on every call barely changed. The Windows compilers were dev builds, which matters mainly for the hosted `@task` row.

| Workload | Linux (WSL2) | Windows |
| --- | ---: | ---: |
| 2,000 sequential spawn and join | 523× | 411× |
| 400 batches of four short workers | 50.5× | 76.3× |
| Uncontended mutex | 36.3× | 4.68× |
| Mutex contended by four threads | 19.5× | 2.36× |
| Arc clone and read with RwLock read | 23.3× | 4.99× |
| Channel round trips | 9.23× | 3.53× |
| Condvar handoff | 14.2× | 6.20× |
| Barrier with four threads | 3.01× | 2.52× |
| 3,000 hosted `@task` jobs | 2.90× | 4.45× |
| Recursive calls | 2.28× | 2.27× |
| Integer loop | 2.97× | 2.98× |
| Vector push | 2.11× | 1.72× |
| Vector read and write | 1.47× | 1.46× |
| Integer loop in a program that makes text | 1.59× | 1.84× |
| Text built on every call | 1.09× | 1.00× |

Raw receipts: [Linux](../benchmarks/native-threads-linux-2026-12-30.json), [Linux repeat](../benchmarks/native-threads-linux-repeat-2026-12-30.json), [Windows](../benchmarks/native-threads-windows-2026-12-30.json) and [Windows repeat](../benchmarks/native-threads-windows-repeat-2026-12-30.json).

## Checked scoped synchronization owners

Direct AOT also accepts named imports mutex_guard, rwlock_read_guard,
rwlock_write_guard, Arc and spawn_arc. A guard constructor must initialize a
local binding. The compiler inserts its trusted unlock on normal lexical
exit, including early return, loop exit and Result propagation. A guard is
not copyable, borrowable or transferable to another function or worker.
Use drop(owner) in its declaring scope for an explicit early release.
Mutex and RwLock write guards support get() and set(int); read guards only
support get(). Mutex guard wait(cond_slot) releases and reacquires the same
mutex with a registered notification; always recheck the predicate in a loop.
These guards cannot be released via the manual slot-based unlock API.

Arc<int>, Arc<bool>, Arc<string>, Arc<Vec<int>> and Arc<Vec<bool>> own
immutable payloads in a separate
reference-counted registry of 64 allocation slots. Initialize with
an explicit Arc<T> local type and Arc::new(value). Calling clone() directly
into a fresh local adds a strong reference; both owners independently release
at scope exit. get() reads the payload. String data has process lifetime in
the existing checked immutable arena; the Arc registry slot itself is
reclaimed after the last strong owner. Vector payloads consume the original
checked vector (which cannot be used again until reinitialized), expose only
len(), get(index), and indexing, and release the actual native allocation at
the last strong owner. No mutable or borrowed vector handle can escape the
Arc registry. Other payload types are rejected.

A named worker with exactly one matching Arc<T> parameter and int return
may receive an additional strong reference via spawn_arc(owner, worker).
The parent retains its own reference; the worker automatically releases its
reference on normal exit. Arbitrary function/closure transfer, moving guards,
typed Weak<T>, generic mutable Mutex<T> payloads, generic trait dispatch, and
panic unwinding/poisoning are not yet supported.

[Runnable scoped-owner example](../../examples/native/sync-owners.mika).

## One program for four backends

Use named functions from `@atomic` and `@sync`. Each run has a fresh bank. Workers in the same run share cells. Call `join` on each worker before reading the final value. Generic Rust library types have a separate API.

[atomic_extended.mika](https://github.com/liy77/mikasa/blob/main/examples/native/atomic_extended.mika) · [sync-owners.mika](https://github.com/liy77/mikasa/blob/main/examples/native/sync-owners.mika)

To distribute the example with checked ownership, build a source package with `--owned`. Astra checks the package again at run time. Expect `42` followed by `22`.

```sh
astra build --owned examples/native/thread_channel.mika -o channel.ast
astra run --owned channel.ast
```
