//! Paired timing of two Astra revisions, independent of compiler build time.
#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Output};
use std::time::Instant;
use std::{env, fs};

const CASES: [(&str, i64); 6] = [
    ("recurrence", 1_766_709_249),
    ("addsub", 6_340_620_445_103),
    ("branch", 743_708),
    ("calls", 28_712),
    ("signed", 66_813_327),
    ("links", 131_068_846_558),
];
const WARMUP: usize = 4;
const SAMPLES: usize = 20;

fn execute(mut command: Command) -> (u128, Output) {
    let start = Instant::now();
    let out = command
        .output()
        .unwrap_or_else(|e| panic!("{command:?}: {e}"));
    let elapsed = start.elapsed().as_nanos();
    assert!(
        out.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    (elapsed, out)
}

fn median(samples: &mut [f64]) -> f64 {
    samples.sort_unstable_by(f64::total_cmp);
    (samples[(samples.len() - 1) / 2] + samples[samples.len() / 2]) / 2.0
}

fn report(name: &str, phase: &str, samples: &[[u128; SAMPLES]; 2]) {
    let old = median(&mut samples[0].map(|n| n as f64)) / 1_000.0;
    let new = median(&mut samples[1].map(|n| n as f64)) / 1_000.0;
    let mut paired = std::array::from_fn::<_, SAMPLES, _>(|i| {
        100.0 * (samples[0][i] as f64 - samples[1][i] as f64) / samples[0][i] as f64
    });
    let improvement = median(&mut paired);
    let wins = (0..SAMPLES)
        .filter(|&i| samples[1][i] < samples[0][i])
        .count();
    println!(
        "{name} {phase} n={SAMPLES} before_us={old:.3} after_us={new:.3} paired_less_time_pct={improvement:.2} after_wins={wins}/{SAMPLES} before_raw_ns={:?} after_raw_ns={:?}",
        samples[0], samples[1]
    );
}

fn aot(compilers: &[OsString; 2], fixtures: &Path) {
    let executables = ["./before.out", "./after.out"];
    for (name, checksum) in CASES {
        let source = fixtures.join(format!("{name}.mika"));
        let expected = format!("{checksum}\n");
        let mut compile = [[0; SAMPLES]; 2];
        let mut run = [[0; SAMPLES]; 2];
        for round in 0..WARMUP + SAMPLES {
            let order = [round % 2, 1 - round % 2];
            let elapsed = order.map(|i| {
                let mut command = Command::new(&compilers[i]);
                command.args([
                    "build",
                    "--native",
                    "--target",
                    "linux-x86_64",
                    "-o",
                    executables[i],
                ]);
                command.arg(&source);
                execute(command).0
            });
            let ran = order.map(|i| {
                let (ns, out) = execute(Command::new(executables[i]));
                assert_eq!(
                    out.stdout,
                    expected.as_bytes(),
                    "wrong checksum for {name}/{}",
                    executables[i]
                );
                assert!(
                    out.stderr.is_empty(),
                    "unexpected diagnostic for {name}/{}",
                    executables[i]
                );
                ns
            });
            for exe in executables {
                fs::remove_file(exe).expect("remove the checked executable before the next round");
            }
            if round >= WARMUP {
                for (index, i) in order.into_iter().enumerate() {
                    compile[i][round - WARMUP] = elapsed[index];
                    run[i][round - WARMUP] = ran[index];
                }
            }
        }
        report(name, "compile", &compile);
        report(name, "run", &run);
    }
}

fn parse_jit_timing(stderr: &[u8]) -> (u128, u128) {
    let stderr = std::str::from_utf8(stderr).expect("JIT timing must be UTF-8");
    let [compile, run, repeats]: [&str; 3] = stderr
        .trim_end()
        .strip_prefix("astra jit: ")
        .expect("JIT timing line")
        .split(' ')
        .collect::<Vec<_>>()
        .try_into()
        .expect("expected exactly one JIT timing line");
    assert_eq!(repeats, "repeats=1");
    let from_us = |field: &str, key: &str| -> u128 {
        field
            .strip_prefix(key)
            .expect("timing key")
            .parse::<u64>()
            .expect("timing value") as u128
            * 1000
    };
    (from_us(compile, "compile_us="), from_us(run, "run_us="))
}

fn jit(compilers: &[OsString; 2], fixtures: &Path) {
    for (name, checksum) in CASES {
        let source = fixtures.join(format!("{name}.mika"));
        let expected = format!("{checksum}\n");
        let mut total = [[0; SAMPLES]; 2];
        let mut compile = [[0; SAMPLES]; 2];
        let mut run = [[0; SAMPLES]; 2];
        for round in 0..WARMUP + SAMPLES {
            for i in [round % 2, 1 - round % 2] {
                let mut command = Command::new(&compilers[i]);
                command
                    .arg("jit")
                    .arg(&source)
                    .args(["--timings", "--repeat", "1"]);
                let (elapsed, out) = execute(command);
                assert_eq!(
                    out.stdout,
                    expected.as_bytes(),
                    "wrong checksum for {name}/{i}"
                );
                let (prepare, guest) = parse_jit_timing(&out.stderr);
                if round >= WARMUP {
                    let index = round - WARMUP;
                    total[i][index] = elapsed;
                    compile[i][index] = prepare;
                    run[i][index] = guest;
                }
            }
        }
        report(name, "jit-total", &total);
        report(name, "jit-prepare", &compile);
        report(name, "jit-run", &run);
    }
}

fn main() {
    let [mode, old, new, fixtures]: [_; 4] = env::args_os()
        .skip(1)
        .collect::<Vec<_>>()
        .try_into()
        .expect("MODE BEFORE AFTER FIXTURES");
    let compilers = [old, new];
    let fixtures = Path::new(&fixtures);
    match mode.to_str() {
        Some("aot") => aot(&compilers, fixtures),
        Some("jit") => jit(&compilers, fixtures),
        _ => panic!("invalid timing mode: {mode:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_jit_timing;

    #[test]
    fn reads_microseconds_as_nanoseconds() {
        assert_eq!(
            parse_jit_timing(b"astra jit: compile_us=122 run_us=7900 repeats=1\n"),
            (122_000, 7_900_000)
        );
    }

    #[test]
    #[should_panic]
    fn does_not_accept_extra_guest_diagnostics() {
        parse_jit_timing(b"astra jit: compile_us=122 run_us=7900 repeats=1\nextra\n");
    }
}
