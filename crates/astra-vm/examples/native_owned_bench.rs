//! Microbenchmark for AST ownership in the native compiler. Parsing, copying the fixture
//! for the next sample, file I/O and process startup are all outside the timer.
use astra_vm::native::{compile, compile_owned, Target::LinuxX64};
use mikasa_syntax::program::{parse_program, Program};
use std::hint::black_box;
use std::time::Instant;

fn bench(source: &Program, consume: bool) -> Vec<u128> {
    let mut ns = Vec::new();
    for rep in 0..64 {
        let fixture = source.clone();
        let start = Instant::now();
        let code = if consume {
            compile_owned(fixture, LinuxX64)
        } else {
            compile(&fixture, LinuxX64)
        };
        let elapsed = start.elapsed().as_nanos();
        black_box(code.unwrap());
        if rep >= 8 {
            ns.push(elapsed);
        }
    }
    ns.sort_unstable();
    ns
}

fn main() {
    let src = (0..700)
        .map(|i| format!("func int test{i}(x: int) {{ mut y = x + {i}; y += 2; return y * 3 }}\n"))
        .collect::<String>()
        + "func main() { println(test699(3)) }\n";
    let ast = parse_program(&src);
    assert!(ast.errors.is_empty());
    let first = bench(&ast, false);
    let second = bench(&ast, true);
    let reverse_owned = bench(&ast, true);
    let reverse_borrowed = bench(&ast, false);
    for (kind, times) in [
        ("borrowed first", first),
        ("owned second", second),
        ("owned first", reverse_owned),
        ("borrowed second", reverse_borrowed),
    ] {
        println!("{kind}: median {} us", times[times.len() / 2] / 1000);
    }
}
