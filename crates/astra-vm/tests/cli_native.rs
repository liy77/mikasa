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
    let diagnostic = String::from_utf8_lossy(&result.stderr);
    assert!(
        diagnostic.contains("Rust native adapter not prepared"),
        "{diagnostic}"
    );
    assert!(diagnostic.contains("mikasa rust bind"), "{diagnostic}");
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
fn rebuilding_replaces_an_earlier_executable() {
    let dir = Scratch::new();
    let input = dir.put("main.mika", "func main() { println(1) }");
    let args = ["--target", "windows-x86_64"];
    success(&dir.astra("build", &input, &args));
    let first = fs::read(input.with_extension("exe")).unwrap();
    dir.put("main.mika", "func main() { println(2) }");
    success(&dir.astra("build", &input, &args));
    assert_ne!(fs::read(input.with_extension("exe")).unwrap(), first);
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
fn size_budget_is_exact_and_does_not_create_or_overwrite_outputs() {
    let dir = Scratch::new();
    let input = dir.put("budget.mika", "func main() { println(42) }");
    let output = input.with_extension("native");
    success(&dir.astra("build", &input, &["--max-bytes", "999999"]));
    let bytes = fs::read(&output).unwrap();
    assert!(bytes.len() < 1_000_000);
    fs::remove_file(&output).unwrap();
    let too_small = (bytes.len() - 1).to_string();
    let rejected = dir.astra("build", &input, &["--max-bytes", &too_small]);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("no output written"));
    assert!(!output.exists());
    let exact = bytes.len().to_string();
    success(&dir.astra("build", &input, &["--max-bytes", &exact]));
    assert_eq!(fs::read(&output).unwrap(), bytes);

    let windows = input.with_extension("exe");
    fs::write(&windows, "keep this file").unwrap();
    let rejected_pe = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("native")
        .arg(&input)
        .args(["--target", "windows-x86_64", "--max-bytes", "1"])
        .output()
        .unwrap();
    assert!(!rejected_pe.status.success());
    assert!(String::from_utf8_lossy(&rejected_pe.stderr).contains("1-byte limit"));
    assert_eq!(fs::read_to_string(windows).unwrap(), "keep this file");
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

#[test]
fn borrowed_scalar_parameters_run_with_correct_early_returns_recursion_and_argument_order() {
    let dir = Scratch::new();
    let input = dir.put(
        "borrow-parameters.mika",
        r#"func Pure<void> increment(x: &mut int, n: int) {
            if n == 0 { return }
            *x += 1;
            increment(&mut *x, n - 1)
        }
        func IO<void> flag(set: &mut bool) {
            *set = true;
            return println("flag")
        }
        func Pure<int> sum(a: &int, b: &int) {
            return *a + *b
        }
        func IO<int> mark(n: int) { println(n); return n }
        func update(n: int, x: &mut int, step: int) { *x += step + n }
        func main() {
            mut x = 2
            increment(&mut x, 3)
            update(mark(10), &mut x, mark(20))
            println(sum(&x, &x))
            mut ok = false
            flag(&mut ok)
            println(ok)
        }"#,
    );
    success(&dir.astra("check", &input, &[]));
    success(&dir.astra("build", &input, &[]));
    let output = Command::new(input.with_extension("native"))
        .env_clear()
        .output()
        .unwrap();
    success(&output);
    assert_eq!(output.stdout, b"10\n20\n70\nflag\ntrue\n");
    #[cfg(feature = "jit")]
    {
        let jit = Command::new(env!("CARGO_BIN_EXE_astra"))
            .arg("jit")
            .arg(&input)
            .env("PATH", "")
            .output()
            .unwrap();
        success(&jit);
        assert_eq!(jit.stdout, output.stdout);
    }

    let invalid = [
        (
            "func bump(a: &mut int, b: &int) {}\nfunc main() { mut x = 0; bump(&mut x, &x) }",
            "conflicting loan",
        ),
        (
            "func bump(a: &mut int) {}\nfunc main() { mut x = true; bump(&mut x) }",
            "function argument",
        ),
        (
            "func bad(a: &mut int) { return 42 }\nfunc main() {}",
            "mutable reference",
        ),
        (
            "func bad(a: &mut int) { 42 }\nfunc main() {}",
            "mutable reference",
        ),
    ];
    for (source, expected) in invalid {
        let path = dir.put("invalid-borrow.mika", source);
        for command in ["check", "build"] {
            let result = dir.astra(command, &path, &[]);
            let stderr = String::from_utf8_lossy(&result.stderr);
            assert!(!result.status.success(), "{source}");
            assert!(stderr.contains(expected), "{source}: {stderr}");
            assert!(!path.with_extension("native").exists());
        }
    }
}

#[test]
fn borrowed_parameter_calls_match_rustc_where_they_have_the_same_shape() {
    const MIKA: &str = "func bump(step: int, x: &mut int, y: &int) { *x += step + *y }\n";
    const RUST: &str = "fn bump(step: i64, x: &mut i64, y: &i64) { *x += step + *y; }\n";
    let dir = Scratch::new();
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    for (mika, rs, accept) in [
        ("bump(x, &mut x, &y)", "bump(x, &mut x, &y);", true),
        ("bump(1, &mut x, &x)", "bump(1, &mut x, &x);", false),
        (
            "a = &mut x; bump(3, &mut *a, &y); *a += 1",
            "let a = &mut x; bump(3, &mut *a, &y); *a += 1;",
            true,
        ),
        (
            "a = &x; bump(1, &mut x, &y); println(*a)",
            "let a = &x; bump(1, &mut x, &y); println!(\"{}\", *a);",
            false,
        ),
        (
            "a = &x; println(*a); bump(1, &mut x, &y)",
            "let a = &x; println!(\"{}\", *a); bump(1, &mut x, &y);",
            true,
        ),
        (
            "a = &mut x; bump(1, &mut *a, &x); *a += 1",
            "let a = &mut x; bump(1, &mut *a, &x); *a += 1;",
            false,
        ),
    ] {
        let mika_file = dir.put(
            "check.mika",
            &format!("{MIKA}func main() {{ mut x = 3; y = 1; {mika} }}"),
        );
        let rs_file = dir.put(
            "check.rs",
            &format!("{RUST}fn main() {{ let mut x = 3_i64; let y = 1_i64; {rs} }}"),
        );
        let oracle = Command::new(&rustc)
            .current_dir(&dir.0)
            .args(["--edition=2021", "--emit=metadata", "--error-format=short"])
            .arg(rs_file)
            .output()
            .unwrap();
        let astra = dir.astra("check", &mika_file, &[]);
        assert_eq!(
            oracle.status.success(),
            accept,
            "{mika}: {:?}",
            oracle.stderr
        );
        assert_eq!(
            astra.status.success(),
            accept,
            "{mika}: {}",
            String::from_utf8_lossy(&astra.stderr)
        );
        if !accept {
            let diagnostic = String::from_utf8_lossy(&oracle.stderr);
            assert!(diagnostic.contains("E0502"), "{diagnostic}");
        }
    }
}

#[test]
fn inline_vector_read_in_loops_keeps_bounds_and_argument_order() {
    let dir = Scratch::new();
    let ok = dir.put(
        "inline-get.mika",
        r#"func int key() { println(9); return 0 }
func main() {
    mut xs: Vec<int> = []
    for i in 0..2 {
        xs.push(40 + i)
        println(xs[key()])
    }
}"#,
    );
    success(&dir.astra("build", &ok, &[]));
    let out = Command::new(ok.with_extension("native"))
        .env_clear()
        .output()
        .unwrap();
    success(&out);
    assert_eq!(out.stdout, b"9\n40\n9\n40\n");

    for (name, setup, index) in [
        ("empty", "", 0),
        ("negative", "xs.push(42)", -1),
        ("past-end", "xs.push(42)", 1),
    ] {
        let bad = dir.put(
            &format!("{name}.mika"),
            &format!(
                r#"func int bad_index() {{ return {index} }}
func main() {{
    mut xs: Vec<int> = []
    {setup}
    for i in 0..1 {{
        println(xs[bad_index()])
    }}
}}"#
            ),
        );
        success(&dir.astra("build", &bad, &[]));
        let exe = bad.with_extension("native");
        let out = Command::new(exe).env_clear().output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains("vector index out of bounds"));
    }
}
