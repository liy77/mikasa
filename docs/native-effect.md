# Explicit effects: @effect

[Português (Brasil)](pt-br/native-effect.md)

Inspired by [Effect v4: Creating Effects](https://effect.website/docs/v4/getting-started/creating-effects), Mikasa models integer results, recoverable failures and defects separately, and provides deferred checked operations, real task waits, sleep, ordered collections, retry policies, cleanup and deadlines. Native effects run on Astra's existing task workers; generated Rust effects use the same Tokio registry as `@async`. Use `Fx` to describe generic computations with closures.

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

`sync(op,a,b)` and `try_sync(op,a,b)` construct an `EffectPlan` without starting work. Operations: `0` checked addition, `1` subtraction, `2` multiplication, `3` division, `4` inclusive sum (at most 10,000 terms). Overflow returns failure -1, divide-by-zero -2, invalid range -3, sum limit -11, unknown selector defect -3. `run_pure()` executes only pure plans; `run()` also supports host plans. `succeed_plan(value)`, `fail_plan(code)` and `die_plan(code)` are deferred constants. `try_sync` is an explicitly checked alias, not an exception-catching arbitrary callback. For deferred callbacks use `Fx::make`. `map(op,operand)` supports selectors 0–3 on an already successful value; `map_add`, `map_multiply` and `as_value` are convenient alternatives. `flat_map(next)`, `and_then(next)` and `tap(next)` compose already evaluated results (not lazy callback chains); `tap` retains the first value if the second succeeds. Use a branch or deferred list for lazy sequencing.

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

The lab groups 130 core examples and 75 advanced programs by topic. Search accepts both `raceAll` and `Effect::race_all`. Use snake_case in Mikasa code. Icons represent integer values and bubbles describe failures.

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

## Generics and closures with Fx

[Run the price example](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.map#effect-playground) and change `n` from 4 to 10. The fee stays at 3. The total changes from 14 to 26. The expression `|env| env + fee` is a closure. It reads `fee` from its surrounding scope and receives `env` on each run.

In `Fx::access::<A,E,R>`, **A** is the success value, **E** is the error and **R** is the environment supplied at execution. Here all three are integers. Use `map::<bool>` to change just the success type.

```mikasa
import { Fx } from @effect

func main() {
    fee = 3
    price = Fx::access::<int,int,int>(|env| env + fee)
    total = price.map::<int>(|x| x * 2)
    println(total.fold::<int>(4, |e| e, |x| x))
}
```

A plan waits for `run(env)` or `fold::<B>(env, error, success)`. The first returns `Result<A,E>`. The second calls only the selected branch and produces a B. Each run repeats the computation. No session is required.

| Operation | Usage |
| --- | --- |
| `Fx::succeed`, `Fx::fail` | Store an already computed value or error. |
| `Fx::access`, `Fx::make` | Read the environment. For make, return Ok or Err. |
| `map`, `flat_map` | Transform A into B or return Result<B,E> from the next step. |
| `filter_or_fail`, `zip_with` | Validate a value or combine two successes. Stop on the first failure. |
| `map_error`, `catch_all`, `recover` | Change the error type, supply a fallback or try another result. |
| `provide` | Convert a new input into the original environment. |
| `tap`, `ensuring` | Observe success or run an action with the environment after success or failure. |
| `Fx::apply`, `Fx::combine`, `Fx::run` | Immediately call a function with one value, two values or an environment producing Result. |

The browser executes precompiled WebAssembly examples. Copy the code to `main.mika` to edit the logic. Pure Fx programs run without `--services` using `mikasa run main.mika`.

### Closures that outlive the factory

A closure can keep its captures after the function that created it returns. Use `FxFn<A,B>` for a function taking A and returning B. Use `move` to carry the captured values with it. This example prints 7 and 13. Both calls use the same increment of 3.

```mikasa
import { Fx, FxFn } from @effect

func FxFn<int,int> offset(delta: int) {
    return Fx::closure::<int,int>(move |x| x + delta)
}

func main() {
    add = offset(3)
    println(add.call(4))
    println(add.call(10))
}
```

To return a computation that may fail, declare `FxPlan<A,E,R>`. Build the plan with `Fx::access` or `Fx::make`. After the factory returns, bind the plan to a variable and use `run` or `fold`. You can also pass it to another function. In the price example each plan keeps its own rate and fee.

### Receipts and structured errors

The stock example returns `Result<Receipt,Rejection>`. For 4 units, read `r.amount.cents` in the success branch to get 20. For 11 units, the error branch receives `e.code` equal to 7 and `e.missing` equal to 3. Recovery uses this field to fulfil 8 units.

Astra stores captures by value. Use immutable bindings and records with scalar fields. Closures with the same signature can capture different integers and booleans. For text and record captures use matching types across all variants of that signature. For self-recursion use `Fx::recursive`. Never capture references into a returned stack frame. See [checked Result](./astra-result.md) for payload limits.

- [Return a closure and call it twice](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.closure#effect-playground)
- [Pass a returned closure to another function](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.dispatch#effect-playground)
- [Keep two prices after the factory returns](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.plan#effect-playground)
- [Read a nested receipt or a stock error](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.record#effect-playground)
- [Recover from a structured error](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.rejection#effect-playground)

### Recursion after return

The first argument to `Fx::recursive` inside the callback is the function itself. Each call to `counter` creates a new environment. The recursive call sees the same `step`, even after the factory returns. Stop at zero because each call consumes stack space.

```mikasa
import { Fx, FxFn } from @effect

func FxFn<int,int> counter(step: int) {
    return Fx::recursive::<int,int>(move |again, x| {
        if x <= 0 { return 0 }
        return step + again.call(x - 1)
    })
}

func main() {
    n = 4
    step = 3
    count = counter(step)
    println(n)
    println(step)
    println(count.call(n))
}
```

- [Reuse a recursive environment](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.recursive#effect-playground)

### A successful request can contain a rejection

In `Result<Result<int,int>,int>`, the outer layer tells you whether the request completed. The inner layer tells you whether the order was approved. The success callback in `fold` receives the entire inner result. Try 4 for `Ok(Ok(20))`, 12 for `Ok(Err(-7))` and 20 for `Err(-2)`. Only the last input takes the outer error path.

```mikasa
import { Fx } from @effect

func Result<Result<int,int>,int> order(n: int) {
    if n > 16 { return Err(-2) }
    if n > 8 { return Ok(Err(-7)) }
    return Ok(Ok(n * 5))
}

func int total(n: int) {
    plan = Fx::make::<Result<int,int>,int,int>(|x| order(x))
    return plan.fold::<int>(n, |code| code, |inner| {
        return match inner {
            Ok(v) => v,
            Err(e) => e,
        }
    })
}

func main() {
    n = 4
    println(n)
    println(n <= 16)
    println(total(n))
}
```

- [Distinguish two layers of Result](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.nested#effect-playground)

### Objects, links and cycles

Run `mikasa run --services main.mika` for the native heap. Each call to `alloc` creates an object. A copy of an `FxObject` refers to the same object, including in a captured environment or a nested result. Use integer keys for dynamic fields and bytes for custom data. The heap manages links within the same heap. It does not expose raw pointers or automatically convert arbitrary host types.

```mikasa
import { FxHeap, FxObject } from @effect

func main() {
    n = 4
    heap = FxHeap::open()
    root = heap.alloc()
    child = heap.alloc()
    orphan = heap.alloc()
    root.link(0, child)
    orphan.link(0, orphan)
    if n > 8 {
        root.link(1, orphan)
    }
    println(heap.size())
    println(heap.collect(root))
    println(heap.size())
    closed = heap.close()
}
```

With 4, the program prints 3, 1, 2. The orphan only points to itself. With 12, the root also points to it and the output is 3, 0, 3. Only the root passed to `collect` and objects reachable from it survive. Local variables do not keep an object alive. Link all live objects to that root before collecting. Call `close` to release the whole heap.

| Operation | Result |
| --- | --- |
| `put(k,n)`, `flag(k,b)`, `link(k,node)` | Write an integer, boolean or link. Zero means success. |
| `kind(k)`, `read(k)`, `child(k)` | Kind 1 or 2 gives a scalar via `read` (check `status` before using `value`). Kind 3 gives an object via `child`. Check that its `id` is positive. |
| `remove(k)` | 1 if removed, 0 if absent. |
| `append_byte(n)`, `byte_at(i)`, `byte_len()` | Append 0–255 and get the new length, read at a zero-based index or get the length. |

Errors include invalid or foreign references (-2), incorrect type or range (-3), missing field or byte (-4) and capacity exceeded (-11). A runtime registry supports 4096 objects, each with up to 256 fields and 16384 bytes.

- [Store fields and bytes in a heap object](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.heap#effect-playground)
- [Follow a cycle back to its root](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.cycle#effect-playground)
- [Collect an unreachable cycle](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.collect#effect-playground)
- [Return a heap object through nested Results](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.heap_result#effect-playground)

### Automatic memory management

For a graph with a fixed lifetime, use `Fx::scoped::<T>`. It opens a fresh heap, runs the callback, and closes the heap when the callback returns, including early returns and `Err`. Return an independent value such as an amount or a count. A copied `FxObject` ID in a closure, box or Result still belongs to the original heap and expires when it closes.

For a loop or a batch of temporary allocations, use `Fx::region::<T>` inside the scope. The collector records which objects existed before the callback. When it returns, the collector follows links from all those objects, then releases every new object it did not reach. Cycles are safe. You can nest regions. No explicit call to `collect` or `close` is needed here.

```mikasa
import { Fx, FxHeap, FxObject } from @effect

func main() {
    n = 4
    kept = Fx::scoped::<int>(|heap| {
        root = heap.alloc()
        println(heap.size())
        peak = Fx::region::<int>(heap, |area| {
            temp = area.alloc()
            temp.link(0, temp)
            if n > 8 {
                root.link(1, temp)
            }
            return area.size()
        })
        println(peak)
        return heap.size()
    })
    println(kept)
}
```

Run `mikasa run --services main.mika`. With 4, the output is 1, 2, 1. A self-reference alone cannot keep the new object alive. Change the input to 12 to see 1, 2, 2. The older root now links to the new object. To keep a new node after a region, link it to an older node before returning. The collector does not scan local variables.

Collection runs at callback boundaries. Put the region inside the loop to bound peak memory. Allocations within one region still count toward the 4096-object limit. For explicit control over a long-lived graph, `FxHeap::open()` still uses manual `collect(root)` and `close()`.

- [Release a whole heap automatically](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.scoped#effect-playground)
- [Collect temporary objects](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.region#effect-playground)
- [Reuse memory between iterations](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.region_loop#effect-playground)

### Owned heap values with FxBox<T>

Use `Fx::boxed::<T>(value)` to store a typed value without choosing integer keys or encoding fields as bytes. Bind the box to a fresh immutable local. Call `take()` once to transfer ownership of the value. If the box leaves scope unused, the owner releases it automatically. These examples run with `mikasa run main.mika`.

```mikasa
import { Fx } from @effect

struct Point { x: int, y: int }
struct Player { pos: Point, active: bool }

func main() {
    n = 4
    pos = Point { x: n, y: n + 3 }
    slot = Fx::boxed::<Player>(Player { pos: pos, active: n <= 8 })
    player = slot.take()
    println(player.pos.x)
    println(player.pos.y)
    println(player.active)
}
```

A function can return `FxBox<T>` directly from `Fx::boxed`. In this example the captured step survives the return. Calling `take()` consumes only the box. The function inside can be called repeatedly.

```mikasa
import { Fx, FxBox, FxFn } from @effect

func FxFn<int,int> offset(step: int) {
    return Fx::closure::<int,int>(move |x| x + step)
}

func FxBox<FxFn<int,int>> saved(step: int) {
    return Fx::boxed::<FxFn<int,int>>(offset(step))
}

func main() {
    n = 4
    slot = saved(n)
    add = slot.take()
    println(n)
    println(add.call(4))
    println(add.call(10))
}
```

The Rust backend uses a generic `Box<T>`. Checked Astra specializes the layout for supported types, including integers, booleans, custom records with nested scalar fields, integer and boolean vectors and matrices, supported Result payloads and typed Fx closures. Native text requires a text backend. The [record and Result limits](./astra-result.md) still apply. Foreign pointers, recursive records stored by value and records containing vectors are outside this layout. For a cyclic graph, use object links. A box owns its value separately from the graph.

- [Store a custom record](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.boxed#effect-playground)
- [Move an owned vector](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.boxed_vector#effect-playground)
- [Keep a typed error in a box](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.boxed_result#effect-playground)
- [Return a boxed closure](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.boxed_closure#effect-playground)

### Interactive examples

- [Map a price with a captured fee](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.map#effect-playground)
- [Change the success type to bool](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.bool#effect-playground)
- [Pass a local closure as an argument](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.apply#effect-playground)
- [Recover when stock runs out](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.catch#effect-playground)
- [Run a second plan with the first result](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.flat_map#effect-playground)
- [Add shipping with a two-argument closure](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.zip_with#effect-playground)
- [Return the missing quantity below eight](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.filter#effect-playground)
- [Adapt the input environment](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.provide#effect-playground)
- [Convert the error type and recover](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.recover#effect-playground)
- [Apply a bonus starting at ten](https://liy77.github.io/mikasa/docs/native-effect/?effect=fx.combine#effect-playground)

## Native EffectRuntime

**What is EffectRuntime?** It is a local Mikasa session holding queues, tasks, services and the clock across calls. `open()` creates it, `handle` identifies it and `close()` releases resources. Use `Fx` for computations that only need inputs and captures.

In the lab, use **Search or choose an example**. Choose a topic under **All categories** or search for a word in a description. Type `state & tasks` to see all 75 programs in this group or search for a method by name. Enter an integer from 1 to 50, press Play and inspect each step. The browser uses the same Rust implementation compiled to WebAssembly. Copied programs use only the built-in Mikasa module. Run them with a recent Mikasa build using `mikasa run --services main.mika` or `mikasa run --backend vm main.mika`.

Try a stream with input 4. The sequence 4, 5, 6 becomes 8, 10, 12. Taking one item returns 8.

```mikasa
import { EffectRuntime } from @effect

func main() {
    rt = EffectRuntime::open()
    if rt.handle <= 0 {
        println(rt.handle)
        return
    }
    rt.stream(4, 3)
    rt.stream_map(2, 2)
    rt.queue(3)
    batch = rt.stream_to_queue()
    if batch.ok() { println(rt.take().value) }
    println(rt.close())
}
```

Each operation below returns EffectResult with status, value, defect and cleanup_status. A red step can be part of the exercise. The following handler can still recover. Close every session with rt.close(), which returns a status code. The session has a bounded integer interface, one local queue, one stream, a semaphore and a deferred cell. Use separate sessions for isolated state. Plans and sessions are limited to 64 entries per registry and plans to 64 steps. Each time increment is between 0 and 60000 ms. Callback and fiber APIs use plan IDs and cooperative scheduling. Use `Fx` or `FxPlan` for closures with captures.

Common codes include −2 for a closed resource or invalid state, −3 for an invalid argument, −4 for a missing key, −8 for a pending read or timeout, −10 for interruption, −11 for capacity and −12 for a transaction conflict. See `examples/native/effect_runtime.mika` for ownership, overflow and cleanup checks.

### Values and composition

suspend(id, seed) defines a local plan. Each plan_* call appends a step to the last definition. plan_input() replaces the accumulator with the input of the next invocation. plan_read and plan_service read the current reference or service when invoked. plan_map uses the four checked arithmetic operators described above. Redefining a plan invalidates its cached results. Eager methods operate on the previous result. Option presence is explicit, so Some(0) survives a fallback.

| Run the example | Methods |
| --- | --- |
| [Preserve zero inside an option](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.values#effect-playground) | `succeed_none()`, `is_some()`, `succeed_some(value)`, `get_or_else(fallback)` |
| [Delay the write until the plan runs](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.suspend#effect-playground) | `suspend(plan, seed)`, `plan_map(op, operand)`, `plan_write(key)`, `ref_get(key)`, `run_sync(plan, input)` |
| [Supply a fallback for missing values](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.nullable#effect-playground) | `from_nullish_or(present, value)`, `catch_no_such_element(fallback)`, `as_some()`, `transpose_option(code)` |
| [Pass the response to a callback plan](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.callbacks#effect-playground) | `plan_input()`, `effectify(code, value)`, `callback(plan)` |
| [Feed one plan into the next](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.compose#effect-playground) | `gen(first, second)`, `flat_map_eager(plan)` |
| [Transform the current result immediately](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.eager#effect-playground) | `succeed(value)`, `map_eager(op, operand)`, `map_both_eager(delta, code)`, `fail(code)`, `map_error_eager(code)`, `catch_eager(value)` |
| [Keep an intermediate value by key](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.bindings#effect-playground) | `bind_to(key)`, `bind(key, delta)`, `let_value(key, value)`, `binding(key)` |
| [Observe a failure as a status](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.types#effect-playground) | `result()`, `option()` |
| [Read two results in input order](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.zip#effect-playground) | `zip(left, right)`, `zip_at(index)` |
| [Use a result as a plan identifier](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.flatten#effect-playground) | `flatten()` |
| [Invoke a named plan with and without tracing](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.fn#effect-playground) | `is_effect(plan)`, `fn_traced(plan, input)`, `fn_untraced(plan, input)`, `fn_untraced_eager(plan)` |

### Failures and defects

A cause includes a failure or a defect. Numeric tags identify errors and a second integer can identify a nested reason. match_eager preserves defects, while match_cause_eager can handle them. Range filters include both endpoints. Diagnostic filters append a structured log entry and preserve the previous result. The integer schema validates an inclusive interval on both decode and encode.

| Run the example | Methods |
| --- | --- |
| [Recover only a matching error range](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.errors#effect-playground) | `catch_filter(low, high)`, `die(code)`, `catch_cause_filter(low, high)` |
| [Route a failure by its reason](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.reasons#effect-playground) | `fail_reason(tag, reason)`, `catch_reason(reason, fallback)`, `catch_reasons(first, second)` |
| [Extract a nested reason by tag](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.unwrap#effect-playground) | `unwrap_reason(tag)` |
| [Select handlers for errors and defects](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.match#effect-playground) | `match_eager(failure, success)`, `match_cause_eager(failure, success)` |
| [Select and run a recovery plan](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.handlers#effect-playground) | `match_effect_eager(failure, success)`, `match_cause_effect_eager(failure, success)` |
| [Log a cause without erasing it](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.tap#effect-playground) | `fail_cause(code, defect)`, `tap_cause_if(code, note)`, `tap_cause_filter(low, high)`, `log_count()`, `log_at(index)` |
| [Flip a failure and recover a plan](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.recover#effect-playground) | `flip()`, `plan_fail(code)`, `plan_recover(fallback)` |
| [Run a transform above the threshold](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.conditions#effect-playground) | `filter_map_effect(minimum, plan)` |
| [Observe selected failures and exits](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.filters#effect-playground) | `on_error_filter(low, high)`, `on_exit_filter(low, high)` |
| [Keep the readings above a threshold](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.partition#effect-playground) | `stream(first, count)`, `stream_filter(minimum)`, `stream_fold(initial, op)` |
| [Choose the first qualifying reading](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.selection#effect-playground) | `head()`, `find_first_filter(minimum)` |
| [Check a value against an integer range](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.schema#effect-playground) | `schema(minimum, maximum)`, `decode(value)`, `encode(value)` |
| [Construct an error or defect from a plan](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.cause#effect-playground) | `fail_sync(plan)`, `match_value(failure, success)`, `fail_cause_sync(plan, defect)`, `match_cause(failure, success)` |

### Clock, requests and cache

The session clock starts at 0. advance and yield_now_with progress the scheduler in logical milliseconds. The cache expires at the deadline, including failure results. invalidate removes a single entry. schedule runs a plan a bounded number of times and passes the previous value to the next iteration. timed measures the time from scheduling until completion. A never fiber remains pending until interrupted. The bounded forever loop returns −11 when it consumes the requested budget.

| Run the example | Methods |
| --- | --- |
| [Apply a deadline to an optional value](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.race#effect-playground) | `timeout_option(delay_ms, deadline_ms)` |
| [Switch plans when the first fails](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.retry#effect-playground) | `with_execution_plan(first, fallback)` |
| [Repeat a plan with a limit](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.loops#effect-playground) | `plan_log(level)`, `replicate(plan, times)` |
| [Recover when a repeated plan fails](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.repeat#effect-playground) | `repeat_or_else(times, fallback)` |
| [Accumulate on a fixed schedule](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.schedule#effect-playground) | `schedule_from(start, spacing)`, `schedule(plan, times)`, `clock()` |
| [Read the cache before and after expiry](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.ttl#effect-playground) | `plan_read(key)`, `ref_set(key, value)`, `cached_with_ttl(plan, ttl_ms)`, `ref_update(key, delta)`, `advance(ms)` |
| [Invalidate a cached result](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.cache#effect-playground) | `cached(plan)`, `invalidate(plan)`, `cache_hits()` |
| [Measure logical time across yields](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.clock#effect-playground) | `timed(plan, duration)`, `yield_now()`, `yield_now_with(ms)` |
| [Stop a loop at the execution budget](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.budget#effect-playground) | `forever(plan, budget)` |
| [Observe a pending result at a deadline](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.pending#effect-playground) | `never()`, `join(fiber)`, `interrupt_fiber(fiber)` |
| [Use the logical clock as a plan input](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.clockWith#effect-playground) | `clock_with(plan)` |

### Coordination and streams

Fibers capture the program and service environment at launch. The session runs ready fibers in deadline order, breaking ties by ID. join advances to the selected deadline. Closing a scope cancels its unfinished fibers. Detached work lives until the session closes. A mask protects the child from explicit interruption. For native task workers, use Task and Effect::race. tx(plan, input) restores the reference store on failure. Logs survive rollback. Explicit transactions stage reference updates in a private snapshot. Any intervening write causes a commit conflict. tx_retry refreshes the snapshot and discards staged writes. Reapply the change before committing. Queue and deferred reads return −8 when pending. Stream transfer is all-or-nothing. Each subscriber has its own FIFO.

| Run the example | Methods |
| --- | --- |
| [Join children and detached work separately](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.fork#effect-playground) | `fork_child(plan, delay_ms)`, `fork_detach(plan, delay_ms)`, `fiber_id()`, `await_all_children()` |
| [Interrupt a child before it can write](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.cancel#effect-playground) | `abort_signal()` |
| [Restore the previous interruption policy](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.masks#effect-playground) | `interruptible()`, `uninterruptible_mask()`, `restore_mask()` |
| [Temporarily allow interruption](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.interrupt#effect-playground) | `uninterruptible()`, `interruptible_mask()` |
| [Commit a transaction atomically](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.state#effect-playground) | `tx_begin()`, `tx_set(key, value)`, `tx_get(key)`, `tx_commit()` |
| [Detect a concurrent write and restart](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.conflict#effect-playground) | `tx_retry()`, `tx_rollback()` |
| [Replace a reference only if it matches](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.compare#effect-playground) | `compare_and_set(expected, value)` |
| [Double a stream and drain a FIFO queue](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.stream#effect-playground) | `stream_map(op, operand)`, `queue(capacity)`, `stream_to_queue()`, `take()` |
| [Drop the first reading and keep two](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.slice#effect-playground) | `stream_drop(count)`, `stream_take(count)`, `stream_at(index)` |
| [Observe a full queue and close it](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.capacity#effect-playground) | `offer(value)`, `queue_size()`, `shutdown()` |
| [Resolve once and reject a second write](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.deferred#effect-playground) | `deferred()`, `await_deferred()`, `resolve(value)`, `reject(code)` |
| [Reserve and return permits](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.semaphore#effect-playground) | `semaphore(permits)`, `acquire(permits)`, `release(permits)` |
| [Deliver to two independent subscribers](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.pubsub#effect-playground) | `subscribe()`, `publish(value)`, `receive(subscriber)`, `unsubscribe(subscriber)` |
| [Undo a reference write after a failed plan](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.atomic#effect-playground) | `tx(plan, input)` |

### Services, layers and scopes

Service keys and plan IDs are local integers. layer stores a provider plan. provide runs it and installs its value. context returns a zero-based snapshot ID. provide_context merges a snapshot and set_context replaces the environment. open_scope saves services, log annotations and the active span. close_scope runs finalizers in reverse registration order, continues after a failure and restores the saved environment. A request key is paired with a resolver plan. request_unsafe bypasses deduplication.

| Run the example | Methods |
| --- | --- |
| [Run finalizers in reverse order](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.release#effect-playground) | `open_scope()`, `add_finalizer(plan)`, `close_scope()` |
| [Register cleanup after acquisition](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.disposable#effect-playground) | `acquire_disposable(acquire, release)`, `release_count()` |
| [Release an acquired resource exactly once](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.finalizers#effect-playground) | `acquire_release(acquire, release)` |
| [Cancel workers when a scope closes](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.scope#effect-playground) | `fork_scoped(plan, delay_ms)`, `fork_in(plan, scope)` |
| [Isolate a service override](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.local#effect-playground) | `provide_service(key, value)`, `update_service_scoped(key, delta)`, `service(key)` |
| [Build a service from a layer](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.services#effect-playground) | `layer(key, plan)`, `provide(key)` |
| [Snapshot and restore dependencies](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.context#effect-playground) | `context()`, `update_service(key, delta)`, `set_context(id)` |
| [Merge two service environments](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.merge#effect-playground) | `update_context(id, delta)`, `provide_context(id)`, `service_option(key)` |
| [Provide a service from a deferred plan](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.plan#effect-playground) | `provide_service_effect(key, plan)`, `plan_service(key)`, `scoped_with(plan)` |
| [Inject a service into a plan](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.inject#effect-playground) | `context_with(key, plan)` |
| [Deduplicate requests by key and plan](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.resolver#effect-playground) | `request(key, plan)`, `request_unsafe(key, plan)`, `clear_requests()` |
| [Pass the exit status to a cleanup plan](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.exit#effect-playground) | `on_exit_primitive(cleanup)` |

### Execution and observability

run_fork schedules work and returns the fiber ID. run_promise joins a scheduled plan. Exit variants return the status as an integer. fn_traced creates a span on each plan invocation. fn_untraced_eager uses the preceding value as input. The callback is another plan that consumes the result with plan_input. Log levels range from 0 (trace) to 5 (fatal). Event and stream indexes start at 0. Span IDs start at 1. Each session records its own counters, annotations and durations. No external telemetry is sent.

| Run the example | Methods |
| --- | --- |
| [Run synchronously with a service](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.sync#effect-playground) | `run_sync_exit(plan, input)`, `run_sync_exit_with(plan, key)`, `run_sync_with(plan, key)` |
| [Await a scheduled plan and inspect its exit](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.promises#effect-playground) | `run_promise_exit(plan)`, `run_promise_exit_with(plan, key)`, `run_promise(plan)`, `run_promise_with(plan, key)` |
| [Launch two fibers and join by ID](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.runners#effect-playground) | `run_fork(plan)`, `run_fork_with(plan, key)`, `with_fiber_succeed(fiber)`, `with_fiber(fiber, plan)` |
| [Use another plan as a callback](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.handler#effect-playground) | `run_callback(plan, callback)` |
| [Run a callback with a service](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.serviceCallback#effect-playground) | `run_callback_with(plan, key)` |
| [Count completed children](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.supervise#effect-playground) | `with_supervisor(enabled)`, `completed()` |
| [Filter log levels and retain metadata](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.logs#effect-playground) | `with_logger(minimum)`, `annotate_logs(key, value)`, `log_trace(value)`, `log_debug(value)`, `log_info(value)`, `log_warning(value)`, `log_error(value)`, `log_fatal(value)`, `log_annotation(key)` |
| [Read metadata attached to a scoped event](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.logscope#effect-playground) | `annotate_logs_scoped(key, value)`, `with_log_span(label)`, `log_with_level(level, value)`, `log(value)`, `log_level(index)`, `log_span(index)`, `log_time(index)` |
| [Trace a child span and its links](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.tracing#effect-playground) | `with_tracer(enabled)`, `make_span(label)`, `current_parent_span()`, `annotate_current_span(key, value)`, `span_annotation(key)`, `link_spans(id)`, `span_links()`, `current_span()`, `end_span()`, `span_label(id)` |
| [Collect a duration on scope exit](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.spans#effect-playground) | `with_tracer_timing(enabled)`, `make_span_scoped(label)`, `span_duration(id)` |
| [Choose a parent span for a plan](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.parent#effect-playground) | `with_parent_span(id)`, `with_span(label, plan)`, `with_span_scoped(label, plan)`, `use_span(plan)` |
| [Count success, failure and defects](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.metrics#effect-playground) | `with_error_reporting(enabled)`, `track_successes(key)`, `track_errors(key)`, `track_defects(key)`, `track(key, delta)`, `metric(key)`, `error_count()` |
| [Add elapsed time to a metric](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.duration#effect-playground) | `track_duration(key, span)` |
| [Apply default annotations to new spans](https://liy77.github.io/mikasa/docs/native-effect/?effect=rt.annotations#effect-playground) | `annotate_spans(key, value)`, `span_annotations()` |

## Backends and bounds

Managed outcome/plan APIs work in Astra VM, owned VM, optional JIT, service-backed native PE/ELF and Rust. The browser lab executes the same pure core compiled to WebAssembly. `sleep` and `plan.timeout` use actual Web timers; `promise` and `try_promise` settle a real Web Promise and construct terminal outcomes in WASM. This is a browser host adapter, not execution of the OS/Tokio Task registry. `all` collects four sample temperatures in order and stops at the first failure. WASM uses the same lists, batches, policies and cleanup plans as the Rust backend. The browser schedules `retry` delays and tracks the shared deadline for `retry_within`. Browser controls are not a general Mikasa compiler. Run the full 40-check example `examples/native/effect_advanced.mika` using `mikasa run --services main.mika`, `mikasa run --backend vm main.mika`, or `mikasa build --backend rust main.mika`. Host-side collections use bounded managed resources; release them and any caller-owned tasks. For real worker concurrency see [Async / await, tasks and promises](native_services_tasks.md).

### One shared retry budget

`RetryPolicy::fixed(attempts,delay_ms)` uses a constant backoff and
`RetryPolicy::immediate(attempts)` uses zero delay. With
`plan.retry_within(policy,budget_ms)`, attempts and backoffs share one
monotonic deadline (0–60000 ms). No new attempt starts after expiry
(status -8), and a backoff that consumes the remaining budget is refused.
Defects and cleanup failures remain non-retryable. Pure operation timing
is cooperative, not process preemption.
