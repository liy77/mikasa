# Explicit effects: @effect

[Português (Brasil)](../pt-br/native-effect.md)

The built-in `@effect` library makes integer-valued outcomes, recovery, cleanup results, retry policies and monotonic deadlines explicit. It takes inspiration from the [Effect learning path](https://effect.website/docs/v4/onboarding): errors and recovery should be visible in the program. This is Mikasa's small synchronous result-and-policy API, not the TypeScript Effect runtime or a port of its generic lazy `Effect<A,E,R>` type.

## 1. Create an outcome

An `EffectResult` contains three integers: `status`, `value` and `cleanupStatus`. Both status fields must be zero for `ok()` to return true. A failure code is explicit data, not an exception; `Effect::fail(0)` normalizes the code to -1 so requesting failure never creates success.

```mikasa
import { Effect } from @effect

func main() {
    success = Effect::succeed(42)
    failure = Effect::fail(7)
    from_status = Effect::fromStatus(0, 25)
    println(success.ok())
    println(failure.status)
    println(from_status.value)
}
```

Output: `true`, `7`, `25`. A failed outcome has value zero. The status convention here is specific to Effect: convert the result of another API according to that API's own status contract before wrapping it.

## 2. Compose, fail and recover

Use `andThen(next)` to combine two already obtained outcomes: if the first is successful, the second becomes the result; otherwise the first failure survives. Use `recover(fallback)` to replace a failed operation with a fallback, but not to discard a cleanup failure. A successful first outcome remains unchanged by recover.

```mikasa
import { Effect } from @effect

func main() {
    failed = Effect::fail(7)
    fallback = Effect::succeed(42)
    chained = failed.andThen(fallback)
    recovered = failed.recover(fallback)
    println(chained.status)
    println(recovered.ok())
    println(recovered.value)
}
```

Output: `7`, `true`, `42`. The arguments are evaluated before calling either method. Unlike a lazy Effect pipeline, `andThen` does not prevent a side effect in an argument from running. If an operation must only run after success, use an ordinary `if first.ok()` branch and execute the next operation inside it. The interactive **Outcomes** lab above runs these same constructors and methods in WebAssembly.

## 3. Keep cleanup failures visible

Call a resource's own close or release method yourself, then record that status using `withCleanup(status)`. This preserves the original operation status and the first nonzero cleanup status. A cleanup failure makes `ok()` false even if the operation succeeded; `recover` does not erase it.

```mikasa
import { Effect } from @effect

func main() {
    operation = Effect::succeed(42)
    cleanup = operation.withCleanup(-5)
    again = cleanup.withCleanup(-6)
    attempted = again.recover(Effect::succeed(99))
    println(attempted.status)
    println(attempted.cleanupStatus)
    println(attempted.ok())
}
```

Output: `0`, `-5`, `false`. The negative values demonstrate reporting a cleanup status, not actually closing a file or connection. The laboratory's **Cleanup** tab lets you inspect the same behavior; change the first cleanup to zero to see the next nonzero status preserved. This API does not install automatic finalizers, scope unwinding or an exception handler.

## 4. Decide whether to retry

`RetryPolicy::exponential(attempts, initial_ms, max_ms)` builds a bounded policy. Attempts include the initial call and are numbered from 1. The delay before retrying doubles after each failed attempt, capped at the supplied maximum. A policy must contain 1–64 attempts, nonnegative delays and `0 <= initial_ms <= max_ms <= 60000`. Invalid policy parameters produce an invalid object, not silently adjusted bounds.

```mikasa
import { Effect, RetryPolicy } from @effect

func main() {
    failed = Effect::fail(7)
    policy = RetryPolicy::exponential(4, 100, 250)
    for attempt in 1..5 {
        println(policy.shouldRetry(attempt, failed))
        println(policy.delayMs(attempt))
    }
}
```

The policy delays are 100, 200, 250 and -1 ms. Retry decisions are true for attempts 1–3, false at attempt 4. A successful operation or an outcome with a cleanup error is never eligible for retry. `delayMs` only calculates a delay; it doesn't wait or launch another attempt. The caller chooses which errors are transient, performs the operation anew and waits between attempts if appropriate. Repeating a non-idempotent write can duplicate effects. The **Retry policy** lab evaluates every row using the compiled policy, without making network requests or executing retries.

## 5. Give operations a time budget

`Deadline::after(ms)` uses the real monotonic clock, not wall-clock calendar time. It accepts 0–60000 ms; `remainingMs()` returns a nonnegative duration, or -1 for invalid input. `expired()` is true only for a valid deadline whose remaining time is zero. A deadline of zero is immediately expired.

```mikasa
import { Deadline } from @effect

func main() {
    now = Deadline::after(0)
    invalid = Deadline::after(-1)
    println(now.expired())
    println(invalid.valid())
    println(invalid.remainingMs())
}
```

Output: `true`, `false`, `-1`. The **Deadline** lab uses the browser's actual monotonic performance clock through the same deadline arithmetic as native Mikasa. It is not a simulated cancellation timer.

Pass a remaining budget to an operation that supports a timeout. The `@async` task API, for example, has a timed wait and explicit cancellation. A deadline alone does not stop a task, interrupt arbitrary code or start a scheduler.

```mikasa
import { Effect, Deadline } from @effect
import { Task } from @async

func main() {
    task = Task::sleep(10, 42)
    budget = Deadline::after(500)
    completed = task.wait(budget.remainingMs())
    if completed.status != 1 {
        _cancelled = task.cancel()
    }
    closed = task.close()
    mut cleanup = closed
    if closed == 1 { cleanup = 0 }
    if completed.status == 1 {
        reported = Effect::succeed(completed.value).withCleanup(cleanup)
        println(reported.ok())
    } else {
        reported = Effect::fail(completed.status).withCleanup(cleanup)
        println(reported.ok())
    }
}
```

This example explicitly closes the task and cancels an unfinished operation. On a system that finishes the task within the budget it reports true. Task status 1 is fulfilled and Task.close() returns 1 on success, so the close code is normalized to Effect's zero-success convention. For the complete task contract and actual concurrency, see [Async / await, tasks and promises](native_services_tasks.md).

## API reference

| Type | Constructor or method | Meaning |
| --- | --- | --- |
| `Effect` | `succeed(value)` | Construct successful integer value |
| `Effect` | `fail(status)` | Construct failure; normalize zero to -1 |
| `Effect` | `fromStatus(status,value)` | Status zero becomes success, otherwise failure |
| `EffectResult` | `ok()` | Both status fields equal zero |
| `EffectResult` | `andThen(next)` | Return next if current succeeds, otherwise current |
| `EffectResult` | `recover(fallback)` | Recover operation failure, but never a cleanup failure |
| `EffectResult` | `withCleanup(status)` | Preserve first nonzero explicit cleanup status |
| `RetryPolicy` | `exponential(attempts,initial_ms,max_ms)` | Construct bounded backoff policy |
| `RetryPolicy` | `valid()` | Parameters within supported bounds |
| `RetryPolicy` | `shouldRetry(attempt,result)` | Failed non-final attempt without cleanup failure |
| `RetryPolicy` | `delayMs(attempt)` | Calculated delay or -1 |
| `Deadline` | `after(ms)` | Construct a monotonic deadline |
| `Deadline` | `valid()` / `expired()` | Validity and expiry checks |
| `Deadline` | `remainingMs()` | Remaining budget or -1 |

Astra VM, checked VM, service-backed native and the generated Rust backend share the same outcome and policy semantics. The monotonic clock uses a host service in Astra; the Rust backend uses its native monotonic clock. Run native code using `mikasa run --services main.mika`. The interactive lab executes the same Rust implementation compiled to WebAssembly, with the browser providing the monotonic clock. It generates readable Mikasa examples but does not execute arbitrary text as a general language compiler. This initial API does not provide a generic effect type, dependency injection, lazy pipelines, automatic resource finalizers, structured concurrency or arbitrary coroutine callbacks. The official [Effect documentation](https://effect.website/docs/) explains those more expansive concepts independently.
