// The UI constructs only pure, bounded plans for the collection and cleanup demos.
#[allow(dead_code)]
mod effect {
    include!("../../../std/native_effect.rs");
    include!("../../../std/native_effect_collections.rs");
    include!("../../../std/native_effect_fx.rs");
    pub mod runtime {
        include!("../../../std/native_effect_runtime.rs");
    }
    use runtime as effect_runtime;
    include!("../../../std/native_effect_commands.rs");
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

fn pure_input(status: i64, value: i64, defect: i64) -> effect::EffectPlan {
    if defect != 0 {
        Effect::die_plan(status)
    } else if status != 0 {
        Effect::fail_plan(status)
    } else {
        Effect::succeed_plan(value)
    }
}

// Explicit scalar boundary. A deferred operation is never serialized as a pointer.
#[no_mangle]
pub extern "C" fn compose(
    mode: i32,
    status: i64,
    input: i64,
    defect: i64,
    next_status: i64,
    next_value: i64,
    other_status: i64,
    other_value: i64,
    op: i64,
    value: i64,
    code: i64,
    missing: i64,
    times: i64,
    left: i64,
    right: i64,
    field: i32,
) -> i64 {
    let plan = pure_input(status, input, defect);
    let next = pure_input(next_status, next_value, 0);
    let other = pure_input(other_status, other_value, 0);
    let result = match mode {
        80 => Effect::map(plan, op, value),
        81 => Effect::map_error(plan, value),
        82 => Effect::map_both(plan, op, value, code),
        83 => Effect::as_value(plan, value),
        84 => Effect::as_void(plan),
        85 => Effect::and_then(plan, next),
        86 => Effect::tap(plan, next),
        87 => Effect::tap_error(plan, next),
        88 => Effect::tap_defect(plan, next),
        89 => Effect::tap_cause(plan, next),
        90 => Effect::flip(plan),
        91 => Effect::ignore(plan),
        92 => Effect::ignore_cause(plan),
        93 => Effect::or_die(plan),
        94 => Effect::or_else_succeed(plan, value),
        95 => Effect::catch_if(plan, code, next),
        96 => Effect::catch_defect(plan, next),
        97 => Effect::catch_cause(plan, next),
        98 => Effect::match_effect(plan, next, other),
        99 => Effect::match_cause_effect(plan, next, other),
        100 => Effect::filter_or_fail(plan, value, code),
        101 => Effect::filter_or_else(plan, value, next),
        102 => Effect::zip_with(plan, next, op),
        103 => Effect::is_success(plan),
        104 => Effect::is_failure(plan),
        105 => Effect::on_error(plan, next),
        106 => Effect::on_error_if(plan, code, next),
        107 => Effect::on_exit(plan, next),
        108 => Effect::on_exit_if(plan, code, next),
        109 => Effect::on_interrupt(plan, next),
        110 => Effect::ensuring(plan, next),
        111 => Effect::acquire_use_release(plan, next, other),
        112 => Effect::when(plan, code),
        113 => Effect::from_option(code, value, missing),
        114 => Effect::from_result(code, value),
        115 => Effect::replicate_effect(plan, times),
        116 => Effect::while_loop(plan, times, op, value),
        117 => Effect::run_sync(plan),
        118 => Effect::first_success_of(plan, next, other),
        119 => Effect::reduce(plan, left, right, op),
        120 => Effect::find_first(left, right, value),
        121 => Effect::filter_map(plan, value, op, code),
        122 => Effect::filter_map_or_else(plan, value, op, code, next),
        123 => Effect::filter_map_or_fail(plan, value, op, code, missing),
        124 => Effect::catch_cause_if(plan, code, next),
        125 => Effect::interrupt(),
        126 => Effect::tap_error_tag(plan, code, next),
        127 => Effect::catch_tag(plan, code, next),
        128 => Effect::catch_tags(plan, code, left, next, other),
        129 => Effect::or_else(plan, next),
        130 => Effect::exit(plan),
        131 => Effect::sandbox(plan),
        _ => return i64::MIN,
    };
    result_field(result, field)
}

static SESSIONS: std::sync::OnceLock<std::sync::Mutex<effect::runtime::Sessions>> =
    std::sync::OnceLock::new();
#[no_mangle]
pub extern "C" fn session(id: i64, op: i64, a: i64, b: i64) -> i64 {
    let Ok(mut sessions) = SESSIONS.get_or_init(Default::default).lock() else {
        return -9;
    };
    if op == -1 {
        sessions.field(id, a)
    } else {
        sessions.dispatch(id, op, a, b)
    }
}

// These examples execute statically compiled native closures. The browser
// selects a lesson, its input and one of the three observable values.
#[no_mangle]
pub extern "C" fn typed_demo(mode: i32, n: i64, field: i32) -> i64 {
    use effect::Fx;
    if !(1..=50).contains(&n) || !(0..=2).contains(&field) {
        return i64::MIN;
    }
    let row = match mode {
        0 => {
            let fee = 3;
            let price = Fx::access::<i64, i64, i64>(|env| env + fee);
            let total = price.map::<i64>(|x| x * 2);
            [n, price.run(n).unwrap(), total.run(n).unwrap()]
        }
        1 => {
            let limit = 10;
            let base = Fx::succeed::<i64, i64, i64>(n);
            let check = base.map::<bool>(|x| x >= limit);
            [n, limit, check.fold(0, |_| -1, i64::from)]
        }
        2 => {
            let fee = 3;
            let square = |x| x * x + fee;
            [n, fee, Fx::apply::<i64, i64>(n, square)]
        }
        3 => {
            let stock = 12;
            let bill = Fx::make::<i64, i64, i64>(|x| if x > stock { Err(-7) } else { Ok(x * 5) });
            let safe = bill.catch_all(|_| 0);
            [n, bill.run(n).unwrap_or_else(|e| e), safe.run(n).unwrap()]
        }
        4 => {
            let rate = 5;
            let quantity = Fx::access::<i64, i64, i64>(|r| r + 1);
            let bill = Fx::access::<i64, i64, i64>(|x| x * rate);
            let total = quantity.flat_map::<i64>(|x| bill.run(x));
            [n, quantity.run(n).unwrap(), total.run(n).unwrap()]
        }
        5 => {
            let cost = Fx::access::<i64, i64, i64>(|x| x * 3);
            let shipping = Fx::succeed::<i64, i64, i64>(5);
            let sum = cost.zip_with(shipping, |a, b| a + b);
            [n, cost.run(n).unwrap(), sum.run(n).unwrap()]
        }
        6 => {
            let min = 8;
            let base = Fx::succeed::<i64, i64, i64>(n);
            let valid = base.filter_or_fail(|x| x >= min, |x| x - min);
            [n, min, valid.fold(0, |e| e, |v| v)]
        }
        7 => {
            let price = Fx::access::<i64, i64, i64>(|x| x * 5);
            let local = price.provide::<i64>(|x| x + 2);
            [n, price.run(n).unwrap(), local.run(n).unwrap()]
        }
        8 => {
            let failed = Fx::fail::<i64, i64, i64>(-7);
            let error = failed.map_error::<bool>(|e| e < 0);
            let fixed = error.recover::<i64>(|b| if b { Ok(n) } else { Err(-2) });
            [
                -7,
                i64::from(error.run(0).unwrap_err()),
                fixed.run(0).unwrap(),
            ]
        }
        9 => {
            let bonus = 3;
            let enabled = n >= 10;
            [
                n,
                i64::from(enabled),
                Fx::combine(n, enabled, |x, b| if b { x + bonus } else { x }),
            ]
        }
        10..=14 => saved::values(mode, n),
        15..=20 => graphs::values(mode, n),
        21..=27 => memory::values(mode, n),
        _ => return i64::MIN,
    };
    row[field as usize]
}

mod saved {
    use super::effect::{Fx, FxFn, FxPlan};
    fn offset(delta: i64) -> FxFn<i64, i64> {
        Fx::closure(move |x| x + delta)
    }
    fn scale(factor: i64) -> FxFn<i64, i64> {
        Fx::closure(move |x| x * factor)
    }
    fn use_saved(f: FxFn<i64, i64>, n: i64) -> i64 {
        f.call(n)
    }
    fn price(rate: i64, fee: i64) -> FxPlan<i64, i64, i64> {
        let base = Fx::access::<i64, i64, i64>(move |units| units * rate);
        base.map(move |x| x + fee)
    }
    fn checkout(p: FxPlan<i64, i64, i64>, n: i64) -> i64 {
        p.fold(n, |e| e, |x| x)
    }
    struct Money {
        cents: i64,
        paid: bool,
    }
    struct Receipt {
        amount: Money,
        units: i64,
    }
    struct Rejection {
        code: i64,
        missing: i64,
    }
    fn warehouse(stock: i64) -> FxPlan<Receipt, Rejection, i64> {
        Fx::make(move |n| {
            if n > stock {
                Err(Rejection {
                    code: 7,
                    missing: n - stock,
                })
            } else {
                Ok(Receipt {
                    amount: Money {
                        cents: n * 5,
                        paid: true,
                    },
                    units: n,
                })
            }
        })
    }
    pub(super) fn values(mode: i32, n: i64) -> [i64; 3] {
        match mode {
            10 => {
                let add = offset(n);
                [n, add.call(4), add.call(10)]
            }
            11 => [n, use_saved(offset(3), n), use_saved(scale(3), n)],
            12 => [n, checkout(price(3, 1), n), checkout(price(4, 2), n)],
            13 => [
                n,
                8,
                warehouse(8).fold(
                    n,
                    |e| {
                        debug_assert_eq!(e.code, 7);
                        -e.missing
                    },
                    |r| {
                        debug_assert!(r.amount.paid);
                        r.amount.cents
                    },
                ),
            ],
            14 => {
                let shortage = warehouse(8).map_error(|e| e.missing);
                let available = shortage.map(|r| r.units);
                let partial = available.catch_all(|missing| n - missing);
                [
                    n,
                    shortage.fold(n, |e| e, |_| 0),
                    partial.fold(n, |e| e, |x| x),
                ]
            }
            _ => [i64::MIN; 3],
        }
    }
}

mod graphs {
    use super::effect::{Fx, FxFn, FxHeap, FxObject};
    fn counter(step: i64) -> FxFn<i64, i64> {
        Fx::recursive(move |again, x| if x <= 0 { 0 } else { step + again.call(x - 1) })
    }
    fn order<T>(n: i64, item: T) -> Result<Result<T, i64>, i64> {
        if n > 16 {
            Err(-2)
        } else if n > 8 {
            Ok(Err(-7))
        } else {
            Ok(Ok(item))
        }
    }
    pub(super) fn values(mode: i32, n: i64) -> [i64; 3] {
        if mode == 15 {
            return [n, 3, counter(3).call(n)];
        }
        if mode == 16 {
            let plan = Fx::make(|x| order(x, x * 5));
            return [
                n,
                i64::from(n <= 16),
                plan.fold(n, |e| e, |inner| inner.unwrap_or_else(|e| e)),
            ];
        }
        let heap = FxHeap::open();
        let root = heap.alloc();
        let row = match mode {
            17 => {
                root.put(1, n * 5);
                root.flag(2, true);
                root.append_byte(n + 32);
                [n, root.read(1).value, root.byte_at(0)]
            }
            18 => {
                let leaf = heap.alloc();
                root.put(0, n);
                leaf.put(0, n + 1);
                root.link(1, leaf);
                leaf.link(1, root);
                let next = root.child(1);
                [n, next.read(0).value, next.child(1).read(0).value]
            }
            19 => {
                let child = heap.alloc();
                let orphan = heap.alloc();
                root.link(0, child);
                orphan.link(0, orphan);
                if n > 8 {
                    root.link(1, orphan);
                }
                [heap.size(), heap.collect(root), heap.size()]
            }
            20 => {
                root.put(0, n * 2);
                let plan = Fx::make::<Result<FxObject, i64>, i64, i64>(|x| order(x, root));
                let result = match plan.run(n) {
                    Ok(Ok(node)) => node.read(0).value,
                    Ok(Err(e)) | Err(e) => e,
                };
                [n, heap.size(), result]
            }
            _ => [i64::MIN; 3],
        };
        if heap.close() == 0 {
            row
        } else {
            [i64::MIN; 3]
        }
    }
}

mod memory {
    use super::effect::{Fx, FxBox, FxFn};
    fn saved(step: i64) -> FxBox<FxFn<i64, i64>> {
        Fx::boxed(Fx::closure(move |x| x + step))
    }
    struct Point {
        x: i64,
        y: i64,
    }
    struct Player {
        pos: Point,
        active: bool,
    }
    pub(super) fn values(mode: i32, n: i64) -> [i64; 3] {
        match mode {
            21 => {
                let slot = Fx::boxed(Player {
                    pos: Point { x: n, y: n + 3 },
                    active: n <= 8,
                });
                let player = slot.take();
                [player.pos.x, player.pos.y, i64::from(player.active)]
            }
            22 => {
                let v = Fx::boxed(vec![n, n * 2, n * 3]).take();
                [v[0], v[1], v[2]]
            }
            23 => {
                let slot = Fx::boxed(if n > 8 { Err(-7) } else { Ok(n * 5) });
                [n, 8, slot.take().unwrap_or(0)]
            }
            24 => {
                let node = Fx::scoped(|heap| {
                    let item = heap.alloc();
                    item.put(0, n);
                    item.link(1, item);
                    item
                });
                [n, i64::from(node.id > 0), i64::from(node.kind(0) == -2)]
            }
            25 => Fx::scoped(|heap| {
                let root = heap.alloc();
                let start = heap.size();
                let peak = Fx::region(heap, |area| {
                    let temp = area.alloc();
                    temp.link(0, temp);
                    if n > 8 {
                        root.link(1, temp);
                    }
                    area.size()
                });
                [start, peak, heap.size()]
            }),
            26 => {
                let live = Fx::scoped(|heap| {
                    for _ in 0..n {
                        let peak = Fx::region(heap, |area| {
                            let a = area.alloc();
                            let b = area.alloc();
                            a.link(0, b);
                            b.link(0, a);
                            area.size()
                        });
                        if peak != 2 {
                            return -1;
                        }
                    }
                    heap.size()
                });
                [n, n * 2, live]
            }
            27 => {
                let add = saved(n).take();
                [n, add.call(4), add.call(10)]
            }
            _ => [i64::MIN; 3],
        }
    }
}
