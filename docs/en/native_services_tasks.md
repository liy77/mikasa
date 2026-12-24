# @async and @task - Native tasks and promises

[Português (Brasil)](../pt-br/native_services_tasks.md)

Native task workers execute real bounded background jobs on host OS threads. They can overlap each other while the Mikasa program continues. Use `@async`, `@task` or `@tasks` (canonical `native_tasks`) interchangeably. A task has one checked handle and a terminal outcome. A promise has a manually resolved or rejected outcome, and does not allocate an OS worker.

This is **not** a general executor for arbitrary user functions, closures, futures, goroutines or a reusable worker pool. The supported jobs are independently asynchronous timers, bounded integer sums, and FNV-1a byte hashes. Unlike synchronous fallback or simulated concurrency, each background job really runs in its own bounded, dynamically created host thread. Promise settlement is synchronous; promises represent completion signals rather than thread creation.

For futures and promises in the Rust transpiler, see [Rust async with Tokio](async-rust.md). For native syntax, see [Native async/await](native-async-syntax.md).

## Run the example

The [full runnable fixture](../../examples/native/task_workers.mika) creates overlapping real timer workers, proves independent cancellation and capacity, computes a sum and hash of a copied Buffer, settles two independent promises, races and waits for tasks, and closes resources.

```sh
astra run examples/native/task_workers.mika
astra run --owned examples/native/task_workers.mika
astra jit examples/native/task_workers.mika
astra native-services examples/native/task_workers.mika
mikasa vm native-services examples/native/task_workers.mika
```

Supported on Astra VM, owned VM, Cranelift JIT (when enabled) and real x86-64 PE/ELF AOT with the checked service host. AOT machine code submits jobs to an actual native host, not a VM interpreter fallback or Rust transpilation. For ELF via WSL the workers belong to the Windows service host. See [native services](native-services.md).

## Task objects

| Method | Meaning |
| --- | --- |
| `Task::sleep(ms: int, value: int) -> Task` | Nonblocking submission of a timer (0..60000 ms), returns supplied value on completion |
| `Task::sum(first: int, last: int) -> Task` | Inclusive signed sum, at most 10,000,000 items; rejects overflow with -3 |
| `Task::hash(data: Buffer) -> Task` | FNV-1a 64-bit hash of a copied byte snapshot, returns signed i64 bit pattern; not cryptographic |
| `Task::race(first: Task, second: Task, timeout_ms: int) -> int` | 1 or 2 for the first terminal input observed, 0 for timeout; ties choose the lower index |
| `Task::all(first: Task, second: Task, timeout_ms: int) -> int` | 1 when both terminal, 0 timeout; cancellation and rejection count as terminal |
| `Task::setWorkerLimit(limit: int) -> int` | 1 on success, limit 1..16; -7 if reducing below the current number of live workers |
| `Task::workerLimit() -> int` | Current OS-worker limit, default 8 |
| `Task::activeWorkers() -> int` | OS threads not yet finished, not the number of handles |
| `Task::liveCount() -> int` | Registered handles, including terminal tasks and pending promises |
| `status() -> int` | Task state (see table), or error |
| `valid() -> bool` | True for a registered handle, even terminal |
| `wait(timeout_ms: int) -> TaskResult` | Wait for one task or timeout; result includes state and signed value |
| `cancel() -> int` | 1 if transitioned from pending to cancelled; 0 if already terminal |
| `close() -> int` | 1: cancels if pending, joins worker, releases handle |
| `await_task(task: Task) -> TaskResult` | Checked wait with bounded 60000 ms deadline |

`TaskResult { status: int, value: int }` uses:

| Status | Value |
| ---: | --- |
| 0 | Pending or wait timeout; value 0 |
| 1 | Completed; exact signed value |
| 2 | Cancelled; value 0 |
| 3 | Rejected; negative error code in value |
| Negative | Invalid input/handle/resource error; value 0 |

```mika
import { Task, TaskResult, Promise, await_task } from @task
func main() {
    timer = Task::sleep(100,99)
    sum = Task::sum(1,100)
    result = sum.wait(3000)
    println(result.status == 1 && result.value == 5050)
    elapsed = await_task(timer)
    println(elapsed.status == 1 && elapsed.value == 99)
    println(Task::all(timer,sum,0) == 1)
    timer.close()
    sum.close()

    promise = Promise::pending()
    future = promise.task()
    println(promise.resolve(42) == 1)
    settled = future.wait(0)
    println(settled.status == 1 && settled.value == 42)
    future.close()
}
```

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

## Raw API and descriptor ABI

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
| 972 | `task_active_workers()` | Live OS threads |
| 973 | `task_worker_limit()` | Current limit |
| 974 | `task_live_count()` | Registered handles |
| 975 | `task_reject(handle: int, code: int)` | 1 transitioned, 0 terminal |

## Limits, cancellation, errors

Each execution owns at most 64 registered handles (tasks + promises) and 16 active worker threads, default 8. Workers are created on submission and joined on close or reaped after finishing. Saturation returns -11 immediately: no hidden unbounded task queue. Threads use 256 KiB requested stack size; workers never receive raw pointers or access the live byte bank. Hash input is copied (bank maximum 1 MiB) before submission, so mutating/freeing the original Buffer cannot alter an in-flight result. Timer workers sleep on a condition variable and wake immediately on cancellation; CPU jobs check cancellation every 4096 iterations. Cancel marks terminal state immediately; close also joins the worker. No force-killing, process execution, or unsafe shared memory.

| Error | Meaning |
| ---: | --- |
| -1 | OS thread creation or worker failure (worker panic is rejection) |
| -2 | Unknown or closed handle |
| -3 | Invalid timeout (outside 0..60000), range, limit, rejection code or sum overflow |
| -7 | Operation invalid for this handle/state (e.g. resolving a worker or reducing below live threads) |
| -11 | Handle/worker resource limit |

Invalid byte-bank ranges trap before access. All waits 0..60000 ms; 0 is nonblocking observation. Promise waits can time out if no code settles them. The task runtime never invokes a user function; existing native [sync](concurrency.md) provides separate named worker APIs where supported.
