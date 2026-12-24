# Async / await — Rust and Tokio

[Português (Brasil)](../pt-br/async-rust.md)

Mikasa's Rust backend compiles async functions to real Rust futures and runs
them on Tokio's multithreaded runtime. It does not lower them to blocking
threads or require a handwritten Rust entry point. An async program receives
the Tokio Cargo dependency (with runtime, macro, timer, sync, networking,
filesystem and I/O features) and a single runtime entry point automatically.
Synchronous programs that do not use async do not acquire this dependency.

This guide describes the **Rust backend**. The Astra VM, JIT and native
compiler have their own async support and restrictions.

## Declare a future and await it

An async function starts with `async func`; its return type is the value that
awaiting the future produces. Calling an async function constructs a future.
It is not run until polled, just as in Rust.

```mika
async func int calculate(n: int) {
    await sleep(20)
    return n * 2
}

async func main() {
    result = await calculate(21)
    println!("${result}")

    other = calculate(10).await
    println!("${other}")
}
```

Both prefix `await expression` and postfix `expression.await` are supported.
Prefix await takes a future atom and its calls, namespace paths, indexing
and member access; arithmetic following it remains outside the future.
To read a property or method on the awaited **result**, parenthesize the
await: `(await request()).unwrap()` or use `request().await.unwrap()`.
An async block, including `async move { ... }`, also constructs a future.
Prefer an explicit `return` when an async block must yield a value.

Use `async func int main()` to return an exit code. Top-level async statements
can use the implicit entry point instead; do not combine a user main and
top-level executable statements. A normal synchronous function cannot await
a Rust future; mark the function async.

## Runtime builtins

The following free names are implicit async builtins. Qualify user-defined
functions or methods when they have the same name.

| Mikasa | Behavior |
| --- | --- |
| `sleep(ms)` / `await sleep(ms)` | Suspends until the Tokio timer expires. |
| `yield_now()` / `await yield_now()` | Yields to the scheduler without blocking a thread. |
| `spawn(future)` | Schedules a task and returns a Tokio join handle. |
| `spawn({ ... })` | Schedules an async move block. |
| `timeout(ms, future)` | Awaits a future with a timer; returns a Rust `Result`. |
| `join!(a, b, ...)` | Concurrently polls futures in the enclosing task and returns their values as a tuple. |
| `select!(...)` | Tokio's select macro; polls branches and completes the selected branch. Use the parentheses shown below. |

The historical bare forms of sleep, yield and timeout implicitly await.
Explicit prefix await or a direct postfix `.await` on those same calls also
await exactly once. Milliseconds are converted to `u64` with a checked
conversion; a negative value or a value that cannot fit is rejected at
runtime instead of wrapping to an enormous delay.

Tasks scheduled with spawn must satisfy Rust's `Send + 'static`
requirements. Awaiting a join handle returns a Rust `Result`, not just
the task's value; cancellation or panic is an error. A timeout expires by
dropping its inner future; if the inner future is a join handle, dropping
the handle does not cancel the spawned task. Use Tokio's handle abort API
when actual task cancellation is needed. CPU-bound synchronous functions,
filesystem calls and other blocking APIs are not magically asynchronous.

## Real concurrent tasks

The following example uses a barrier as an actual concurrency check.
Each worker waits for the other, so sequential execution cannot pass.
The five-second deadline bounds the test.

```mika
async func int worker(gate: &tokio::sync::Barrier, n: int) {
    await gate.wait()
    await sleep(5)
    return n
}

async func int delayed(ms: int, value: int) {
    await sleep(ms)
    return value
}

async func int main() {
    gate = tokio::sync::Barrier::new(2)
    result = timeout(5000, async {
        (left, right) = join!(worker(&gate, 20), worker(&gate, 22))
        return left + right
    })
    if result.unwrap() != 42 { return 1 }

    task = spawn({
        value = 40
        await yield_now()
        await sleep(5)
        return value + 2
    })
    answer = (await task).unwrap()
    if answer != 42 { return 2 }

    winner = select!(
        first = delayed(0, 42) => first,
        second = delayed(30000, 0) => second,
    )
    if winner != 42 { return 3 }

    await sleep(0)
    sleep(0).await
    println!("async Tokio: 42")
    return 0
}
```

Compile the example using the Rust backend:

```sh
mikasa build examples/mikasa/async_tokio_concurrent.mika
cd dist/rust
cargo run
```

Expected output: `async Tokio: 42`. Tokio is added to the generated manifest;
an existing user-selected Tokio version/source is retained while required
features are enabled. A Tokio-compatible dependency must be available to
Cargo. The example is intentionally Rust-specific because it uses a Tokio
barrier directly.

## Task and Promise classes

Import `Task`, `TaskResult`, `Promise`, and `await_task` from `@async`
(also `@task` or `@tasks`). The Rust backend bundles a local
`mikasa_native_tasks` crate backed by one real Tokio timer/runtime pool.
The scalar task interface is shared with Astra; a Task or Promise is a
copyable, process-local handle, not ownership. Closing invalidates every
alias. Always close handles when finished.

| Method | Behavior |
| --- | --- |
| `Task::sleep(ms,value)` | Schedule a timer that produces an integer. |
| `Task::sum(first,last)` | Checked inclusive integer sum (at most 10 million items). |
| `Task::hash(data)` | FNV-1a signed 64-bit hash of a copied byte snapshot. Rust accepts byte slices, byte vectors or UTF-8 strings, up to 16 MiB. Astra accepts its Buffer class. |
| `Task::race(first,second,ms)` | Wait for first observed terminal task; returns 1 or 2, 0 on deadline. |
| `Task::all(first,second,ms)` | Wait for both to reach a terminal state; 1 or 0 on deadline. |
| `Task::setWorkerLimit(n)` | Set 1–16 active jobs (default 8); 1 on success, -7 if below active count. |
| `Task::activeWorkers()`, `workerLimit()`, `liveCount()` | Current active jobs, limit and live handles. |
| `Promise::pending()` | Create manually settled promise without a worker. |
| `promise.task()` | Copy a Task alias that references the same promise. |
| `promise.resolve(value)`, `promise.reject(code)` | Settle once (reject code must be negative); 1 transitioned, 0 already terminal. |
| `task.status()`, `promise.status()` | 0 pending, 1 complete, 2 cancelled, 3 rejected; negative errors. |
| `task.valid()`, `promise.valid()` | Check that the handle exists. |
| `task.wait(ms)`, `promise.wait(ms)` | Blocking portable wait; returns TaskResult. |
| `await_task(task)` | Blocking portable wait for at most 60 seconds. |
| `task.cancel()`, `promise.cancel()` | Transition pending to cancelled; 1 changed, 0 already terminal. |
| `task.close()`, `promise.close()` | Cancel if needed and invalidate aliases; returns 1, or a negative error. |
| `await task`, `task.await`, `await task.waitAsync(ms)` | Nonblocking Rust awaits using Tokio notifications. `waitAsync` is Rust-specific; the direct await deadline is 60 s. |

`TaskResult` contains integer fields `status` and `value`. A fulfilled
task has status 1 and its result; a rejected task has status 3 and the
negative rejection code. Pending/timeout, cancellation and invalid
handles have value 0. Negative operation codes: -1 runtime/worker
failure, -2 stale or invalidated handle, -3 invalid argument, -7 wrong
state, -11 resource limit. Maximum 64 live handles; delays/deadlines
are 0–60,000 ms. Sum overflow rejects with -3. The Tokio runtime pool
has two background worker threads; the active-job limit is a separate
resource cap, not the number of threads.

For new Rust async code prefer await instead of blocking wait/race/all,
especially when a promise will be resolved on the same Tokio executor.
Use `join!` and `select!` with actual task futures or async block wrappers
for nonblocking composition. Closing a cancelled worker waits only until
its timer or bounded CPU chunk is cancelled. These are scalar operations;
arbitrary native callbacks and arbitrary generic return types are not
provided by this shared Task/Promise layer. For generic Rust futures use
ordinary async functions and Tokio spawn/join.

The following Rust example uses a real promise resolved by a separate task,
as well as cancellation, race/all and asynchronous task results.

```mika
import { Task, Promise, await_task } from @async

async func int main() {
    if Task::setWorkerLimit(2) != 1 { return 1 }
    slow = Task::sleep(30000, 9)
    fast = Task::sleep(10, 42)
    extra = Task::sleep(1, 0)
    if extra.status() != -11 { return 2 }
    if Task::race(slow, fast, 5000) != 2 { return 3 }
    done = await fast
    if done.status != 1 || done.value != 42 { return 4 }
    if await_task(fast).value != 42 { return 16 }
    if slow.cancel() != 1 { return 5 }
    if Task::all(slow, fast, 5000) != 1 { return 6 }
    if slow.close() != 1 || fast.close() != 1 { return 7 }

    p = Promise::pending()
    alias = p.task()
    if p.wait(0).status != 0 || p.reject(0) != -3 { return 17 }
    job = spawn({
        await sleep(10)
        return p.resolve(81)
    })
    result = await alias
    if result.status != 1 || result.value != 81 { return 8 }
    resolved = (await job).unwrap()
    if resolved != 1 || p.resolve(0) != 0 { return 9 }
    if p.close() != 1 || alias.status() != -2 { return 10 }

    rejected = Promise::pending()
    if rejected.reject(-71) != 1 { return 11 }
    failure = await rejected.task()
    if failure.status != 3 || failure.value != -71 { return 12 }
    rejected.close()

    work = Task::sum(1, 100)
    total = await work
    if total.value != 5050 || total.status != 1 { return 13 }
    work.close()

    hash = Task::hash("abc")
    hashed = await hash.waitAsync(5000)
    if hashed.status != 1 || hashed.value != -1792535898324117685 { return 14 }
    hash.close()
    if Task::activeWorkers() != 0 || Task::liveCount() != 0 { return 15 }
    println!("Tokio Task and Promise: 42")
    return 0
}
```
