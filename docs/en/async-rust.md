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
