// The browser only supplies bounded integers and a monotonic clock reading.
// Every browser-visible outcome, pure plan, policy and deadline uses the same
// core as Mikasa's native and Rust backends; host-only plans are not emulated.
#[path = "../../../std/native_effect.rs"]
#[allow(dead_code)]
mod effect;

use effect::{Deadline, Effect, EffectResult, RetryPolicy};

fn result_field(result: EffectResult, field: i32) -> i64 {
    match field {
        0 => result.status,
        1 => result.value,
        2 => result.cleanupStatus,
        3 => i64::from(result.ok()),
        4 => result.defect,
        5 => i64::from(result.isFailure()),
        6 => i64::from(result.isDefect()),
        _ => i64::MIN,
    }
}

fn first_result(status: i64, value: i64, defect: i64) -> EffectResult {
    if defect == 1 {
        Effect::die(status)
    } else {
        Effect::fromStatus(status, value)
    }
}

#[no_mangle]
pub extern "C" fn outcome(
    mode: i32,
    status: i64,
    value: i64,
    next_status: i64,
    next_value: i64,
    cleanup: i64,
    cleanup_again: i64,
    defect: i64,
    transform: i64,
    field: i32,
) -> i64 {
    let first = first_result(status, value, defect);
    let next = Effect::fromStatus(next_status, next_value);
    let result = match mode {
        0 => Effect::fromStatus(status, value),
        1 => first.andThen(next),
        2 => first.recover(next),
        3 => first
            .withCleanup(cleanup)
            .withCleanup(cleanup_again)
            .recover(next),
        4 => first.withCleanup(cleanup).withCleanup(cleanup_again),
        5 => Effect::fail(status),
        6 => Effect::succeed(value),
        7 => Effect::die(status),
        8 => first.flatMap(next),
        9 => first.tap(next),
        10 => first.catchAll(next),
        11 => first.asValue(next_value),
        12 => first.mapAdd(next_value),
        13 => first.mapMultiply(next_value),
        19 | 20 => first,
        24 => Effect::succeedPlan(value).runPure(),
        25 => Effect::failPlan(status).runPure(),
        26 => Effect::diePlan(status).runPure(),
        27 => first.map(transform, next_value),
        28 => first.orElse(next),
        _ => return i64::MIN,
    };
    result_field(result, field)
}

#[no_mangle]
pub extern "C" fn plan(operation: i64, first: i64, second: i64, fallible: i64, field: i32) -> i64 {
    let plan = if fallible == 1 {
        Effect::trySync(operation, first, second)
    } else {
        Effect::sync(operation, first, second)
    };
    result_field(plan.runPure(), field)
}

#[no_mangle]
pub extern "C" fn pair(op1: i64, a: i64, b: i64, op2: i64, c: i64, d: i64, field: i32) -> i64 {
    let pair = Effect::allPure(Effect::sync(op1, a, b), Effect::sync(op2, c, d));
    match field {
        0 => pair.status,
        1 => pair.defect,
        2 => pair.cleanupStatus,
        3 => pair.first,
        4 => pair.second,
        5 => pair.count,
        6 => i64::from(pair.ok()),
        _ => i64::MIN,
    }
}

#[no_mangle]
pub extern "C" fn retry(
    attempts: i64,
    initial: i64,
    maximum: i64,
    status: i64,
    cleanup: i64,
    defect: i64,
    attempt: i64,
    field: i32,
) -> i64 {
    let policy = RetryPolicy::exponential(attempts, initial, maximum);
    let result = first_result(status, 0, defect).withCleanup(cleanup);
    match field {
        0 => i64::from(policy.valid()),
        1 => i64::from(policy.shouldRetry(attempt, result)),
        2 => policy.delayMs(attempt),
        _ => i64::MIN,
    }
}

#[no_mangle]
pub extern "C" fn deadline(start: i64, duration: i64, now: i64, field: i32) -> i64 {
    let deadline = Deadline::from_clock(start, duration);
    match field {
        0 => i64::from(deadline.valid()),
        1 => deadline.remaining_at(now),
        2 => i64::from(deadline.expired_at(now)),
        _ => i64::MIN,
    }
}
