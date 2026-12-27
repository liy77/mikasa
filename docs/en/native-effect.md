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

The lab groups 130 examples by topic. Search accepts both `raceAll` and `Effect::race_all`. Use snake_case in Mikasa code. Icons represent integer values and bubbles describe failures.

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

## Compose deferred plans

Choose an operation in the lab, change its input and press **Run**. Compare [the first completion](https://liy77.github.io/mikasa/docs/native-effect/?effect=race_first#effect-playground) with [the first success](https://liy77.github.io/mikasa/docs/native-effect/?effect=race#effect-playground) using **First fails**. A red tile means a failure. The other tasks stop as soon as the example has an answer. Native callers must cancel and close their own tasks.

The static methods below return an EffectResult. Arguments named `plan`, `next` and `other` are deferred EffectPlan values. With `Effect::map`, choose 0 for addition, 1 for subtraction, 2 for multiplication and 3 for division. Change 2 to 0 in the divisor below and inspect status −2.

```mikasa
import { Effect } from @effect

func main() {
    plan = Effect::succeed_plan(84)
    result = Effect::map(plan, 3, 2)
    println(result.status)
    println(result.value)
}
```

### Deadlines and races

| Method | Behavior |
| --- | --- |
| [`Effect::race_first(first, second, timeout_ms)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Arace_first#effect-playground) | Return the first settled Task, including failure. |
| [`Effect::race_all_first(handles, timeout_ms)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Arace_all_first#effect-playground) | Wait for the first completion among 1–64 task IDs. A timeout returns −8. |
| [`Effect::delay(plan, ms)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Adelay#effect-playground) | Wait 0–60000 ms before execution. |
| [`Effect::timeout_or_else(plan, ms, fallback)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Atimeout_or_else#effect-playground) | Run the fallback plan on recoverable status −8 after clean finalization. |
| [`Effect::retry_or_else(plan, policy, fallback)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aretry_or_else#effect-playground) | Run the fallback after the last recoverable failure. Invalid policies return −3. |

### Transform a plan

| Method | Behavior |
| --- | --- |
| [`Effect::map(plan, op, value)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Amap#effect-playground) | Apply checked arithmetic to a success. |
| [`Effect::map_error(plan, value)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Amap_error#effect-playground) | Replace a recoverable error code. |
| [`Effect::map_both(plan, op, value, code)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Amap_both#effect-playground) | Transform errors and successes on separate paths. |
| [`Effect::as_value(plan, value)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aas_value#effect-playground) | Replace a successful value. |
| [`Effect::as_void(plan)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aas_void#effect-playground) | Discard the value and keep the status. |
| [`Effect::and_then(plan, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aand_then#effect-playground) | Start the next plan only after success. |
| [`Effect::tap(plan, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Atap#effect-playground) | Run a second plan but preserve the original value on success. |
| [`Effect::tap_error(plan, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Atap_error#effect-playground) | Inspect recoverable errors with a second plan. |
| [`Effect::tap_defect(plan, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Atap_defect#effect-playground) | Run a diagnostic plan on a defect. |
| [`Effect::tap_cause(plan, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Atap_cause#effect-playground) | Inspect failures and defects. |

### Recover or propagate

| Method | Behavior |
| --- | --- |
| [`Effect::flip(plan)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aflip#effect-playground) | Swap success and recoverable failure. Zero errors normalize to −1. |
| [`Effect::ignore(plan)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aignore#effect-playground) | Discard ordinary outcomes but preserve defects. |
| [`Effect::ignore_cause(plan)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aignore_cause#effect-playground) | Explicitly discard failures and defects. |
| [`Effect::or_die(plan)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aor_die#effect-playground) | Promote a recoverable error to a defect. |
| [`Effect::or_else_succeed(plan, value)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aor_else_succeed#effect-playground) | Use a constant fallback only for ordinary errors. |
| [`Effect::catch_if(plan, code, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Acatch_if#effect-playground) | Recover only the matching error code. |
| [`Effect::catch_defect(plan, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Acatch_defect#effect-playground) | Handle a defect explicitly, leaving ordinary errors unchanged. |
| [`Effect::catch_cause(plan, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Acatch_cause#effect-playground) | Handle a recoverable failure or a defect. |
| [`Effect::match_effect(plan, next, other)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Amatch_effect#effect-playground) | Select an error or success handler. Defects pass through. |
| [`Effect::match_cause_effect(plan, next, other)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Amatch_cause_effect#effect-playground) | Choose the failure branch even for defects. |

### Checks and cleanup

| Method | Behavior |
| --- | --- |
| [`Effect::filter_or_fail(plan, value, code)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Afilter_or_fail#effect-playground) | Fail if the successful value is below the minimum. |
| [`Effect::filter_or_else(plan, value, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Afilter_or_else#effect-playground) | Run a fallback below a threshold. |
| [`Effect::zip_with(plan, next, op)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Azip_with#effect-playground) | Combine two successful values with a checked operation. |
| [`Effect::is_success(plan)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Ais_success#effect-playground) | Return 1 on success and 0 on a recoverable failure. |
| [`Effect::is_failure(plan)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Ais_failure#effect-playground) | Return 1 on a recoverable failure and 0 on success. |
| [`Effect::on_error(plan, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aon_error#effect-playground) | Finalize on failure or defect. Keep both statuses. |
| [`Effect::on_error_if(plan, code, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aon_error_if#effect-playground) | Finalize only the matching error. |
| [`Effect::on_exit(plan, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aon_exit#effect-playground) | Run cleanup on every exit. |
| [`Effect::on_exit_if(plan, code, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aon_exit_if#effect-playground) | Finalize on the selected exit status. |
| [`Effect::on_interrupt(plan, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aon_interrupt#effect-playground) | Finalize on Mikasa cancellation status −10. |
| [`Effect::ensuring(plan, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aensuring#effect-playground) | Run cleanup once, even for defects. |
| [`Effect::acquire_use_release(plan, next, other)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aacquire_use_release#effect-playground) | Release after use, but only if acquisition succeeded. |

### Values and iteration

| Method | Behavior |
| --- | --- |
| [`Effect::when(plan, code)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Awhen#effect-playground) | Run the plan only for a nonzero condition. |
| [`Effect::from_option(code, value, missing)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Afrom_option#effect-playground) | Decode an explicit presence flag, preserving zero. |
| [`Effect::from_result(code, value)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Afrom_result#effect-playground) | Convert a status and value into an outcome. |
| [`Effect::replicate_effect(plan, times)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Areplicate_effect#effect-playground) | Run a plan up to 64 times and return the completed count. |
| [`Effect::while_loop(plan, times, op, value)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Awhile_loop#effect-playground) | Apply an update a bounded number of times. |
| [`Effect::run_sync(plan)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Arun_sync#effect-playground) | Execute only pure computations. Asynchronous plans become defects. |
| [`Effect::first_success_of(plan, next, other)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Afirst_success_of#effect-playground) | Try up to three alternatives in order until one succeeds. |
| [`Effect::reduce(plan, left, right, op)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Areduce#effect-playground) | Fold two inputs into an initial outcome from the left. |
| [`Effect::find_first(left, right, value)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Afind_first#effect-playground) | Find the first of two readings that meets a minimum. |
| [`Effect::filter_map(plan, value, op, code)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Afilter_map#effect-playground) | Check a minimum before applying a transform. |

### Select an alternative

| Method | Behavior |
| --- | --- |
| [`Effect::filter_map_or_else(plan, value, op, code, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Afilter_map_or_else#effect-playground) | Select a fallback for values below the minimum. |
| [`Effect::filter_map_or_fail(plan, value, op, code, missing)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Afilter_map_or_fail#effect-playground) | Choose the error when a reading is too low. |
| [`Effect::catch_cause_if(plan, code, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Acatch_cause_if#effect-playground) | Handle the selected failure or defect code. |
| [`Effect::interrupt()`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Ainterrupt#effect-playground) | Produce the cancellation status used by Mikasa tasks. |
| [`Effect::tap_error_tag(plan, code, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Atap_error_tag#effect-playground) | Run a diagnostic for the specified numeric error tag. |
| [`Effect::catch_tag(plan, code, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Acatch_tag#effect-playground) | Select an ordinary error by its numeric tag. |
| [`Effect::catch_tags(plan, code, left, next, other)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Acatch_tags#effect-playground) | Route two numeric tags to separate handlers. |
| [`Effect::or_else(plan, next)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aor_else#effect-playground) | Use a deferred alternative on ordinary failure. |
| [`Effect::exit(plan)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Aexit#effect-playground) | Observe status, value, defect and cleanup in one result. |
| [`Effect::sandbox(plan)`](https://liy77.github.io/mikasa/docs/native-effect/?effect=Effect%3A%3Asandbox#effect-playground) | Expose a defect code as a recoverable failure. |

## Use Effect for TypeScript from Mikasa

The **Effect TS 4.2.2** tab runs a local bundle of the [official package](https://www.npmjs.com/package/effect/v/4.2.2). Its 42 programs collectively reference all 230 runtime exports of the Effect namespace in this version. Search by function name, choose an integer from 1 to 50 and run the program. The output includes the value and any recorded events. Press Stop to interrupt a running example. Each program has a three-second time limit.

Try [Stream](https://liy77.github.io/mikasa/docs/native-effect/?effect=ts.stream#effect-playground) with 4 to get [8, 10, 12]. Inspect the cleanup order in [Scope](https://liy77.github.io/mikasa/docs/native-effect/?effect=ts.release#effect-playground), distribute events with [PubSub](https://liy77.github.io/mikasa/docs/native-effect/?effect=ts.pubsub#effect-playground), or inject dependencies using [Layer and Context](https://liy77.github.io/mikasa/docs/native-effect/?effect=ts.services#effect-playground). The programs also cover fibers, transactions, queues, schemas, requests, tracing and metrics.

Choose **Mikasa · @js** to copy a client for the selected program. For the command line, use a Mikasa build with these operators and Node.js. From the repository root run

```sh
cd examples/native/effect_ts
npm ci
mikasa run main.mika
```

The sample calls `execute("doubled", 21)`, takes 42 back into Mikasa and prints 43 after a native addition. Save copied clients beside `programs.mjs`. Register trusted local functions with `expose` in `bridge.mjs`. Each receives the package namespace and JSON arguments. Keep callbacks, services and fibers inside the JS process and return serializable values. The 126 native methods use Mikasa types. The bridge gives access to library code in JavaScript without adding TypeScript generics to the native ABI.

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
