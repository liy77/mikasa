#![forbid(unsafe_code)]
//! Run with cargo run --release --locked -p astra-vm --example vm_value_display_bench.

use astra_vm::value::Value;
use std::{cell::RefCell, hint::black_box, rc::Rc, time::Instant};

const WARMUP: usize = 3;
const SAMPLES: usize = 21;

fn vector(values: Vec<Value>) -> Value {
    Value::Vec(Rc::new(RefCell::new(values)))
}

fn measure(name: &str, value: Value, per_sample: usize) {
    let expected = value.to_string();
    let len = expected.len();
    assert!(len > 0);
    let mut micros = [0; SAMPLES];
    for attempt in 0..(WARMUP + SAMPLES) {
        let start = Instant::now();
        for _ in 0..per_sample {
            let result = black_box(&value).to_string();
            assert_eq!(black_box(&result), &expected);
        }
        let elapsed = start.elapsed().as_micros();
        if attempt >= WARMUP {
            micros[attempt - WARMUP] = elapsed;
        }
    }
    micros.sort_unstable();
    let checksum = expected.bytes().fold(0_u64, |sum, byte| {
        sum.wrapping_mul(31).wrapping_add(u64::from(byte))
    });
    println!(
        "{name} n={SAMPLES} repetitions={per_sample} bytes={len} checksum={checksum} median_us={} p90_us={}",
        micros[SAMPLES / 2],
        micros[(SAMPLES * 9).div_ceil(10) - 1]
    );
}

fn main() {
    measure("flat", vector((0..4096).map(Value::Int).collect()), 128);
    let row = vector((0..64).map(Value::Int).collect());
    let rows = (0..64)
        .map(|i| Value::Tuple(vec![Value::Int(i), row.clone()]))
        .collect();
    measure("nested", Value::some(vector(rows)), 128);
}
