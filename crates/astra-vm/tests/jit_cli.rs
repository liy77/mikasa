//! Exercise the installed CLI surface, not a simulated JIT or a host compiler.
#![forbid(unsafe_code)]

#[cfg(not(feature = "jit"))]
#[test]
fn disabled_jit_has_an_actionable_error_and_never_interprets() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(["jit", "not-required.mika"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--features jit"));
}

#[cfg(all(
    feature = "jit",
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
mod enabled {
    use std::{
        fs,
        path::PathBuf,
        process::{Command, Output},
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Project(PathBuf);

    impl Project {
        fn new(src: &str) -> Self {
            static ID: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "astra-jit-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("main.mika"), src).unwrap();
            Self(dir)
        }

        fn astra(&self, command: &str, args: &[&str]) -> Output {
            Command::new(env!("CARGO_BIN_EXE_astra"))
                .current_dir(&self.0)
                .env("PATH", "")
                .arg(command)
                .args(args)
                .output()
                .unwrap()
        }

        fn run(&self, args: &[&str]) -> Output {
            self.astra("jit", args)
        }

        fn native(&self) -> Output {
            let build = self.astra("build", &["--native", "--output", "program.exe"]);
            assert!(build.status.success(), "{build:?}");
            Command::new(self.0.join("program.exe"))
                .current_dir(&self.0)
                .env("PATH", "")
                .output()
                .unwrap()
        }
    }

    impl Drop for Project {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn stdout(src: &str) -> String {
        let out = Project::new(src).run(&[]);
        assert!(out.status.success(), "{src}: {out:?}");
        assert!(out.stderr.is_empty(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    fn reuses_code_but_restarts_locals_with_no_tools_on_path() {
        let project = Project::new(
            "func int fac(x: int) { if x <= 1 { return 1 }; return x * fac(x - 1) }\nfunc main() { mut total = 0; for i in 1..5 { total += fac(i) }; println(total) }",
        );
        let out = project.run(&["--repeat", "3", "--timings"]);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, b"33\n33\n33\n");
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert_eq!(stderr.lines().count(), 1);
        assert!(stderr.starts_with("astra jit: compile_us="));
        assert!(stderr.contains(" run_us="));
        assert!(stderr.trim_end().ends_with(" repeats=3"));
        assert_eq!(fs::read_dir(&project.0).unwrap().count(), 1);
    }

    #[test]
    fn preserves_output_order_strings_interpolation_and_stderr() {
        let project = Project::new(
            r#"
            func int side(n: int) { print(n); return n * 2 }
            func string greeting() { return "olá" }
            func main() {
                println("a={} b={}",side(2),side(7))
                msg = greeting()
                println("msg: $msg")
                println(msg == "olá", msg != "olá")
                eprintln("erro")
            }
        "#,
        );
        let out = project.run(&[]);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, "27a=4 b=14\nmsg: olá\ntrue false\n".as_bytes());
        assert_eq!(out.stderr, b"erro\n");
    }

    #[test]
    fn short_circuit_ranges_loops_and_inclusive_max_match_native() {
        assert_eq!(
            stdout(
                r#"
            func main() {
                mut total = 0
                for i in 1..6 {
                    if i == 3 { continue }
                    mut j = 0
                    while j < i {
                        j += 1
                        if j == 3 { break }
                        total += 1
                    }
                }
                for k in 9223372036854775807..=9223372036854775807 { total += 1; continue }
                println(total)
                println(false && (1 / 0 == 0), true || (1 / 0 == 0))
                println(-17 / 5, -17 % 5, 17 / -5, 0)
                println(-9223372036854775808 * 1, 9223372036854775807 * -1)
            }
            "#
            ),
            "8\nfalse true\n-3 -2 -3 0\n-9223372036854775808 -9223372036854775807\n"
        );
    }

    #[test]
    fn native_contract_and_loan_lowering_are_shared() {
        assert_eq!(
            stdout(
                r#"
                func Pure<IntRange<1,11>> next(x: IntRange<0,10>) { return x + 1 }
                func IO<void> main() {
                    mut x = 3
                    { r = &mut x; *r = next(4); println(*r) }
                    println(x)
                }
            "#
            ),
            "5\n5\n"
        );
    }

    #[test]
    fn invalid_programs_fail_before_execution_not_fallback() {
        for src in [
            "func main() { println(1); a = true; a = false }",
            "func main() { println(1); println(1 + true) }",
            "func main() { println(1); println([2,3]) }",
            "func main() { println(1); unsafe { println(2) } }",
            "func Pure<int> bad() { println(1); return 2 }\nprintln(bad())",
            "func main() { x: IntRange<1,3> = 4; println(x) }",
            "func main() { mut x = 1; r = &mut x; println(x); println(*r) }",
            "import { env } from mika\nfunc main() { println(env(\"HOME\")) }",
        ] {
            let out = Project::new(src).run(&[]);
            assert_eq!(out.status.code(), Some(1), "{src}: {out:?}");
            assert!(out.stdout.is_empty(), "{src}: {out:?}");
            assert!(!out.stderr.is_empty());
            assert!(!String::from_utf8_lossy(&out.stderr).contains("panicked"));
        }
    }

    #[test]
    fn traps_checked_arithmetic_without_aborting_the_host() {
        for input in [
            "1/0",
            "1%0",
            "9223372036854775807 + 1",
            "(-9223372036854775807 - 1) - 1",
            "9223372036854775807 * 2",
            "-(-9223372036854775807 - 1)",
            "(-9223372036854775807 - 1) / -1",
            "(-9223372036854775807 - 1) % -1",
        ] {
            let out = Project::new(&format!("println({input})")).run(&[]);
            assert_eq!(out.status.code(), Some(1), "{input}: {out:?}");
            assert!(out.stdout.is_empty(), "{input}");
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("overflow"),
                "{input}: {out:?}"
            );
        }
    }

    #[test]
    fn fuel_stack_and_cli_limits_fail_closed() {
        let out = Project::new("func main() { loop {} }").run(&["--fuel", "100"]);
        assert_eq!(out.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("fuel exhausted"),
            "{out:?}"
        );
        let out =
            Project::new("func int recurse() { return recurse() }\nprintln(recurse())").run(&[]);
        assert_eq!(out.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("stack exhausted"),
            "{out:?}"
        );
        for args in [["--repeat", "0"], ["--repeat", "10001"], ["--fuel", "0"]] {
            let out = Project::new("println(1)").run(&args);
            assert!(!out.status.success());
            assert!(out.stdout.is_empty());
        }
    }

    #[test]
    fn can_reexecute_same_compilation_after_fuel_trap() {
        let project = Project::new("func main() { mut x = 1; for i in 0..64 { x += i } }");
        let mut program = astra_vm::jit::JitProgram::compile(&project.0.join("main.mika")).unwrap();
        assert!(program.execute(1).unwrap_err().contains("fuel"));
        program.execute(50_000).unwrap();
        program.execute(50_000).unwrap();
    }

    #[test]
    fn resolves_project_entry_and_local_native_imports_but_requires_prepared_rust() {
        let project = Project::new("println(0)");
        fs::write(
            project.0.join("mikasa.toml"),
            "[project]\nentry = \"entry.mika\"\n",
        )
        .unwrap();
        fs::write(
            project.0.join("entry.mika"),
            r#"#[config(backend = "native")]
               import { twice } from helper
               #[config(backend = "vm")]
               import { other } from missing
               func main() { repeat 2 { println(twice(21)) } }"#,
        )
        .unwrap();
        let helper = project.0.join("helper.mika");
        fs::write(&helper, "pub func int twice(n: int) { return n + n }").unwrap();
        let out = project.run(&[]);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, b"42\n42\n");
        fs::remove_file(helper).unwrap();
        fs::write(
            project.0.join("helper.rs"),
            "pub fn twice(n: i64) -> i64 { n + n }",
        )
        .unwrap();
        let out = project.run(&[]);
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("Rust native adapter not prepared"),
            "{out:?}"
        );
        assert!(!project.0.join(".mikasa").exists());
    }

    #[test]
    fn typed_jit_and_native_cli_agree_on_calls_scopes_and_output() {
        let project = Project::new(
            r#"
            println("top-level")
            func int tick(v: int) { print(v); return v * 2 }
            func int pack(a: int, b: int, c: int) { return a * 100 + b * 10 + c }
            func main() {
                mut x = 3
                x += { x = 5; 2 }
                for x in 1..3 { print(x) }
                println(" value={} {{ok}}", x)
                println("format={} {}", tick(4), "a${tick(5)}", tick(6))
                println(pack(1, 2, 3))
                eprintln("err", true, print(""))
            }
            "#,
        );
        let jit = project.run(&[]);
        assert!(jit.status.success(), "{jit:?}");
        let native = project.native();
        assert!(native.status.success(), "{native:?}");
        assert_eq!(jit.stdout, native.stdout);
        assert_eq!(jit.stderr, native.stderr);
        assert_eq!(
            jit.stdout,
            b"top-level\n12 value=7 {ok}\n456format=8 a10\n123\n"
        );
        assert_eq!(jit.stderr, b"err true ()\n");
    }

    #[test]
    fn rejects_scalar_type_and_control_errors_before_execution_in_both_backends() {
        for (src, detail) in [
            ("func main() { println(1); if 4 {} }", "condition"),
            ("func main() { println(1); while 4 {} }", "condition"),
            (
                "func main() { println(1); for i in 0..false {} }",
                "range end",
            ),
            (
                "func main() { println(1); bad(false) } func bad(a: int) {}",
                "function argument",
            ),
            (
                "func main() { println(1); bad() } func bad(a: int) {}",
                "expects 1 arguments",
            ),
            (
                "func main() { println(1) } func int f(x: bool) { if x { return 4 } }",
                "function tail",
            ),
            (
                "func main() { println(1) } func int f() { return { return 5; 1 } }",
                "return inside a native value block",
            ),
            ("func main() { println(1); continue }", "outside a loop"),
            (
                "func main() { println(1); println(unit() == unit()) } func unit() {}",
                "compare unit values",
            ),
            (
                r#"func main() { x = "{}"; println(1); println(x, 2) }"#,
                "format string must be a literal",
            ),
        ] {
            let project = Project::new(src);
            for out in [project.run(&[]), project.astra("check", &["--native"])] {
                assert_eq!(out.status.code(), Some(1), "{src}: {out:?}");
                assert!(out.stdout.is_empty(), "{src}: {out:?}");
                let err = String::from_utf8_lossy(&out.stderr);
                assert!(err.contains(detail), "{src}: expected {detail}, got {err}");
            }
        }
    }

    #[test]
    fn jit_does_not_build_or_inherit_an_aot_machine_frame() {
        use std::fmt::Write;
        let mut source = String::from("func main() {\n");
        for i in 0..400 {
            writeln!(source, "v{i} = {i}").unwrap();
        }
        source.push_str("println(v0 + v399)\n}");
        let project = Project::new(&source);
        let aot = project.astra("check", &["--native"]);
        assert!(!aot.status.success(), "{aot:?}");
        assert!(String::from_utf8_lossy(&aot.stderr).contains("stack slots"));
        let jit = project.run(&[]);
        assert!(jit.status.success(), "{jit:?}");
        assert_eq!(jit.stdout, b"399\n");
        assert_eq!(fs::read_dir(&project.0).unwrap().count(), 1);
    }

    #[test]
    fn jit_cannot_access_native_byte_stream_intrinsics() {
        let out = Project::new("func main() { println(native_argc()) }").run(&[]);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty(), "{out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("not supported by the JIT"),
            "{out:?}"
        );
    }

    #[test]
    fn literal_specialization_preserves_full_width_checks() {
        use std::fmt::Write;
        type Op = fn(i64, i64) -> Option<i64>;
        let ops: [(&str, Op); 3] = [
            ("+", i64::checked_add),
            ("-", i64::checked_sub),
            ("%", i64::checked_rem),
        ];
        let operands = [
            i64::MIN,
            i64::MIN + 1,
            -17,
            -1,
            0,
            1,
            17,
            i64::MAX - 1,
            i64::MAX,
        ];
        let mut source = String::new();
        let mut calls = String::from("func main() {\n");
        let mut expected = String::new();
        for (o, (op, eval)) in ops.into_iter().enumerate() {
            for (i, rhs) in operands.into_iter().enumerate() {
                writeln!(
                    source,
                    "func int f{o}_{i}(x: int) {{ return x {op} {rhs} }}"
                )
                .unwrap();
                for lhs in operands {
                    if let Some(value) = eval(lhs, rhs) {
                        writeln!(calls, "println(f{o}_{i}({lhs}))").unwrap();
                        writeln!(expected, "{value}").unwrap();
                    }
                }
            }
        }
        source.push_str(&calls);
        source.push('}');
        let project = Project::new(&source);
        let jit = project.run(&[]);
        let aot = project.native();
        assert!(jit.status.success(), "{jit:?}");
        assert!(aot.status.success(), "{aot:?}");
        assert_eq!(jit.stdout, expected.as_bytes());
        assert_eq!(aot.stdout, expected.as_bytes());

        for (expression, value) in [
            ("x + 9223372036854775807", "1"),
            ("x + -9223372036854775808", "-1"),
            ("x - -9223372036854775808", "0"),
            ("x - 9223372036854775807", "-2"),
            ("x % -1", "-9223372036854775808"),
            ("x % 0", "1"),
        ] {
            let source =
                format!("func int f(x: int) {{ return {expression} }}\nprintln(f({value}))");
            let out = Project::new(&source).run(&[]);
            assert_eq!(out.status.code(), Some(1), "{source}: {out:?}");
            assert!(out.stdout.is_empty(), "{source}: {out:?}");
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("overflow"),
                "{source}: {out:?}"
            );
        }
    }

    #[test]
    fn bounded_remainders_match_rust_and_native() {
        use std::fmt::Write;
        let mut source = String::from("func main() {\n");
        let mut expected = String::new();
        for d in [3i64, 7, 15, 16, 17, 31, 127, 1023, 2147483647] {
            // Every possible folded numerator here is below d*d (including
            // exact multiples and both sides of a multiple for the small d).
            writeln!(
                source,
                "mut x{d} = 0; for i in 0..100 {{ x{d} = (x{d} * 2 + 1) % {d}; println(x{d}) }}"
            )
            .unwrap();
            let mut x = 0i64;
            for _ in 0..100 {
                x = (x.checked_mul(2).unwrap().checked_add(1).unwrap()) % d;
                writeln!(expected, "{x}").unwrap();
            }
        }
        for d in [3i64, 7, 15] {
            let square = d * d;
            writeln!(source, "mut n{d} = 0; for i in 0..{square} {{ println(n{d} % {d}); n{d} = (n{d} + 1) % {square} }}").unwrap();
            for n in 0..square {
                writeln!(expected, "{}", n % d).unwrap();
            }
        }
        source.push('}');
        let project = Project::new(&source);
        let jit = project.run(&[]);
        assert!(jit.status.success(), "{jit:?}");
        assert_eq!(jit.stdout, expected.as_bytes());
        let aot = project.native();
        assert!(aot.status.success(), "{aot:?}");
        assert_eq!(aot.stdout, jit.stdout);
    }

    #[test]
    fn conditional_writes_keep_signed_results_and_overflow_checks() {
        let src = "func f(b: bool) { mut x = 9; if b { x = -17 }; println((x * 3 + 1) % 7) }; f(false); f(true)";
        assert_eq!(stdout(src), "0\n-1\n");
        // A bound inferred at initialization alone would unsafely delete this trap.
        let project = Project::new("func f(b: bool) { mut x = 1; if b { x = 9223372036854775807 }; println((x * 2 + 1) % 7) }; f(true)");
        let result = project.run(&[]);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("overflow"));
        assert!(result.stdout.is_empty());
    }

    #[test]
    fn differential_signed_arithmetic_matches_checked_rust() {
        use std::fmt::Write;
        let mut source = String::from(
            "func pair(a: int, b: int) { println(a + b, a - b, a * b, a / b, a % b, a & b, a | b, a ^ b) }\nfunc main() {\n"
        );
        let mut expected = String::new();
        let mut bits = 0x6bb3_14b2_7507_871e_u64;
        let mut sample = || {
            bits ^= bits << 13;
            bits ^= bits >> 7;
            bits ^= bits << 17;
            i64::from(bits as i32)
        };
        for _ in 0..128 {
            let (a, b) = (sample(), sample() | 1);
            writeln!(source, "pair({a}, {b})").unwrap();
            writeln!(
                expected,
                "{} {} {} {} {} {} {} {}",
                a.checked_add(b).unwrap(),
                a.checked_sub(b).unwrap(),
                a.checked_mul(b).unwrap(),
                a.checked_div(b).unwrap(),
                a.checked_rem(b).unwrap(),
                a & b,
                a | b,
                a ^ b,
            )
            .unwrap();
        }
        source.push('}');
        assert_eq!(stdout(&source), expected);
    }
}
