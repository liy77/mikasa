//! Measure repeated calls through WasmRuntime; compilation and instantiation
//! are outside the timing window. Pass the number of calls per sample.
use astra_vm::wasm::{WasmArg, WasmRet, WasmRuntime};
use std::{
    hint::black_box,
    path::PathBuf,
    time::{Duration, Instant},
};

fn measure(mut call: impl FnMut(), count: usize) -> (Duration, Duration) {
    let mut samples = Vec::with_capacity(11);
    for trial in 0..13 {
        let start = Instant::now();
        for _ in 0..count {
            call();
        }
        if trial >= 2 {
            samples.push(start.elapsed());
        }
    }
    samples.sort_unstable();
    (
        samples[samples.len() / 2],
        samples[samples.len() * 95 / 100],
    )
}

fn report(label: &str, count: usize, call: impl FnMut()) {
    let (p50, p95) = measure(call, count);
    println!(
        "{label:12} n={count} p50={:.1}ns/call p95={:.1}ns/call",
        p50.as_secs_f64() * 1e9 / count as f64,
        p95.as_secs_f64() * 1e9 / count as f64,
    );
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let fixture = PathBuf::from(
        args.next()
            .expect("usage: wasm_bridge_bench <rich_fixture.rs> [calls_per_sample]"),
    );
    let count = args
        .next()
        .map(|arg| arg.to_str().unwrap().parse().unwrap())
        .unwrap_or(100_000usize);
    assert!(count > 0);
    let wasm = wat::parse_str(
        r#"(module (func (export "add") (param i64 i64) (result i64)
                            local.get 0 local.get 1 i64.add))"#,
    )
    .unwrap();
    let mut scalar = WasmRuntime::from_wasm(&wasm).unwrap();
    let numbers = [WasmArg::Int(20), WasmArg::Int(22)];
    assert_eq!(scalar.call("add", &numbers).unwrap(), WasmRet::Int(42));
    report("scalar", count, || {
        black_box(scalar.call(black_box("add"), black_box(&numbers)).unwrap());
    });
    report("raw-i64", count, || {
        black_box(
            scalar
                .call_i64(black_box("add"), black_box(&[20, 22]))
                .unwrap(),
        );
    });

    let names = ["echo_text".into(), "echo_ints".into(), "echo_words".into()];
    let mut rich = WasmRuntime::from_rs_named(&fixture, &names).unwrap();
    let text = String::from("Astra: rápido, sem tocar no Python.");
    let ints = (0..64).collect::<Vec<i64>>();
    let words = ["Mikasa", "🔥", "Astra", ""].map(str::to_owned).to_vec();
    for (name, arg, expected) in [
        ("echo_text", WasmArg::Str(text.clone()), WasmRet::Str(text)),
        (
            "echo_ints",
            WasmArg::VecI64(ints.clone()),
            WasmRet::VecI64(ints),
        ),
        (
            "echo_words",
            WasmArg::VecString(words.clone()),
            WasmRet::VecString(words),
        ),
    ] {
        let args = [arg];
        assert_eq!(rich.call(name, &args).unwrap(), expected);
        report(name, count, || {
            black_box(rich.call(black_box(name), black_box(&args)).unwrap());
        });
    }
}
