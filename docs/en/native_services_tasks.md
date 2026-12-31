# Async / await, tasks and promises (@async)

[Português (Brasil)](../pt-br/native_services_tasks.md)

Use `async func`, `await` and the `Task` and `Promise` classes from `@async`. The same Mikasa source runs in Astra and the Rust backend; neither importing Tokio nor changing syntax is required. `@task` and `@tasks` are aliases of the same library.

## Getting started

Tasks start immediately. Create several before awaiting to overlap their work. The `async func TaskResult` below delegates a task without waiting; `await task` and `task.await` return a `TaskResult` containing status and value. There is no need to import `await_task`.

```mika
// Real tasks start immediately, so both timer workers can be pending together.
import { Task, TaskResult, Promise } from @async

async func TaskResult timer(ms: int, value: int) {
    return await Task::sleep(ms,value)
}

async func main() {
    Task::set_worker_limit(2)
    first = timer(500,11)
    second = timer(500,22)
    println(first.status() == 0 && second.status() == 0 && Task::active_workers() == 2)
    a = await first
    b = second.await
    println(a.status == 1 && a.value == 11)
    println(b.status == 1 && b.value == 22)
    first.close()
    second.close()
    promise = Promise::pending()
    promise.reject(-77)
    failed = await promise.task()
    println(failed.status == 3 && failed.value == -77)
    promise.close()
    cancelled = timer(5000,33)
    cancelled.cancel()
    result = cancelled.await
    println(result.status == 2)
    cancelled.close()
    println(Task::live_count() == 0)
}
```

The complete example above is exercised by VM, JIT, hosted AOT and Rust transpiler tests. Use the same source in every backend:

```sh
mikasa run --backend vm examples/native/task_await_syntax.mika
astra run --owned examples/native/task_await_syntax.mika
mikasa run --backend jit examples/native/task_await_syntax.mika
mikasa run --services examples/native/task_await_syntax.mika
mikasa build --backend rust examples/native/task_await_syntax.mika
```

It prints `true` six times. `mikasa build --backend rust` emits Rust with the required dependencies; run the generated project with Cargo. Astra uses OS workers; the Rust backend automatically uses Tokio. On x86-64 PE/ELF hosted AOT, machine code accesses the native service host. For ELF via WSL the workers belong to the Windows host.

## Compatibility and limits

The portable subset currently includes `async func main()`, immediately started tasks, `async func TaskResult` with a single `return await Task::sleep(...)`, `Task::sum(...)` or `Task::hash(...)`, `await`, `.await`, cancellation, `all`, `race`, promises and capacity management. Await occupies the current thread in Astra, but other workers continue; in Rust, Task await is asynchronous. The default await deadline is 60 seconds; use `wait(ms)` for a custom blocking wait. Hash input is a `Buffer` in Astra and bytes/text in Rust; that input type does not yet have parity. Arbitrary async blocks, async methods, generic coroutine functions, callbacks and goroutines still need Astra support. The Rust backend already supports general futures, but they do not change the portable contract. See [threads and synchronization](concurrency.md) for named workers and their limits.

## Task objects

| Method | Meaning |
| --- | --- |
| `Task::sleep(ms: int, value: int) -> Task` | Nonblocking submission of a timer (0..60000 ms), returns supplied value on completion |
| `Task::sum(first: int, last: int) -> Task` | Inclusive signed sum, at most 10,000,000 items; rejects overflow with -3 |
| `Task::hash(data: Buffer) -> Task` | FNV-1a 64-bit hash of a copied byte snapshot (Astra: Buffer; Rust: bytes or text), returns signed i64 bit pattern; not cryptographic |
| `Task::race(first: Task, second: Task, timeout_ms: int) -> int` | 1 or 2 for the first terminal input observed, 0 for timeout; ties choose the lower index |
| `Task::all(first: Task, second: Task, timeout_ms: int) -> int` | 1 when both terminal, 0 timeout; cancellation and rejection count as terminal |
| `Task::set_worker_limit(limit: int) -> int` | 1 on success, limit 1..16; -7 if reducing below the current number of live workers |
| `Task::worker_limit() -> int` | Current active-job limit, default 8 |
| `Task::active_workers() -> int` | Background jobs still active, not the number of handles |
| `Task::live_count() -> int` | Registered handles, including terminal tasks and pending promises |
| `status() -> int` | Task state (see table), or error |
| `valid() -> bool` | True for a registered handle, even terminal |
| `wait(timeout_ms: int) -> TaskResult` | Wait for one task or timeout; result includes state and signed value |
| `cancel() -> int` | 1 if transitioned from pending to cancelled; 0 if already terminal |
| `close() -> int` | 1: cancels if pending, waits for the job to stop, releases handle |
| `await_task(task: Task) -> TaskResult` | Checked wait with bounded 60000 ms deadline |

`TaskResult { status: int, value: int }` uses:

| Status | Value |
| ---: | --- |
| 0 | Pending or wait timeout; value 0 |
| 1 | Completed; exact signed value |
| 2 | Cancelled; value 0 |
| 3 | Rejected; negative error code in value |
| Negative | Invalid input/handle/resource error; value 0 |



## Promise objects

| Method | Meaning |
| --- | --- |
| `Promise::pending() -> Promise` | A manually settled promise, no background worker |
| `task() -> Task` | Read/wait/cancel/close alias sharing the promise handle |
| `resolve(value: int) -> int` | 1 if pending promise completed; 0 if already terminal |
| `reject(code: int) -> int` | 1 if rejected; code must be negative; 0 if already terminal |
| `status() -> int` / `valid() -> bool` | Same as Task |
| `wait(timeout_ms: int) -> TaskResult` | Same as Task |
| `cancel() -> int` / `close() -> int` | Same as Task |

A settlement occurs exactly once under a shared lock. A completed, rejected or cancelled task's result remains stable until close. Copying a task or promise aliases the same handle; closing any alias invalidates all copies, but cannot close an independently created task. `race` never implicitly cancels losing work. `all` observes terminal states but does not imply successful results; inspect each result. Explicit close is required to reclaim handles; runtime destruction cancels all and joins workers. No per-object RAII, implicit detach, arbitrary callback execution or async I/O scheduling is claimed by this library.

## Raw API and descriptor ABI (Astra)

All arguments and return values are signed int (i64). `task_wait` writes one little-endian i64 at the supplied bank offset only on successful completion or rejection; timeout/cancellation leave that output untouched. `task_select` and `task_all` accept 1..64 handles packed as consecutive little-endian signed i64 values; validate all handles before waiting. The wait uses one absolute monotonic deadline, not one timeout per handle.

| Op | Function | Return |
| ---: | --- | --- |
| 960 | `task_sleep(ms: int, value: int)` | Positive handle |
| 961 | `task_sum(first: int, last: int)` | Positive handle |
| 962 | `task_hash(offset: int, length: int)` | Positive handle; copies bank range |
| 963 | `task_status(handle: int)` | Task state |
| 964 | `task_wait(handle: int, timeout_ms: int, out_offset: int)` | Task state; writes value on 1 or 3 |
| 965 | `task_cancel(handle: int)` | 1 transitioned, 0 terminal |
| 966 | `task_close(handle: int)` | 1 closed |
| 967 | `task_select(offset: int, count: int, timeout_ms: int)` | 1-based terminal index, 0 timeout |
| 968 | `task_all(offset: int, count: int, timeout_ms: int)` | 1 all terminal, 0 timeout |
| 969 | `task_promise()` | Positive promise handle |
| 970 | `task_resolve(handle: int, value: int)` | 1 transitioned, 0 terminal |
| 971 | `task_set_worker_limit(limit: int)` | 1 success |
| 972 | `task_active_workers()` | Active jobs |
| 973 | `task_worker_limit()` | Current limit |
| 974 | `task_live_count()` | Registered handles |
| 975 | `task_reject(handle: int, code: int)` | 1 transitioned, 0 terminal |

## Limits, cancellation, errors

Each execution owns at most 64 registered handles (tasks + promises) and 16 active jobs, default 8. The following thread details refer to Astra. Jobs run on a pool of reused threads. A new thread starts only when every pooled thread is busy, and an admitted job never waits behind another. A job frees its place when its outcome is published. Saturation returns -11 immediately: no hidden unbounded task queue. Threads use 256 KiB requested stack size; workers never receive raw pointers or access the live byte bank. Hash input is copied (checked live bank range) before submission, so mutating/freeing the original Buffer cannot alter an in-flight result. Timer workers sleep on a condition variable and wake immediately on cancellation; CPU jobs check cancellation every 4096 iterations. Cancel marks terminal state immediately; close also waits until the job has stopped. No force-killing, process execution, or unsafe shared memory.

| Error | Meaning |
| ---: | --- |
| -1 | OS thread creation or worker failure (worker panic is rejection) |
| -2 | Unknown or closed handle |
| -3 | Invalid timeout (outside 0..60000), range, limit, rejection code or sum overflow |
| -7 | Operation invalid for this handle/state (e.g. resolving a worker or reducing below active jobs) |
| -11 | Handle/worker resource limit |

Invalid byte-bank ranges trap before access. All waits 0..60000 ms; 0 is nonblocking observation. Promise waits can time out if no code settles them. The task runtime never invokes a user function; existing native [sync](concurrency.md) provides separate named worker APIs where supported.

### Wait for multiple tasks

`Task::race_many([a.id(),b.id(),c.id()], timeout_ms)` accepts 1–64 IDs from Task or Promise.task(). It returns a 1-based index of the first observed terminal state in list order, 0 on timeout, or a negative error. `Task::all_many(ids, timeout_ms)` returns 1 once every task is terminal (including cancellation/rejection), or 0 at timeout. All IDs are validated before selecting an outcome. IDs are aliases, not ownership; neither operation implicitly closes or cancels tasks. [Example](../../examples/native/task_groups.mika).

On x86-64, hosted AOT also accepts text in `Task::hash`, `wait_async(ms)` and a spawned block that sleeps and then settles one promise. Standalone `async` without `@async` is described in [AOT coverage](aot-stdlib-coverage.md).
