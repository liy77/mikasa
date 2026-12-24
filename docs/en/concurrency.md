# Atomic and sync standard libraries

[Português (Brasil)](../pt-br/concurrency.md)
Mikasa exposes real Rust standard-library concurrency primitives in its
**Rust-transpiled backend**, and a bounded hardware-atomic bank in the
**Astra direct-native backend** on Linux and Windows x86-64. No VM counter
or ordinary integer is substituted for an atomic. The generated Rust
library crates use only Rust's standard library (no third-party packages).

| Module | Exports |
| --- | --- |
| `atomic` | `AtomicInt` (`AtomicI64`, matching Mikasa `int`), `AtomicUInt` (`AtomicU64`), `AtomicBool`, signed and unsigned 8/16/32/64-bit/platform-size atomic types, `Ordering`, `fence`, `compiler_fence` |
| `sync` | `Arc`, `Weak`, `Mutex`, `RwLock` and their guards, poisoning and try-lock results, `Barrier`, `Condvar`, `Once`, `OnceLock`, `channel`, `sync_channel`, channel sender/receiver/error types, `mpsc`, `thread`, `spawn`, `spawn_with`, `JoinHandle`, `Thread`, `current`, `yield_now` |

The numeric atomics provide the Rust methods `new`, `load`, `store`,
`swap`, `fetch_add`, `fetch_sub`, bitwise fetch operations,
`compare_exchange` and `compare_exchange_weak`. Operations take explicit
`Ordering` values: `Relaxed`, `Acquire`, `Release`, `AcqRel`,
`SeqCst`. Use valid orderings for each method; Rust enforces the method's
ordering constraints (some invalid orderings panic). Read-modify-write
addition/subtraction wraps as in Rust.

```mikasa
import { AtomicInt, Ordering } from atomic
import { Arc, spawn_with } from sync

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

| Backend | Support |
| --- | --- |
| Rust transpilation | Real Rust atomics, sharing, threads and synchronization on supported host targets |
| Astra VM / bytecode | Explicitly rejected |
| Astra direct native on Linux/Windows x86-64 | Named atomic bank functions below; no Rust types or native thread spawning |
| Astra JIT | Explicitly rejected |
| Checked ownership / source package | Explicitly rejected |

Ordinary Rust ownership and `Send`/`Sync` checking applies to this host-backed
surface; it is not a checked Astra heap or a static proof of deadlock freedom.
No support for concurrency is implied by `mikasa check` alone. The existing
capability checker continues to treat new opaque host calls as unverified.

Bare module names `atomic` and `sync` are reserved; a project-local module with
the same filename must be imported through an explicit file path.


## Direct-native atomic bank (ELF and PE, x86-64)

The AOT compiler supports seven named functions from `atomic`, with the same
low-level functions also available in the Rust-transpiled backend:

| Function | Semantics |
| --- | --- |
| `atomic_load(index: int) -> int` | Load the current value |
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
non-executable storage. Every operation uses sequentially consistent
ordering: a fenced aligned load, implicit-LOCK x86-64 `XCHG`,
`LOCK XADD`, `LOCK CMPXCHG` or `MFENCE`. No untyped pointers or
addresses escape to Mikasa code. Invalid indices terminate the process
with a diagnostic. Do not assign the same cell index to unrelated
subsystems.

```mikasa
import { atomic_load, atomic_store, atomic_fetch_add } from atomic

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

This is an intentionally small hardware-atomic ABI, **not native thread
support**. It does not expose the Rust `AtomicInt` objects, `Arc`, mutexes,
locks, channels, user-specified memory orderings, or arbitrary shared
allocation. The existing checked native reference ABI copies scalar
arguments in and out, and the checked heap uses exclusive owners; neither
is a valid general-purpose shared pointer ABI. Supporting native threads and
synchronization types requires an explicit thread ABI, shared ownership,
runtime allocation/lifetime guarantees and target-specific thread APIs.
Those imports are still rejected rather than silently emulated. VM, JIT,
checked ownership packages and native source locks do not support this
AOT bank. Atomic reads, writes and fences are conservatively effectful
and are not permitted in a `Pure` function.
