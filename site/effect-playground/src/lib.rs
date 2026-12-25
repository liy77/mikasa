// The browser only supplies bounded integers and a monotonic clock reading.
// All outcomes, composition, policy and deadline arithmetic use this same
// library source as the native Mikasa and Rust backends.
#[path = "../../../std/native_effect.rs"]
#[allow(dead_code)]
mod effect;

use effect::{Deadline, Effect, EffectResult, RetryPolicy};

#[no_mangle]
pub extern "C" fn outcome(
    mode: i32,
    status: i64,
    value: i64,
    next_status: i64,
    next_value: i64,
    cleanup: i64,
    cleanup_again: i64,
    field: i32,
) -> i64 {
    let first = Effect::fromStatus(status, value);
    let next = Effect::fromStatus(next_status, next_value);
    let result: EffectResult = match mode {
        0 => first,
        1 => first.andThen(next),
        2 => first.recover(next),
        3 => first
            .withCleanup(cleanup)
            .withCleanup(cleanup_again)
            .recover(next),
        4 => first.withCleanup(cleanup).withCleanup(cleanup_again),
        5 => Effect::fail(status),
        _ => return i64::MIN,
    };
    match field {
        0 => result.status,
        1 => result.value,
        2 => result.cleanupStatus,
        3 => i64::from(result.ok()),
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
    attempt: i64,
    field: i32,
) -> i64 {
    let policy = RetryPolicy::exponential(attempts, initial, maximum);
    let result = Effect::fromStatus(status, 0).withCleanup(cleanup);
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
