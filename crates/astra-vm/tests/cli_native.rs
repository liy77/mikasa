//! End-to-end: the shipped Astra CLI, with no external tools on PATH.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-native-test-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create scratch directory: {e}"),
            }
        }
    }

    fn put(&self, filename: &str, text: &str) -> PathBuf {
        let path = self.0.join(filename);
        fs::write(&path, text).unwrap();
        path
    }

    fn astra(&self, sub: &str, input: &Path, options: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .args([sub, "--native"])
            .args(options)
            .arg(input)
            .env_remove("RUSTC")
            .env_remove("CARGO")
            .env("PATH", self.0.join("empty-path"))
            .output()
            .unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(out: &Output) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn existing_mikasa_source_compiles_to_standalone_elf() {
    let dir = Scratch::new();
    let input = dir.put(
        "main.mika",
        "func int twice(x: int) { return x + x }\nfunc main() { println(\"result: ${twice(21)}\") }",
    );
    let output = input.with_extension("native");
    success(&dir.astra("check", &input, &[]));
    assert!(!output.exists(), "check must not publish an artifact");
    success(&dir.astra("build", &input, &[]));
    assert!(fs::read(&output).unwrap().starts_with(b"\x7fELF"));

    // The emitted bytes survive removal of the source and are launched by the OS.
    fs::remove_file(input).unwrap();
    let result = Command::new(output).env_clear().output().unwrap();
    success(&result);
    assert_eq!(result.stdout, b"result: 42\n");
}

#[test]
fn rejects_rust_import_instead_of_transpiling() {
    let dir = Scratch::new();
    dir.put("helper.rs", "pub fn helper() -> i64 { 1 }");
    let input = dir.put(
        "main.mika",
        "import { helper } from helper\nfunc main() { println(helper()) }",
    );
    let result = dir.astra("build", &input, &[]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("Rust and WebAssembly imports"));
    assert!(!input.with_extension("native").exists());
}

#[test]
fn rejects_invalid_types_without_writing_and_does_not_overwrite_existing_output() {
    let dir = Scratch::new();
    let input = dir.put(
        "wrong.mika",
        "func int bad() { return true }\nfunc main() {}",
    );
    assert!(!dir.astra("build", &input, &[]).status.success());
    assert!(!input.with_extension("native").exists());

    let input = dir.put("ok.mika", "func main() { println(\"hello\") }");
    let output = dir.put("ok.native", "preserved");
    assert!(!dir.astra("build", &input, &[]).status.success());
    assert_eq!(fs::read_to_string(output).unwrap(), "preserved");
}

#[test]
fn cross_compiles_pe_with_no_external_tool() {
    let dir = Scratch::new();
    let input = dir.put("main.mika", "func main() { println(\"hello\") }");
    success(&dir.astra("build", &input, &["--target", "windows-x86_64"]));
    let bytes = fs::read(input.with_extension("exe")).unwrap();
    assert_eq!(&bytes[..2], b"MZ");
    let pe = u32::from_le_bytes(bytes[60..64].try_into().unwrap()) as usize;
    assert_eq!(&bytes[pe..pe + 6], b"PE\0\0\x64\x86");
}

#[test]
fn renamed_bytecode_is_not_treated_as_native_source() {
    let dir = Scratch::new();
    let input = dir.put("legacy.mika", "func main() { println(\"hello\") }");
    success(
        &Command::new(env!("CARGO_BIN_EXE_astra"))
            .arg("build")
            .arg(&input)
            .output()
            .unwrap(),
    );
    let renamed = dir.0.join("fake.mika");
    fs::rename(input.with_extension("ast"), &renamed).unwrap();
    let result = dir.astra("build", &renamed, &[]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("bytecode artifact"));
}

#[test]
fn last_use_and_reborrow_are_checked_before_native_emission() {
    let dir = Scratch::new();
    let input = dir.put(
        "loans.mika",
        r#"func main() {
            mut x = 1
            root = &mut x;
            child = &mut *root;
            *child += 2;
            *root += 3;
            for i in 0..3 {
                read = &x;
                println(*read)
                x += 1
            }
            println(x)
        }"#,
    );
    success(&dir.astra("check", &input, &[]));
    success(&dir.astra("build", &input, &[]));
    let output = Command::new(input.with_extension("native"))
        .env_clear()
        .output()
        .unwrap();
    success(&output);
    assert_eq!(output.stdout, b"6\n7\n8\n9\n");

    let bad = dir.put(
        "bad-borrow.mika",
        "func main() { mut x = 3; r = &x; while *r > 0 { x--; continue } }",
    );
    for cmd in ["check", "build"] {
        let output = dir.astra(cmd, &bad, &[]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{cmd}");
        assert!(stderr.contains("while borrowed"), "{stderr}");
        assert!(!bad.with_extension("native").exists());
    }
}

/// The reference compiler is a test oracle only: Astra itself runs without
/// rustc on PATH, as it does in the other native CLI tests in this file.
#[test]
fn scalar_loan_decisions_agree_with_rustc_on_paired_programs() {
    let cases = [
        (
            "a = &mut x; *a += 1; x += 1",
            "let a = &mut x; *a += 1; x += 1;",
            true,
        ),
        ("a = &x; x = *a + 1", "let a = &x; x = *a + 1;", true),
        (
            "a = &x; if x > 0 { x++; return }; println(*a)",
            "let a = &x; if x > 0 { x += 1; return; } println!(\"{}\", *a);",
            true,
        ),
        (
            "a = &x; loop { println(*a); x++; break }",
            "let a = &x; loop { println!(\"{}\", *a); x += 1; break; }",
            true,
        ),
        (
            "a = &mut x; b = &*a; c = &*a; println(*b + *c); *a = 3",
            "let a = &mut x; let b = &*a; let c = &*a; println!(\"{}\", *b + *c); *a = 3;",
            true,
        ),
        (
            "a = &mut x; b = &mut *a; *a = *b + 2",
            "let a = &mut x; let b = &mut *a; *a = *b + 2;",
            true,
        ),
        (
            "a = &x; x = 2; println(*a)",
            "let a = &x; x = 2; println!(\"{}\", *a);",
            false,
        ),
        (
            "a = &x; while *a > 0 { x--; continue }",
            "let a = &x; while *a > 0 { x -= 1; continue; }",
            false,
        ),
        (
            "a = &mut x; b = &*a; c = &x; println(*b + *c)",
            "let a = &mut x; let b = &*a; let c = &x; println!(\"{}\", *b + *c);",
            false,
        ),
        (
            "a = &mut x; b = &mut *a; c = &*b; n = x; println(*c)",
            "let a = &mut x; let b = &mut *a; let c = &*b; let n = x; println!(\"{}\", *c);",
            false,
        ),
        (
            "a = &mut x; b = &mut *a; c = &*b; n = *a; println(*c)",
            "let a = &mut x; let b = &mut *a; let c = &*b; let n = *a; println!(\"{}\", *c);",
            false,
        ),
        (
            "a = &mut x; b = &mut *a; c = &mut *a; println(*b + *c)",
            "let a = &mut x; let b = &mut *a; let c = &mut *a; println!(\"{}\", *b + *c);",
            false,
        ),
        (
            "a = &x; b = &mut *a; *b = 1",
            "let a = &x; let b = &mut *a; *b = 1;",
            false,
        ),
    ];
    let dir = Scratch::new();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for (source, reference, accept) in cases {
        let mika = dir.put(
            "check.mika",
            &format!("func main() {{ mut x = 3; {source} }}"),
        );
        let rs = dir.put(
            "check.rs",
            &format!("fn main() {{ let mut x = 3_i64; {reference} }}"),
        );
        let reference = Command::new(&rustc)
            .current_dir(&dir.0)
            .args(["--edition=2021", "--emit=metadata", "--error-format=short"])
            .arg(&rs)
            .output()
            .expect("run the Rust reference checker");
        let native = dir.astra("check", &mika, &[]);
        let rs_error = String::from_utf8_lossy(&reference.stderr);
        let native_error = String::from_utf8_lossy(&native.stderr);
        assert_eq!(reference.status.success(), accept, "{source}: {rs_error}");
        assert_eq!(native.status.success(), accept, "{source}: {native_error}");
        if !accept {
            assert!(
                ["E0499", "E0502", "E0503", "E0506", "E0596"]
                    .iter()
                    .any(|code| rs_error.contains(code)),
                "unexpected rustc rejection: {rs_error}"
            );
            assert!(
                native_error.contains("native contract")
                    && (native_error.contains("borrow") || native_error.contains("loan")),
                "unexpected Astra rejection: {native_error}"
            );
        }
    }
}
