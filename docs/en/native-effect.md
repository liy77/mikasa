# Explicit effects: @effect

[Português (Brasil)](../pt-br/native-effect.md)

Inspired by [Effect v4: Creating Effects](https://effect.website/docs/v4/getting-started/creating-effects), Mikasa models integer results, recoverable failures and defects separately, and provides deferred checked operations, real task waits, sleep, ordered collections, retry policies, cleanup and deadlines. Native effects run on Astra's existing task workers; generated Rust effects use the same Tokio registry as `@async`. It is not a port of TypeScript's generic `Effect<A,E,R>` or arbitrary callback runtime.

## Succeed, fail, die and recover

```mikasa
import { Effect } from @effect

func main() {
    success = Effect::succeed(42)
    failed = Effect::fail(7)
    defect = Effect::die(9)
    println(success.ok())
    println(failed.catch_all(success).value)
    println(defect.catch_all(success).is_defect())
}
```

`EffectResult` fields are `status`, `value`, `cleanup_status` and `defect`. `ok()` requires all three status/defect fields to be zero. `fail` creates an expected error; `die` creates an explicit defect, not a panic or process crash. Both normalize zero to -1. `catch_all`, `recover` and `or_else` handle expected operation failures only, never a defect or a failed cleanup. `is_failure()` and `is_defect()` distinguish them.

## Sync: defer checked integer work

```mikasa
import { Effect } from @effect

func main() {
    plan = Effect::sync(0,40,2)
    println(plan.run_pure().value)
    divide = Effect::try_sync(3,10,0)
    println(divide.run().status)
    println(Effect::succeed(6).map_add(4).map_multiply(3).value)
}
```

`sync(op,a,b)` and `try_sync(op,a,b)` construct an `EffectPlan` without starting work. Operations: `0` checked addition, `1` subtraction, `2` multiplication, `3` division, `4` inclusive sum (at most 10,000 terms). Overflow returns failure -1, divide-by-zero -2, invalid range -3, sum limit -11, unknown selector defect -3. `run_pure()` executes only pure plans; `run()` also supports host plans. `succeed_plan(value)`, `fail_plan(code)` and `die_plan(code)` are deferred constants. `try_sync` is an explicitly checked alias, not an exception-catching arbitrary callback. Mikasa's current native ABI does not support general first-class effect closures. `map(op,operand)` supports selectors 0–3 on an already successful value; `map_add`, `map_multiply` and `as_value` are convenient alternatives. `flat_map(next)`, `and_then(next)` and `tap(next)` compose already evaluated results (not lazy callback chains); `tap` retains the first value if the second succeeds. Use a branch or deferred list for lazy sequencing.

## Promise, try_promise and sleep

```mikasa
import { Effect, Deadline } from @effect
import { Promise } from @async

func main() {
    timer = Effect::sleep(25)
    deadline = Deadline::after(20)
    println(timer.run().ok() && deadline.expired())
    pending = Promise::pending()
    waiting = Effect::promise(pending.task(),1000)
    println(waiting.timeout(5).status)
    _resolve = pending.resolve(42)
    println(waiting.run().value)
    _close = pending.close()
}
```

The timer starts a real task only when run, then waits, cancels on timeout and closes its owned task. `promise(task,timeout_ms)` waits an existing task or `p.task()` when the plan is run. A rejected task becomes a defect; `try_promise(task,timeout_ms)` converts a rejection into an expected failure, allowing `catch_all`. Neither starts nor cancels/closes the caller's existing task; the caller owns it. Eagerly started tasks may already be running before construction of the plan. Pending/timeout is failure -8, cancellation -10, rejected code is preserved and negative host errors are propagated. Timeouts are 0–60000 ms. On a pure plan, timeout checks elapsed monotonic time only after the bounded operation (no preemption). `run_pure()` rejects host work with defect -7. The browser lab uses a Web host adapter for timer and Promise examples rather than running the OS task registry.

## All: a real bounded ordered collection

```mikasa
import { Effect, EffectList } from @effect

func main() {
    plans = EffectList::create()
    _a = plans.push(Effect::sync(0,1,2))
    _b = plans.push(Effect::succeed_plan(4))
    _c = plans.push(Effect::fail_plan(9))
    _d = plans.push(Effect::sleep(1000))
    batch = Effect::all(plans)
    println(batch.count)
    println(batch.value_at(0).value)
    println(batch.status)
    _closed = batch.close()
    _freed = plans.close()
}
```

`EffectList` can hold 0–64 plans. `push` appends a plan, returning 0 or an error. `all(list)` runs sequentially in insertion order and stops before starting the next plan on any failure, defect or cleanup failure. Its independent `EffectBatch` records `status`, `defect`, `cleanup_status`, `count` (successful prefix length), `ok()`, and checked `value_at(index)` returning an `EffectResult` for zero-based indexing. The input list remains usable and both list and batch have explicit `close()`. `all2(first,second)` runs two plans without list allocation and returns an `EffectPair` with `first`, `second`, `count` and status fields. `all_pure(first,second)` does the same using `run_pure()` and works in WASM. No automatic parallel execution or cancellation of already running caller-owned tasks.

## Concurrency and races

In the lab, choose **sequential** for one active reading, **numbered** to set a concurrency limit, or **unbounded** to start all four readings together. This control schedules task starts. The Mikasa program uses `Task` to overlap waits and `Effect::all` to collect results in order. Temperatures are local inputs. The payment example stops on the first credit or payment failure.

`Effect::race(first, second, timeout_ms)` races two running tasks. `Effect::race_all(handles, timeout_ms)` accepts 1 to 64 task IDs. Both return an `EffectResult` with the first observed success. The rabbit has value 3 in this example.

```mikasa
import { Effect } from @effect
import { Task } from @async

func main() {
    cat = Task::sleep(940, 1)
    dog = Task::sleep(630, 2)
    rabbit = Task::sleep(410, 3)
    winner = Effect::race_all([cat.id(), dog.id(), rabbit.id()], 3000)
    println(winner.value)
    cat.cancel()
    dog.cancel()
    rabbit.cancel()
    cat.close()
    dog.close()
    println(rabbit.close())
}
```

Rejection or cancellation of one task leaves the others in the race. If all fail, the last observed failure wins. Already completed tasks are checked in input order. The group shares a single 0–60,000 ms deadline. Zero polls the current state. Timeout returns -8. The caller owns cancellation and closing. The lab cancels unfinished tasks and marks them in orange.

## Error handling and deadlines

Browse **Concurrency**, **Schedule**, **Error handling**, **Constructors** and **Scope**. Search accepts both `raceAll` and `Effect::race_all`. Use snake_case in Mikasa code. Icons represent integer values and bubbles describe failures.

```mikasa
import { Effect } from @effect

func main() {
    shoot = Effect::fail_plan(-7)
    question = Effect::succeed_plan(42)
    answer = Effect::catch(shoot, question)
    println(answer.value)

    pizza = Effect::sleep(1400)
    delivery = Effect::timeout(pizza, 1000)
    println(delivery.status)
}
```

- `Effect::catch(plan, fallback)` runs the fallback only after a recoverable failure with clean finalization. The example returns 42. Defects pass through.
- `Effect::timeout(plan, ms)` uses the same limit as `plan.timeout(ms)`. Delivery exceeds 1,000 ms and returns -8. Valid limits range from 0 to 60,000 ms. Caller-supplied tasks remain caller-owned.
- `Effect::for_each(values, op, operand)` applies a `sync` operation to up to 64 integers in order, stopping on the first error. Close the returned `EffectBatch`. Operation 0 adds the offset to every reading.
- `Effect::partition(plans, passed, errors)` runs the plans in order and stores values and error codes in separate lists. The result contains the success count.
- `Effect::validate(plans, errors)` collects all recoverable errors and returns the first failure or the success count. Both methods require open, empty output lists distinct from each other and the input. Use `at(i)` and run the returned value plan to read an entry. Defects and cleanup errors stop collection. Close all lists.

## Scheduling and scopes

- `Effect::retry(plan, policy)` retries recoverable failures with policy delays. `Effect::eventually(plan, attempts)` retries with no extra delay. The limit of 1 to 64 attempts includes the first. Each attempt in the copyable example waits up to 360 ms on the same task.
- `Effect::repeat(plan, times, spacing_ms)` runs 1 to 64 times while successful, with fixed spacing and a 60-second admission window. `Effect::repeat_while(plan, times, spacing_ms, budget_ms)` sets that window explicitly. Valid inputs always allow the first run. Expiry blocks new runs and preserves the last outcome. Spacing and budget range from 0 to 60,000 ms.
- `Effect::add_finalizer(scope, cleanup)` registers a cleanup plan in an `EffectList` and returns 0 on success. `Effect::acquire_release(scope, acquire, release)` runs acquisition, registers release on success and releases immediately if registration fails.
- `Effect::scoped(scope, program)` runs the program, executes all finalizers in reverse order and closes the list. It preserves the program outcome and first cleanup error. Use a dedicated scope exactly once. The interrupt option represents status -10. The example uses local plans to demonstrate release order.

## Retry, timeout and ensuring

```mikasa
import { Effect, RetryPolicy } from @effect

func main() {
    policy = RetryPolicy::exponential(3,10,25)
    tried = Effect::fail_plan(-5).retry(policy)
    println(tried.status)
    timed = Effect::sleep(100).timeout(10)
    println(timed.status)
    ensured = Effect::succeed_plan(7).ensuring(Effect::fail_plan(-6))
    println(ensured.cleanup_status)
}
```

`RetryPolicy::exponential(attempts,initial_ms,max_ms)` accepts 1–64 attempts, 0–60000 ms bounded delays. `should_retry(attempt,result)` excludes success, defects, cleanup errors and the last attempt; `delay_ms(attempt)` doubles with a cap. `plan.retry(policy)` re-runs the plan and actually sleeps between attempts; retries of a promise wait the same task again, not recreate an external request. `plan.ensuring(cleanup_plan)` runs cleanup after normal returned success/failure/defect, preserving the primary result and recording cleanup status; it is not exception unwinding or automatic RAII. `with_cleanup(status)` preserves the first nonzero explicit cleanup status. `Deadline::after(ms)` is a monotonic deadline with `remaining_ms()`, `expired()` and `valid()`; deadlines by themselves do not cancel work.

## Backends and bounds

Managed outcome/plan APIs work in Astra VM, owned VM, optional JIT, service-backed native PE/ELF and Rust. The browser lab executes the same pure core compiled to WebAssembly. `sleep` and `plan.timeout` use actual Web timers; `promise` and `try_promise` settle a real Web Promise and construct terminal outcomes in WASM. This is a browser host adapter, not execution of the OS/Tokio Task registry. `all` collects four sample temperatures in order and stops at the first failure. WASM uses the same lists, batches, policies and cleanup plans as the Rust backend. The browser schedules `retry` delays and tracks the shared deadline for `retry_within`. Browser controls are not a general Mikasa compiler. Run the full 40-check example `examples/native/effect_advanced.mika` using `mikasa run --services main.mika`, `mikasa run --backend vm main.mika`, or `mikasa build --backend rust main.mika`. Host-side collections use bounded managed resources; release them and any caller-owned tasks. For real worker concurrency see [Async / await, tasks and promises](native_services_tasks.md). There are no generic dependency environments, arbitrary lazy callbacks, automatic fiber interruption or TypeScript runtime compatibility claims.

### One shared retry budget

`RetryPolicy::fixed(attempts,delay_ms)` uses a constant backoff and
`RetryPolicy::immediate(attempts)` uses zero delay. With
`plan.retry_within(policy,budget_ms)`, attempts and backoffs share one
monotonic deadline (0–60000 ms). No new attempt starts after expiry
(status -8), and a backoff that consumes the remaining budget is refused.
Defects and cleanup failures remain non-retryable. Pure operation timing
is cooperative, not process preemption.
