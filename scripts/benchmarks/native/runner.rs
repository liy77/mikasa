//! Standalone harness; invoke via scripts/bench_astra_rust_c.sh.
#![forbid(unsafe_code)]
use std::fmt::Write;
use std::process::{Command, Output};
use std::time::Instant;
use std::{env, fs};

const LABELS: [&str; 3] = ["mikasa", "rust", "c"];
const EXT: [&str; 3] = ["mika", "rs", "c"];
const CASES: [(&str, i64); 7] = [
    ("recurrence", 1_766_709_249),
    ("addsub", 6_340_620_445_103),
    ("branch", 743_708),
    ("calls", 28_712),
    ("signed", 66_813_327),
    ("links", 131_068_846_558),
    ("scale", 130_816),
];
// Each language occupies each ordinal once during warmup, then four times
// during measurement. Both permutations for any adjacent pair are exercised.
const ORDER: [[usize; 3]; 6] = [
    [0, 1, 2],
    [1, 2, 0],
    [2, 0, 1],
    [0, 2, 1],
    [2, 1, 0],
    [1, 0, 2],
];
const WARMUP: usize = 3;
const SAMPLES: usize = 12;

struct Toolchain([std::ffi::OsString; 3]);

impl Toolchain {
    fn compile(&self, tool: usize, name: &str, out: &str) -> Command {
        let mut command = Command::new(&self.0[tool]);
        let source = format!("{name}.{}", EXT[tool]);
        match tool {
            0 => command.args(["build", &source, "--native", "--target", "linux-x86_64"]),
            1 => command.args([
                "--edition=2021",
                "-C",
                "opt-level=3",
                "-C",
                "overflow-checks=yes",
                "-C",
                "panic=abort",
                &source,
            ]),
            2 => command.args(["-std=c23", "-O3", &source]),
            _ => unreachable!(),
        };
        command.args(["-o", out]);
        command
    }
}

fn execute(mut cmd: Command) -> (u128, Output) {
    let start = Instant::now();
    let output = cmd.output().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    (start.elapsed().as_nanos(), output)
}

fn succeeded(output: &Output, name: &str, tool: usize) {
    assert!(
        output.status.success(),
        "{name}/{}: {}\n{}",
        LABELS[tool],
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
}

fn build_scale() {
    let mut mikasa = String::new();
    let mut rust = String::new();
    let mut c = String::from("#include \"checked.h\"\n");
    for n in 0..512 {
        writeln!(mikasa, "func int f{n}(x: int) {{ return x + {n} }}").unwrap();
        writeln!(rust, "fn f{n}(x: i64) -> i64 {{ x + {n} }}").unwrap();
        writeln!(
            c,
            "static int64_t f{n}(int64_t x) {{ return add(x, {n}); }}"
        )
        .unwrap();
    }
    mikasa += "func main() {\nmut acc = 0\n";
    rust += "fn main() {\nlet mut acc = 0i64;\n";
    c += "int main(void) {\nint64_t acc = 0;\n";
    for n in 0..512 {
        writeln!(mikasa, "acc = f{n}(acc)").unwrap();
        writeln!(rust, "acc = f{n}(acc);").unwrap();
        writeln!(c, "acc = f{n}(acc);").unwrap();
    }
    mikasa += "println(acc)\n}\n";
    rust += "println!(\"{acc}\");\n}\n";
    c += "return answer(acc);\n}\n";
    fs::write("scale.mika", mikasa).unwrap();
    fs::write("scale.rs", rust).unwrap();
    fs::write("scale.c", c).unwrap();
}

fn probes(tools: &Toolchain) {
    // Check the cause too: a broken binary or a segfault isn't an overflow trap.
    for (name, op, helper, a, b, rust_reason) in [
        ("add_max", "+", "add", i64::MAX, 1, "overflow"),
        ("sub_min", "-", "sub", i64::MIN, 1, "overflow"),
        ("mul_max", "*", "mul", i64::MAX, 2, "overflow"),
        ("rem_min", "%", "rem", i64::MIN, -1, "overflow"),
        ("rem_zero", "%", "rem", 123, 0, "zero"),
    ] {
        fs::write(format!("{name}.mika"), format!(
            "func int probe(a: int, b: int) {{ return a {op} b }}\nfunc main() {{ println(probe({a}, {b})) }}\n"
        )).unwrap();
        fs::write(format!("{name}.rs"), format!(
            "fn probe(a:i64,b:i64)->i64 {{ a {op} b }}\nfn main() {{ println!(\"{{}}\", probe({a}, {b})); }}\n"
        )).unwrap();
        let input = if a == i64::MIN {
            "INT64_MIN".to_string()
        } else {
            a.to_string()
        };
        fs::write(
            format!("{name}.c"),
            format!(
            "#include \"checked.h\"\nint main(void) {{ return answer({helper}({input}, {b})); }}\n"
        ),
        )
        .unwrap();
        for (tool, label) in LABELS.iter().enumerate() {
            let path = format!("./{name}-{label}.out");
            succeeded(&execute(tools.compile(tool, name, &path)).1, name, tool);
            let (_, output) = execute(Command::new(path));
            let stderr = String::from_utf8_lossy(&output.stderr);
            let reason = if tool == 1 {
                rust_reason
            } else {
                "integer overflow or division by zero"
            };
            assert!(
                !output.status.success() && output.stdout.is_empty() && stderr.contains(reason),
                "{name}/{label}: expected a checked error, got {:?} ({stderr})",
                output.status
            );
        }
        println!("probe={name} ok=all");
    }
}

fn bench(tools: &Toolchain, name: &str, expected: i64, smoke: bool) {
    let expected = format!("{expected}\n");
    let n = if smoke { 1 } else { WARMUP + SAMPLES };
    for phase in ["compile", "run"] {
        let mut samples = [[0_u128; SAMPLES]; 3];
        for round in 0..n {
            let permutation = if round < WARMUP {
                round
            } else {
                (round - WARMUP) % ORDER.len()
            };
            for tool in ORDER[permutation] {
                let path = format!("./{name}-{}-{round}.out", LABELS[tool]);
                let command = if phase == "compile" {
                    tools.compile(tool, name, &path)
                } else {
                    Command::new(&path)
                };
                let (ns, output) = execute(command);
                succeeded(&output, name, tool);
                if phase == "run" {
                    assert_eq!(
                        output.stdout,
                        expected.as_bytes(),
                        "bad result: {name}/{}",
                        LABELS[tool]
                    );
                    assert!(
                        output.stderr.is_empty(),
                        "unexpected diagnostic: {name}/{}",
                        LABELS[tool]
                    );
                    fs::remove_file(&path).unwrap();
                }
                if round >= WARMUP {
                    samples[tool][round - WARMUP] = ns;
                }
            }
        }
        // Scale only checks equality, since an optimizer can eliminate every call.
        if smoke || (name == "scale" && phase == "run") {
            continue;
        }
        for (label, data) in LABELS.iter().zip(samples) {
            report(name, phase, label, data);
        }
    }
    println!("verified={name} checksum={} ok=all", expected.trim());
}

fn report(name: &str, phase: &str, label: &str, raw: [u128; SAMPLES]) {
    let mut data = raw;
    data.sort_unstable();
    let median = (data[SAMPLES / 2 - 1] + data[SAMPLES / 2]) / 2;
    let p90 = data[(SAMPLES * 9).div_ceil(10) - 1];
    println!(
        "{name} {phase} {label} n={SAMPLES} median_us={:.3} p90_us={:.3} raw_ns={raw:?}",
        median as f64 / 1_000.0,
        p90 as f64 / 1_000.0
    );
}

fn bounded_control(cc: &std::ffi::OsStr, astra: Option<&Toolchain>) {
    // Never pass arbitrary input, overflow tests, or scale to this reference.
    let labels = [
        if astra.is_some() {
            "mikasa-checked"
        } else {
            "c-checked"
        },
        "c-bounded",
    ];
    for (name, expected) in CASES {
        if name == "scale" {
            continue;
        }
        let expected = format!("{expected}\n");
        let input = fs::read_to_string(format!("{name}.c")).unwrap();
        assert_eq!(input.matches("#include \"checked.h\"").count(), 1);
        fs::write("bounded.c", input.replace("\"checked.h\"", "\"bounded.h\"")).unwrap();
        for (i, label) in labels.iter().enumerate() {
            // AOT output won't replace an existing executable. Use a new
            // name for every workload so neither compiler inherits an output.
            let out = format!("./{name}-{label}.out");
            if let Some(tools) = astra.filter(|_| i == 0) {
                succeeded(&execute(tools.compile(0, name, &out)).1, name, 0);
            } else {
                let src = if i == 0 {
                    format!("{name}.c")
                } else {
                    "bounded.c".into()
                };
                let mut cmd = Command::new(cc);
                cmd.args(["-std=c23", "-O3", &src, "-o", &out]);
                succeeded(&execute(cmd).1, name, 2);
            }
        }
        let mut samples = [[0_u128; SAMPLES]; 2];
        for round in 0..WARMUP + SAMPLES {
            for variant in [round % 2, 1 - round % 2] {
                let label = labels[variant];
                let (ns, output) = execute(Command::new(format!("./{name}-{label}.out")));
                succeeded(&output, name, if label == "mikasa-checked" { 0 } else { 2 });
                assert_eq!(
                    output.stdout,
                    expected.as_bytes(),
                    "bad result: {name}/{label}"
                );
                assert!(
                    output.stderr.is_empty(),
                    "unexpected diagnostic: {name}/{label}"
                );
                if round >= WARMUP {
                    samples[variant][round - WARMUP] = ns;
                }
            }
        }
        for (label, data) in labels.iter().zip(samples) {
            report(name, "control", label, data);
        }
        println!("verified={name} checksum={} ok=both", expected.trim());
    }
}

fn main() {
    let mut args = env::args_os().skip(1);
    let mode = args.next().unwrap();
    if mode == "control" {
        return bounded_control(&args.next().unwrap(), None);
    }
    let smoke = mode == "smoke";
    let tools = Toolchain([
        args.next().unwrap(),
        args.next().unwrap(),
        args.next().unwrap(),
    ]);
    if mode == "compare-bounded" {
        return bounded_control(&tools.0[2], Some(&tools));
    }
    let selected = args.next().unwrap();
    assert!(
        selected == "all" || CASES.iter().any(|(name, _)| selected == *name),
        "unknown benchmark: {selected:?}"
    );
    probes(&tools);
    if selected == "all" || selected == "scale" {
        build_scale();
    }
    for (name, expected) in CASES {
        if selected == "all" || selected == name {
            bench(&tools, name, expected, smoke);
        }
    }
}
