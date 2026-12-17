//! End-to-end regressions for machine-code fast paths, through the public CLI.
#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
mod run {
    use std::fmt::Write;
    use std::fs;
    use std::path::PathBuf;
    use std::process::{Command, Output};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "astra-hot-path-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn run_native(source: &str) -> Output {
        let dir = TempDir::new();
        let src = dir.0.join("input.mika");
        let exe = dir.0.join("program.exe");
        fs::write(&src, source).unwrap();
        let build = Command::new(env!("CARGO_BIN_EXE_astra"))
            .arg("native")
            .arg(&src)
            .arg("-o")
            .arg(&exe)
            .env("PATH", "")
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        Command::new(exe).env("PATH", "").output().unwrap()
    }

    #[test]
    fn helper_remainders_match_full_width_signed_reference() {
        let mut source = String::new();
        let mut body = String::from("func main() {\n");
        let mut expected = String::new();
        let mut state = 0x3ea1_54b3_df27_3119_u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut divisors = vec![3_i64, -5, 257, -65537, 2147483649, 4294967295, 4294967297];
        for _ in 0..16 {
            let d = i64::from((next() as u32) | 3);
            divisors.extend([d, -d]);
        }
        for (idx, d) in divisors.into_iter().enumerate() {
            writeln!(source, "func int f{idx}(n: int) {{ return n % ({d}) }}").unwrap();
            for n in [
                i64::MIN,
                -d,
                -17,
                -1,
                0,
                1,
                17,
                d - 1,
                d,
                d + 1,
                2147483648,
                4294967294,
                4294967295,
                4294967296,
                i64::MAX,
            ]
            .into_iter()
            .chain((0..32).flat_map(|_| {
                let bits = next();
                [i64::from(bits as u32), bits as i64]
            })) {
                writeln!(body, "println(f{idx}({n}))").unwrap();
                writeln!(expected, "{}", n % d).unwrap();
            }
        }
        body.push('}');
        source.push_str(&body);
        let result = run_native(&source);
        assert!(result.status.success(), "{:?}", result.stderr);
        assert_eq!(String::from_utf8(result.stdout).unwrap(), expected);
    }

    #[test]
    fn remainder_comparisons_keep_negative_multiples_and_evaluate_once() {
        let mut source =
            String::from("func int once(x: int) { print(\".\"); return x }\nfunc main() {\n");
        let mut expected = String::new();
        for d in [-2, 4, 256, 1_i64 << 40, i64::MIN] {
            for k in [1, 2, 17, i64::from(i32::MAX)] {
                for n in [i64::MIN, -256, -5, -4, -1, 0, 1, 2, 4, 256, i64::MAX] {
                    let r = n % d;
                    for (op, yes) in [
                        ("==", r == k),
                        ("!=", r != k),
                        ("<", r < k),
                        ("<=", r <= k),
                        (">", r > k),
                        (">=", r >= k),
                    ] {
                        writeln!(source, "println(once({n}) % ({d}) {op} {k})").unwrap();
                        writeln!(expected, ".{yes}").unwrap();
                    }
                }
            }
        }
        source.push('}');
        let result = run_native(&source);
        assert!(result.status.success(), "{:?}", result.stderr);
        assert_eq!(String::from_utf8(result.stdout).unwrap(), expected);
    }

    #[test]
    fn signed_literal_division_and_remainder_match_rust_for_full_width_inputs() {
        let mut source = String::new();
        let mut body = String::from("func main() {\n");
        let mut expected = String::new();
        let mut inputs = vec![
            i64::MIN,
            i64::MIN + 1,
            i64::from(i32::MIN) - 1,
            i64::from(i32::MIN),
            i64::from(i32::MIN) + 1,
            -2_000_006,
            -1_000_003,
            -17,
            -4,
            -1,
            0,
            1,
            3,
            4,
            17,
            1_000_003,
            2_000_006,
            i64::from(i32::MAX) - 1,
            i64::from(i32::MAX),
            i64::from(i32::MAX) + 1,
            i64::MAX - 1,
            i64::MAX,
        ];
        let mut bits = 0x3e36_e9a5_c74a_36cf_u64;
        for _ in 0..64 {
            bits ^= bits << 13;
            bits ^= bits >> 7;
            bits ^= bits << 17;
            inputs.push(bits as i64);
            inputs.push(i64::from(bits as i32));
        }
        for (idx, divisor) in [
            i64::MIN,
            -i64::MAX,
            i64::MIN + 17,
            -(1 << 50) - 1,
            -(1 << 50),
            -2_147_483_649,
            -1_000_033,
            -129,
            -128,
            -31,
            -17,
            -7,
            -4,
            -3,
            -2,
            2,
            3,
            4,
            5,
            7,
            9,
            17,
            31,
            127,
            128,
            129,
            1_000_003,
            2_147_483_647,
            2_147_483_648,
            (1 << 50) - 1,
            1 << 50,
            (1 << 50) + 1,
            i64::MAX,
        ]
        .into_iter()
        .enumerate()
        {
            writeln!(
                source,
                "func test{idx}(n: int) {{ for _ in 0..1 {{ println(n / ({divisor}), n % ({divisor})) }} }}"
            )
            .unwrap();
            for input in inputs
                .iter()
                .copied()
                .chain([divisor, divisor.saturating_add(1)])
            {
                writeln!(body, "test{idx}({input})").unwrap();
                writeln!(expected, "{} {}", input / divisor, input % divisor).unwrap();
            }
        }
        body.push('}');
        source.push_str(&body);
        let result = run_native(&source);
        assert!(result.status.success(), "{:?}", result.stderr);
        assert_eq!(String::from_utf8(result.stdout).unwrap(), expected);
    }

    #[test]
    fn direct_branches_keep_eval_order_and_range_endpoints() {
        let source = r#"
func bool side(x: int) {
    print(x)
    return x > 0
}
func int bound(x: int) {
    print(x)
    return x
}
func main() {
    if (!(side(1) && side(0)) || side(9)) { println(" true") }
    if (side(0) && side(9)) { println("never") }
    if (side(1) || side(9)) { println(" yes") }
    mut n = 0
    while n < 3 && !(n < 0) {
        n += 1
        if n == 2 { continue }
        print(n)
    }
    println("")
    for i in bound(1)..bound(0) { print("never", i) }
    for i in 9223372036854775806..9223372036854775807 { print(i) }
    println("")
    for i in 9223372036854775806..=9223372036854775807 {
        if i == 9223372036854775806 { continue }
        println(i)
        continue
    }
    for i in -9223372036854775808..=-9223372036854775808 { println(i) }
    for i in 1..=4 {
        if i > 1 { break }
        println(i)
    }
}
"#;
        let result = run_native(source);
        assert!(result.status.success(), "{:?}", result.stderr);
        assert_eq!(
            result.stdout,
            b"10 true\n01 yes\n13\n109223372036854775806\n9223372036854775807\n-9223372036854775808\n1\n"
        );
    }

    #[test]
    fn register_arguments_and_memory_operands_survive_calls_and_shadowing() {
        let source = r#"
func int mark(n: int) { print(n); return n }
func int pack(a: int, b: int) {
    println(":", a, b)
    return a * 100 + b
}
func int many(a: int, b: int, c: int, d: int) { return a * b + c - d }
func main() {
    mut a = 12
    b = 5
    a += b
    a -= b
    a &= b
    a |= mark(2)
    a ^= b
    println(a)
    println(a - b, a + b, a * b, a / b, a % b, a ^ b, a | b, a & b, a != b)
    println(pack(mark(1), mark(2)))
    println(pack(pack(mark(3), b), pack(mark(4), 7)))
    println(many(2, 3, pack(8, 9), b))
}
"#;
        let result = run_native(source);
        assert!(result.status.success(), "{:?}", result.stderr);
        assert_eq!(
            result.stdout,
            b"23\n-2 8 15 0 3 6 7 1 true\n12: 1 2\n102\n3: 3 5\n4: 4 7\n: 305 407\n30907\n: 8 9\n810\n"
        );
    }

    #[test]
    fn in_place_register_immediates_keep_signed_width_and_traps() {
        let source = r#"
func main() {
    mut a = 100
    mut b = 100
    mut c = 100
    mut d = 100
    for i in 0..2 {
        a += -128
        b -= -129
        c ^= 4294967296
        d |= 256
        if c >= 128 { d &= -2 }
        if b < -42 { d += 1 }
        println(a, b, c, d, a <= -28, b > 255)
    }
}
"#;
        let result = run_native(source);
        assert!(result.status.success(), "{:?}", result.stderr);
        assert_eq!(
            result.stdout,
            b"-28 229 4294967396 356 true false\n-156 358 100 356 true true\n"
        );
        for (start, operation) in [
            (i64::MAX, "+= 1"),
            (i64::MIN, "-= 1"),
            (i64::MAX, "-= -128"),
            (i64::MIN, "+= -129"),
        ] {
            let result = run_native(&format!(
                "func main() {{ mut n = {start}; for _ in 0..1 {{ n {operation} }}; println(n) }}"
            ));
            assert_eq!(result.status.code(), Some(1));
            assert!(result.stdout.is_empty());
            assert!(String::from_utf8_lossy(&result.stderr).contains("overflow"));
        }
    }

    #[test]
    fn loop_locals_survive_registers_spills_recursion_and_runtime_calls() {
        let result = run_native(
            r#"
func int many(a: int, b: int, c: int, d: int, e: int) {
    mut total = 0
    for i in 0..2 { total += a * b + c * d - e }
    return total
}
func int rec(n: int) {
    mut value = n
    for i in 0..1 {
        if n == 0 { return 0 }
        value += rec(n - 1)
    }
    return value
}
func main() {
    println(many(2, 3, many(1, 2, 3, 4, 5), 4, 7))
    mut a = 3
    mut b = 5
    mut c = 7
    mut d = 11
    for i in 0..3 {
        a += rec(i + 1)
        b += a
        c += b
        d += c
        println(a, b, c, d, i)
    }
    println(a * b, c - d, d / b, c % a, a <= d)
}
"#,
        );
        assert!(result.status.success(), "{:?}", result.stderr);
        assert_eq!(
            result.stdout,
            b"142\n4 9 16 27 0\n7 16 32 59 1\n13 29 61 120 2\n377 -59 4 9 true\n"
        );
    }

    #[test]
    fn promoted_counters_preserve_overflow_checks_and_stack_budget() {
        for prefix in ["", "a = 0;", "a = 0; b = 1;", "a = 0; b = 1; c = 2;"] {
            let source = format!(
                "func main() {{ {prefix} for i in 9223372036854775806..=9223372036854775807 {{ println(i) }} }}"
            );
            let result = run_native(&source);
            assert!(result.status.success(), "{:?}", result.stderr);
            assert_eq!(result.stdout, b"9223372036854775806\n9223372036854775807\n");
        }
        let overflow =
            run_native("func main() { mut x = 9223372036854775807; for i in 1..2 { x += i } }");
        assert_eq!(overflow.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&overflow.stderr).contains("overflow"));
        let recursion = run_native(
            "func int recurse(x: int) { for i in 0..1 { return recurse(x + i) }; return 0 }\nprintln(recurse(0))",
        );
        assert_eq!(recursion.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&recursion.stderr).contains("stack budget"));
    }

    #[test]
    fn optimized_memory_arithmetic_and_unreached_conditions_keep_checks() {
        for (initial, rhs, expression) in [
            (i64::MAX, 1, "a += b"),
            (i64::MIN, 1, "a -= b"),
            (i64::MAX, 1, "println(a + b)"),
            (i64::MIN, 1, "println(a - b)"),
            (i64::MIN, -1, "println(a * b)"),
            (i64::MIN, -1, "println(a / b)"),
            (i64::MIN, -1, "println(a % b)"),
            (1, 0, "println(a / b)"),
            (1, 0, "while a / b > 0 { break }"),
        ] {
            let source = format!(
                "func main() {{ mut a = {initial}; b = {rhs}; \
                 if false && a / 0 == 1 {{ println(0) }}; \
                 if true || a / 0 == 1 {{ print(\"start\") }}; {expression} }}"
            );
            let result = run_native(&source);
            assert_eq!(result.status.code(), Some(1), "{source}");
            assert_eq!(result.stdout, b"start", "{source}");
            assert_eq!(
                result.stderr, b"astra: integer overflow or division by zero\n",
                "{source}"
            );
        }
    }
}
