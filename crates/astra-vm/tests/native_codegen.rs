//! External contract of the AST-to-native backend, separate from CLI parsing.
use astra_vm::native::{compile, compile_owned, Target};
use mikasa_syntax::program::parse_program;
use Target::{LinuxX64, WindowsX64};

const HELLO: &str = include_str!("../../../examples/mikasa/astra-hello.mika");

fn image(src: &str, target: Target) -> Vec<u8> {
    compile(&parse_program(src), target).unwrap_or_else(|e| panic!("{e}\n{src}"))
}

#[test]
fn owned_ast_codegen_preserves_bytes_and_contract_errors() {
    for target in [LinuxX64, WindowsX64] {
        for src in [HELLO, "func Pure<void> main() { println(\"not pure\") }"] {
            let program = parse_program(src);
            let borrowed = compile(&program, target);
            assert_eq!(compile_owned(program, target), borrowed);
        }
    }
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

#[test]
fn reproducible_pie_with_no_interpreter_or_executable_stack() {
    let bytes = image(HELLO, LinuxX64);
    assert_eq!(bytes, image(HELLO, LinuxX64));
    assert_eq!(&bytes[..7], b"\x7fELF\x02\x01\x01");
    assert_eq!(u32_at(&bytes, 16), 3 | (62 << 16)); // ET_DYN, AMD64
    assert_eq!(u32_at(&bytes, 64), 1); // PT_LOAD
    assert_eq!(u32_at(&bytes, 68), 5); // R-X
    assert_eq!(u32_at(&bytes, 96) as usize, bytes.len());
    assert_eq!(u32_at(&bytes, 120), 0x6474e551); // PT_GNU_STACK
    assert_eq!(u32_at(&bytes, 124), 6); // RW-
    assert_eq!(u32_at(&bytes, 24), 176); // entry, immediately after two headers
}

#[test]
fn reproducible_pe_with_separate_import_table_and_aslr() {
    // Cross more than a page: fixups must refer to virtual, not file, offsets.
    let src = format!("println(\"{}\")", "A".repeat(8192));
    let bytes = image(&src, WindowsX64);
    assert_eq!(bytes, image(&src, WindowsX64));
    assert_eq!(&bytes[..2], b"MZ");
    let pe = u32_at(&bytes, 0x3c) as usize;
    assert_eq!(&bytes[pe..pe + 6], b"PE\0\0\x64\x86");
    let opt = pe + 24;
    assert_eq!(u32_at(&bytes, opt) & 0xffff, 0x20b);
    assert_eq!(u32_at(&bytes, opt + 68) >> 16, 0x160); // ASLR + NX
    let text = opt + 240;
    let imports = text + 40;
    assert_eq!(u32_at(&bytes, text + 36), 0x60000020);
    assert_eq!(u32_at(&bytes, imports + 36), 0xc0000040);
    let rva = u32_at(&bytes, imports + 12);
    assert!(rva >= 0x4000);
    assert_eq!(u32_at(&bytes, opt + 120), rva);
    let data = &bytes[u32_at(&bytes, imports + 20) as usize..];
    let dll = (u32_at(data, 12) - rva) as usize;
    assert!(data[dll..].starts_with(b"KERNEL32.dll\0"));
    let iat = (u32_at(data, 16) - rva) as usize;
    for (i, name) in ["ExitProcess\0", "GetStdHandle\0", "WriteFile\0"]
        .iter()
        .enumerate()
    {
        let entry = (u32_at(data, iat + 8 * i) - rva) as usize;
        assert!(data[entry + 2..].starts_with(name.as_bytes()));
    }
    assert_eq!(u32_at(data, iat + 24), 0);
}

#[test]
fn native_rejects_not_fallbacks() {
    for src in [
        "func main() { unsafe { println(1) } }",
        "unsafe func main() { }",
        "func main() { x = 1; x = 2 }",
        "func main() { mut x = 1; x = true }",
        "func int bad() { return false } func main() {}",
        "func int incomplete(x: bool) { if x { return 1 } } func main() {}",
        "func main() { if 1 { println(2) } }",
        "func main() { println(true + 1) }",
        "func main() { println(1 && true) }",
        "func main() { f:f32=1.0; d:f64=2.0; println(f+d) }",
        "func main() { println([1, 2]) }",
        "func main() { unknown() }",
        "func main() { break }",
        "func main(x: int) { println(x) }",
        "func main() { println(f(false)) } func int f(n: int) { return n }",
        "func main() { println(f()) } func int f(n: int) { return n }",
        "func main() { { x = 2 }; println(x) }",
        "func main() { println(\"abc\" + 1) }",
        "func main() { println(1) } func main() { println(2) }",
        "import { f } from missing\nfunc main() { }",
    ] {
        let p = parse_program(src);
        assert!(
            compile(&p, LinuxX64).is_err(),
            "unexpectedly accepted: {src}"
        );
    }
}

#[test]
fn refuses_to_jump_over_guard_pages() {
    let mut src = String::from("func main() { ");
    for i in 0..400 {
        src.push_str(&format!("v{i} = {i}; "));
    }
    src.push('}');
    let err = compile(&parse_program(&src), WindowsX64).unwrap_err();
    assert!(err.contains("stack slots"), "{err}");
}

#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
mod run {
    use super::*;
    use std::fs;
    use std::process::{Command, Output};
    use std::sync::atomic::{AtomicU64, Ordering};

    fn execute(src: &str) -> Output {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let target = if cfg!(windows) { WindowsX64 } else { LinuxX64 };
        let bytes = image(src, target);
        let dir = std::env::temp_dir().join(format!(
            "astra-native-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let exe = dir.join("program.exe");
        fs::write(&exe, bytes).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        }
        // A fork from a neighboring test may briefly retain a writable fd
        // to this executable. Retry that OS error, never a program failure.
        let mut retries = 0;
        let result = loop {
            let output = Command::new(&exe).env("PATH", "").output();
            if retries == 10
                || !matches!(&output, Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy)
            {
                break output.unwrap();
            }
            retries += 1;
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        fs::remove_file(&exe).unwrap();
        fs::remove_dir(&dir).unwrap();
        result
    }

    fn assert_run(src: &str, expected: &str) {
        let out = execute(src);
        assert!(out.status.success(), "{src}\n{out:?}");
        assert!(out.stderr.is_empty(), "{src}\n{out:?}");
        assert_eq!(String::from_utf8(out.stdout).unwrap(), expected, "{src}");
    }

    #[test]
    fn defer_contracts_auto_and_invariants_run_standalone() {
        assert_run("func main() { defer { println(2) } println(1) }", "1\n2\n");
        assert_run(
            "func int f() { mut x = 1; defer { x = 2 } return x + 10 } func main() { println(f()) }",
            "11\n",
        );
        assert_run(
            "func int twice(x: int) { return x + x } func main() { auto n = 7 println(twice(n)) }",
            "14\n",
        );
        assert_run(
            include_str!("../../../examples/mikasa/contracts.mika"),
            "12\n",
        );
        assert_run(
            include_str!("../../../examples/mikasa/type_invariants.mika"),
            "false\n3\n4\n99\n",
        );
        assert_run(
            include_str!("../../../examples/mikasa/guard-and-defer.mika"),
            "release item\nrecord result\nfinish request\navailable: 5\nrecord result\nfinish request\nmissing: -1\nrecord result\nfinish request\nnegative: -2\n",
        );
    }

    #[test]
    fn string_concatenation_runs_standalone() {
        assert_run(r#"func main() { println("abc" + "def") }"#, "abcdef\n");
    }

    #[test]
    fn repository_example_runs_standalone() {
        assert_run(HELLO, "Astra VM\nsoma 1..5 = 10\n");
    }

    #[test]
    fn forward_calls_recursion_argument_slots_and_tail_values() {
        assert_run(
            r#"func main() { println(pair(fac(5), pair(7, 3))) }
               func int pair(x: int, y: int) { x * 10 + y }
               func int fac(n: int) { if n <= 1 { return 1 }; return n * fac(n - 1) }"#,
            "1273\n",
        );
    }

    #[test]
    fn sign_checks_short_circuit_and_full_width_formatting() {
        assert_run(
            r#"func main() {
                println(-9223372036854775807 - 1)
                println(9223372036854775807)
                println(-17 / 5, -17 % 5, 17 / -5, 0)
                println(false && (1 / 0 == 0), true || (1 / 0 == 0))
                println(2 < 3, -3 <= -3, 4 > 6, 2 >= 3, 1 == 2, true != false)
            }"#,
            "-9223372036854775808\n9223372036854775807\n-3 -2 -3 0\nfalse true\ntrue true false false false true\n"
        );
    }

    #[test]
    fn nested_loops_break_continue_and_inclusive_max() {
        assert_run(
            r#"func main() {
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
                for k in 9223372036854775807..=9223372036854775807 { total += 1 }
                println(total)
            }"#,
            "8\n",
        );
    }

    #[test]
    fn format_strings_dynamic_values_and_output_order() {
        assert_run(
            r#"func int side(n: int) { print(n); return n * 2 }
               func string greeting() { return "olá" }
               func main() {
                   println("a={} b={}",side(2),side(7))
                   msg = greeting()
                   println("msg: $msg")
                   println(msg == "olá", msg != "olá")
                   println("")
               }"#,
            "27a=4 b=14\nmsg: olá\ntrue false\n\n",
        );
    }

    #[test]
    fn real_loan_lowering_and_checked_refinements() {
        assert_run(
            r#"func Pure<IntRange<1,11>> next(x: IntRange<0,10>) { return x + 1 }
               func IO<void> main() {
                   mut x = 3
                   { r = &mut x; *r = next(4); println(*r) }
                   println(x)
               }"#,
            "5\n5\n",
        );
    }

    #[test]
    fn arithmetic_and_recursion_trap_without_os_faults() {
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
            let out = execute(&format!("println({input})"));
            assert_eq!(out.status.code(), Some(1), "{input}: {out:?}");
            assert!(out.stdout.is_empty());
            assert!(String::from_utf8_lossy(&out.stderr).contains("overflow"));
        }
        let out = execute("func int recurse() { return recurse() }\nprintln(recurse())");
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).contains("stack"));
    }

    #[test]
    fn stderr_is_separate_and_strings_cross_pages() {
        let msg = "abcdé".repeat(2048);
        let out = execute(&format!("println(\"{msg}\")\neprintln(\"erro\")"));
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout, format!("{msg}\n").as_bytes());
        assert_eq!(out.stderr, b"erro\n");
    }
}
