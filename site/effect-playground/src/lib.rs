// The UI constructs only pure, bounded plans for the collection and cleanup demos.
#[allow(dead_code)]
mod effect {
    include!("../../../std/native_effect.rs");
    include!("../../../std/native_effect_collections.rs");
    impl EffectPlan {
        pub fn run(&self) -> EffectResult {
            self.run_pure()
        }
    }
}
use effect::{Deadline, Effect, EffectList, EffectResult, RetryPolicy};

fn result_field(result: EffectResult, field: i32) -> i64 {
    match field {
        0 => result.status,
        1 => result.value,
        2 => result.cleanup_status,
        3 => i64::from(result.ok()),
        4 => result.defect,
        5 => i64::from(result.is_failure()),
        6 => i64::from(result.is_defect()),
        _ => i64::MIN,
    }
}

fn first_result(status: i64, value: i64, defect: i64) -> EffectResult {
    if defect == 1 {
        Effect::die(status)
    } else {
        Effect::from_status(status, value)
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
    let next = Effect::from_status(next_status, next_value);
    let result = match mode {
        0 => Effect::from_status(status, value),
        1 => first.and_then(next),
        2 => first.recover(next),
        3 => first
            .with_cleanup(cleanup)
            .with_cleanup(cleanup_again)
            .recover(next),
        4 => first.with_cleanup(cleanup).with_cleanup(cleanup_again),
        5 => Effect::fail(status),
        6 => Effect::succeed(value),
        7 => Effect::die(status),
        8 => first.flat_map(next),
        9 => first.tap(next),
        10 => first.catch_all(next),
        11 => first.as_value(next_value),
        12 => first.map_add(next_value),
        13 => first.map_multiply(next_value),
        19 | 20 => first,
        24 => Effect::succeed_plan(value).run_pure(),
        25 => Effect::fail_plan(status).run_pure(),
        26 => Effect::die_plan(status).run_pure(),
        27 => first.map(transform, next_value),
        28 => first.or_else(next),
        _ => return i64::MIN,
    };
    result_field(result, field)
}

#[no_mangle]
pub extern "C" fn plan(operation: i64, first: i64, second: i64, fallible: i64, field: i32) -> i64 {
    let plan = if fallible == 1 {
        Effect::try_sync(operation, first, second)
    } else {
        Effect::sync(operation, first, second)
    };
    result_field(plan.run_pure(), field)
}

#[no_mangle]
pub extern "C" fn pair(op1: i64, a: i64, b: i64, op2: i64, c: i64, d: i64, field: i32) -> i64 {
    let pair = Effect::all_pure(Effect::sync(op1, a, b), Effect::sync(op2, c, d));
    match field {
        0 => pair.status,
        1 => pair.defect,
        2 => pair.cleanup_status,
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
    let result = first_result(status, 0, defect).with_cleanup(cleanup);
    match field {
        0 => i64::from(policy.valid()),
        1 => i64::from(policy.should_retry(attempt, result)),
        2 => policy.delay_ms(attempt),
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

#[no_mangle]
pub extern "C" fn policy(mode: i32, attempts: i64, delay: i64, attempt: i64, field: i32) -> i64 {
    let policy = match mode {
        38 => RetryPolicy::fixed(attempts, delay),
        39 => RetryPolicy::immediate(attempts),
        _ => return i64::MIN,
    };
    if field == 0 {
        i64::from(policy.valid())
    } else {
        policy.delay_ms(attempt)
    }
}

#[no_mangle]
pub extern "C" fn ensuring(op: i64, a: i64, b: i64, cleanup: i64, field: i32) -> i64 {
    let done = if cleanup == 0 {
        Effect::succeed_plan(0)
    } else {
        Effect::fail_plan(cleanup)
    };
    result_field(Effect::sync(op, a, b).ensuring(done), field)
}

// One invocation per demo, followed by scalar reads. No handle crosses into JS.
thread_local! {
    static OUTPUT: std::cell::Cell<[i64; 16]> = const { std::cell::Cell::new([0; 16]) };
}

#[no_mangle]
pub extern "C" fn output_field(field: usize) -> i64 {
    OUTPUT.with(|cell| cell.get()[field])
}

#[no_mangle]
pub extern "C" fn collection(
    mode: i32,
    op1: i64,
    a: i64,
    b: i64,
    op2: i64,
    c: i64,
    d: i64,
    index: i64,
    fail_at: i32,
) {
    let mut out = [0; 16];
    let list = EffectList::create();
    out[7] = i64::from(list.valid());
    out[8] = list.count();
    let mut result = Effect::succeed(0);
    if mode == 42 {
        out[9] = list.push(Effect::succeed_plan(1));
        out[10] = list.push(Effect::succeed_plan(2));
    } else if mode == 18 {
        for (i, temperature) in [a, b, c, d].into_iter().enumerate() {
            list.push(if i as i32 == fail_at {
                Effect::fail_plan(-7)
            } else {
                Effect::succeed_plan(temperature)
            });
        }
    } else if matches!(mode, 43 | 44 | 46..=48) {
        out[9] = list.push(Effect::sync(op1, a, b));
        out[10] = list.push(Effect::sync(op2, c, d));
    }
    out[11] = list.count();
    if mode == 44 {
        result = list.at(index).run_pure();
    } else if matches!(mode, 18 | 46..=48) {
        let batch = Effect::all(list);
        out[7] = i64::from(batch.ok());
        out[8] = batch.count;
        for i in 0..batch.count {
            out[9 + i as usize] = batch.value_at(i).value;
        }
        result = if mode == 47 {
            batch.value_at(index)
        } else {
            EffectResult {
                status: batch.status,
                value: batch.count,
                defect: batch.defect,
                cleanup_status: batch.cleanup_status,
            }
        };
        out[13] = batch.close();
        if mode == 48 {
            out[9] = batch.value_at(0).status;
            result = Effect::from_status(out[13], out[13]);
        }
    }
    out[14] = list.close();
    out[15] = i64::from(list.valid());
    for field in 0..7 {
        out[field as usize] = result_field(result, field);
    }
    OUTPUT.with(|cell| cell.set(out));
}
