# Atomic and sync standard libraries

[Português (Brasil)](../pt-br/concurrency.md)
Mikasa now exposes real Rust standard-library concurrency primitives in its
**Rust-transpiled backend**. Build/run with Mikasa and Cargo; neither a VM
counter nor an ordinary integer is substituted for an atomic. The generated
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
| Astra direct native and JIT | Explicitly rejected |
| Checked ownership / source package | Explicitly rejected |

Ordinary Rust ownership and `Send`/`Sync` checking applies to this host-backed
surface; it is not a checked Astra heap or a static proof of deadlock freedom.
No support for concurrency is implied by `mikasa check` alone. The existing
capability checker continues to treat new opaque host calls as unverified.

Bare module names `atomic` and `sync` are reserved; a project-local module with
the same filename must be imported through an explicit file path.
