# Native async syntax

[Português (Brasil)](../pt-br/native-async-syntax.md)

Astra's native task runtime starts real bounded workers without transpiling the program into Rust. This syntax is **hot-task delegation**, not a general-purpose coroutine compiler: a call to this supported `async func` immediately starts an independent task and returns its handle. Multiple calls can overlap before any await.

```mika
import { Task, TaskResult, await_task } from @async

async func TaskResult delay(ms: int, value: int) {
    return await Task::sleep(ms,value)
}

func main() {
    first = delay(500,11)
    second = delay(500,22)
    a = await first
    b = second.await
    println(a.status == 1 && a.value == 11)
    println(b.status == 1 && b.value == 22)
    first.close()
    second.close()
}
```

`await task` and `task.await` evaluate the Task expression once, and perform the same checked operation as `await_task(task)` / `task.wait(60000)`. They return `TaskResult { status: int, value: int }`, not just the integer result. The current thread waits for completion; other workers continue independently. For another deadline, write `task.wait(timeout_ms)`. Status `0` means still pending/timeout, `1` fulfilled, `2` cancelled, `3` rejected (negative application error in `value`), and negative status means an invalid handle or runtime error. On timeout, a subsequent wait remains possible. Always close task handles after use. Promises expose a Task through `.task()`.

The only admitted native `async func` declaration shape is a top-level, nongeneric function returning `TaskResult`, with one explicit `return await Task::sleep(...)`, `Task::sum(...)` or `Task::hash(...)` (postfix await also allowed). Constructor arguments may be parameters, integer literals, or pure scalar arithmetic; arbitrary calls, extra statements, closures, async methods, arbitrary coroutine suspension/resumption, and async main are not supported. The compiler changes the declaration's actual return type to `Task` and forwards the constructor without waiting, which preserves real task overlap. Use explicit `Task` factories or `Task::all`/`Task::race` for more involved composition. `await` in verified capability declarations is conservatively rejected until its effects are supported by the verifier. The Rust-transpiling Tokio async backend is a separate model; these native Task handles are not Rust futures.

See [tested overlap, rejection and cancellation fixture](https://github.com/liy77/mikasa/blob/main/examples/native/task_await_syntax.mika).

[Português](../pt-br/native-async-syntax.md)
