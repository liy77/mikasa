//! In-process microbenchmark for VM calls. Run via:
//! cargo run -p astra-vm --example vm_calls_bench
use astra_vm::{interp::Interpreter, value::Value};
use mikasa_syntax::program::parse_program;
use std::{hint::black_box, time::Instant};

fn main() {
    for statements in [1, 24] {
        let body = "y += x;\n".repeat(statements);
        let src = format!("func int step(x: int) {{ mut y = 0; {body} return y }}");
        let ast = parse_program(&src);
        assert!(ast.errors.is_empty(), "{:?}", ast.errors);
        let mut vm = Interpreter::new();
        vm.load_program(&ast);
        let mut times = Vec::new();
        for trial in 0..25 {
            let start = Instant::now();
            for _ in 0..20_000 {
                let value = vm.call_fn("step", vec![Value::Int(black_box(2))]).unwrap();
                assert!(matches!(value, Value::Int(n) if n == 2 * statements as i64));
                black_box(value);
            }
            if trial >= 4 {
                times.push(start.elapsed());
            }
        }
        times.sort_unstable();
        println!(
            "statements={statements} calls=20000 n={} p50={:?} p95={:?}",
            times.len(),
            times[10],
            times[19]
        );
    }
}
