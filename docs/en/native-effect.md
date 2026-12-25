# Explicit effects: @effect

[Português (Brasil)](../pt-br/native-effect.md)

Inspired by the typed failure, retry and lifetime concepts of [Effect](https://effect.website/docs/). The initial Mikasa library models explicit integer results and policies, not an implementation of the TypeScript Effect fiber runtime.

```mikasa
import { Effect, RetryPolicy, Deadline } from @effect

func main() {
    attempt = Effect::fail(7)
    policy = RetryPolicy::exponential(4,10,250)
    deadline = Deadline::after(500)
    if policy.shouldRetry(1,attempt) && !deadline.expired() {
        println(policy.delayMs(1))
    }
    recovered = attempt.recover(Effect::succeed(42))
    println(recovered.ok())
}
```

## API

- `Effect::succeed(value)`, `Effect::fail(status)`, `Effect::fromStatus(status,value)` construct `EffectResult`. Success is status zero; a failure requested with zero becomes -1. The result exposes status, value and cleanupStatus integer fields.
- `EffectResult.ok()` checks operation and cleanup statuses. `andThen(next)` keeps a prior failure; `recover(fallback)` replaces a failed operation but never hides an existing cleanup failure. These combine already evaluated outcomes, not callbacks.
- `withCleanup(status)` records the first nonzero explicit cleanup result without replacing the original operation status. Call close/release yourself on success and failure paths. This is not automatic scope or exception unwinding.
- `RetryPolicy::exponential(attempts,initial_ms,max_ms)` validates limits (1–64 attempts, delays 0–60000 ms). `shouldRetry(attempt,result)` is true on failed attempts before the last attempt, except cleanup failures. `delayMs(attempt)` returns bounded exponential backoff or -1 for invalid/retry-exhausted attempts. Caller retries the operation, decides which errors are retryable and sleeps if appropriate; retries are not automatic or necessarily safe for non-idempotent operations.
- `Deadline::after(ms)` records a real monotonic clock deadline (0–60000 ms); `remainingMs()` returns remaining milliseconds or -1 for invalid; `expired()` and `valid()` check status. Pass remaining time to a timeout-aware operation, e.g. a task wait or process capture. This deadline does not cancel, interrupt or preempt arbitrary code.

Astra VM, service-backed native and Rust use the same semantics; only the monotonic clock queries a host service in Astra. Native async tasks are separately available under `@async`. This first API does not provide a generic effect type, dependency injection, lazy pipelines, automatic resource finalizers or arbitrary coroutine callbacks.