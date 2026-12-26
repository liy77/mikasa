//! Tests the same optimized AST lowering used by the Astra CLI and covers
//! both x86-64 output formats independently of a host C or Rust toolchain.
use astra_vm::native::{compile_owned, Target};
use mikasa_syntax::program::parse_program;

fn image(src: &str, target: Target) -> Vec<u8> {
    compile_owned(parse_program(src), target).unwrap_or_else(|e| panic!("{e}\n{src}"))
}

#[test]
fn rhs_literals_encode_signed_immediates_and_keep_wide_operands() {
    let src = r#"
func int calc(x: int) {
    mut y = x + 127
    y = y + 128
    y -= -129
    y = y * -127
    y *= 128
    if y < 256 { y += 4294967296 }
    return y
}
func main() { println(calc(1)) }
"#;
    for target in [Target::LinuxX64, Target::WindowsX64] {
        let bytes = image(src, target);
        for instruction in [
            &[0x48, 0x83, 0xc0, 127][..],          // add rax, sign-extended imm8
            &[0x48, 0x05, 128, 0, 0, 0],           // add rax, sign-extended imm32
            &[0x48, 0x2d, 0x7f, 0xff, 0xff, 0xff], // sub rax,-129
            &[0x48, 0x6b, 0xc0, 0x81],             // imul rax,rax,-127
            &[0x48, 0x69, 0xc0, 128, 0, 0, 0],     // imul rax,rax,128
            &[0x48, 0x3d, 0, 1, 0, 0],             // cmp rax,256
            &[0x48, 0xb9, 0, 0, 0, 0, 1, 0, 0, 0], // movabs rcx,4294967296
        ] {
            assert!(
                bytes
                    .windows(instruction.len())
                    .any(|code| code == instruction),
                "missing {instruction:02x?} for {target:?}"
            );
        }
    }
}

#[test]
fn rhs_literal_does_not_consume_a_stack_slot() {
    let mut src = String::from("func int fit(n: int) {\n");
    for slot in 1..384 {
        src.push_str(&format!("v{slot} = {slot}\n"));
    }
    src.push_str("return n + 128\n}\nfunc main() { println(fit(2)) }");
    for target in [Target::LinuxX64, Target::WindowsX64] {
        assert!(!image(&src, target).is_empty());
        // A runtime-only text checkpoint must neither consume a source slot
        // nor allow an extra source local beyond the existing checked cap.
        let excessive = src.replace("return n + 128", "extra = 0\nreturn n + 128");
        let err = compile_owned(parse_program(&excessive), target).unwrap_err();
        assert!(err.contains("384 live stack slots"), "{err}");
    }
}

#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
mod run {
    use super::*;
    use std::{
        fs,
        process::{Command, Output},
        sync::atomic::{AtomicUsize, Ordering},
    };

    fn execute(src: &str) -> Output {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let target = if cfg!(windows) {
            Target::WindowsX64
        } else {
            Target::LinuxX64
        };
        let executable = image(src, target);
        let dir = std::env::temp_dir().join(format!(
            "astra-native-literals-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("program.exe");
        fs::write(&file, executable).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let mut retries = 0;
        let result = loop {
            let output = Command::new(&file).env("PATH", "").output();
            if retries == 10
                || !matches!(&output, Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy)
            {
                break output.unwrap();
            }
            retries += 1;
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        fs::remove_dir_all(dir).unwrap();
        result
    }

    #[test]
    fn scalar_literal_paths_match_checked_signed_arithmetic() {
        let src = r#"
func show(n: int) {
    println(n + 4294967296)
    println(n - (-2147483648))
    println(n * -5)
    println(n & 4294967295)
    println(n | -2147483648)
    println(n ^ -1)
    println(n < -1)
    println(n < 4294967296)
    println(n == -29)
    println(n / 7)
    println(n % 7)
    println(n / -1)
    println(n % -1)
}
func main() {
    show(-29)
    println(-2 * 7)
    println(20 / -3)
    println(20 % -3)
    println(1 < 2)
}
"#;
        let out = execute(src);
        assert!(out.status.success(), "{:?}", out.stderr);
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            "4294967267\n2147483619\n145\n4294967267\n-29\n28\ntrue\ntrue\ntrue\n-4\n-1\n29\n0\n-14\n-6\n2\ntrue\n"
        );
    }

    #[test]
    fn runtime_traps_are_not_silently_folded_away() {
        for expression in [
            "9223372036854775807 + 1",
            "-9223372036854775808 % -1",
            "x + 9223372036854775807",
            "x / 0",
            "x % 0",
            "m / -1",
            "m % -1",
            "m * -1",
        ] {
            let source = format!(
                "func main() {{ x = 1; m = -9223372036854775808; print(\"start\"); println({expression}) }}"
            );
            let out = execute(&source);
            assert_eq!(out.status.code(), Some(1), "{source}");
            assert_eq!(out.stdout, b"start", "{source}");
            assert_eq!(
                out.stderr, b"astra: integer overflow or division by zero\n",
                "{source}"
            );
        }
    }

    #[test]
    fn lhs_is_evaluated_but_unreached_traps_are_not() {
        let src = r#"
func int left() { print("left "); return 21 }
func main() {
    println(left() * 0)
    println(left() + 0)
    println(left() % 1)
    println(false && 1 / 0 == 0)
}
"#;
        let out = execute(src);
        assert!(out.status.success(), "{:?}", out.stderr);
        assert_eq!(out.stdout, b"left 0\nleft 21\nleft 0\nfalse\n");
    }
}
