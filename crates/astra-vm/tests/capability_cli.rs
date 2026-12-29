//! Run the selected-source contract checker through the real Astra CLI.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-needs-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
    fn write(&self, file: &str, text: &str) {
        fs::write(self.0.join(file), text).unwrap();
    }
    fn call(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .args(args)
            .output()
            .unwrap()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

#[test]
fn validates_imported_helpers_and_frozen_bytecode() {
    let work = Project::new();
    work.write("math.mika", "func int addone(x: int) { return x + 1 }");
    work.write(
        "main.mika",
        r#"
import("math.mika")
#[needs()]
func int calculate(x: int) { return addone(x) }

#[needs(io)]
func main() { println(calculate(41)) }
"#,
    );
    assert_eq!(stdout(work.call(&["run", "main.mika"])), b"42\n");
    stdout(work.call(&["build", "main.mika", "-o", "result.ast"]));
    fs::remove_file(work.0.join("math.mika")).unwrap();
    fs::remove_file(work.0.join("main.mika")).unwrap();
    assert_eq!(stdout(work.call(&["run", "result.ast"])), b"42\n");
}

#[test]
fn rejects_transitive_io_in_a_pure_function_without_executing() {
    let work = Project::new();
    work.write("trace.mika", "func trace() { println(\"must never run\") }");
    work.write(
        "api.mika",
        r#"
import("trace.mika")
#[needs()]
func supposedly_pure() { trace() }
"#,
    );
    work.write(
        "main.mika",
        r#"
import("api.mika")
func main() { supposedly_pure() }
"#,
    );
    let result = work.call(&["run", "main.mika"]);
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    let error = String::from_utf8(result.stderr).unwrap();
    for expected in ["api.mika", "supposedly_pure", "io"] {
        assert!(error.contains(expected), "missing {expected}: {error}");
    }
}

#[test]
fn target_selection_happens_before_annotations_are_checked() {
    let work = Project::new();
    work.write(
        "main.mika",
        r#"
#[config(backend = "rust")]
#[needs(invalid_capability)]
func skipped() { println("not selected") }
#[needs(io)]
func main() { println(42) }
"#,
    );
    assert_eq!(stdout(work.call(&["run", "main.mika"])), b"42\n");
    stdout(work.call(&["check", "--native", "--target", "linux-x86_64", "main.mika"]));
}

#[test]
fn restricted_scope_rejects_opaque_rust_before_launching_rustc() {
    let work = Project::new();
    work.write("legacy.rs", "pub fn external() -> i64 { 42 }");
    work.write(
        "main.mika",
        r#"
import { external } from legacy
#[needs()]
func int restricted() { return external() }
func main() { println(restricted()) }
"#,
    );
    let result = work.call(&["run", "main.mika"]);
    assert!(!result.status.success());
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(
        error.contains("restricted") && error.contains("external"),
        "{error}"
    );
}

#[test]
fn filesystem_access_is_an_explicit_capability() {
    let work = Project::new();
    work.write("note.txt", "contents");
    let source = r#"
import { read } from @fs
#[needs(fs, io)]
func main() { println(read("note.txt")) }
"#;
    work.write("main.mika", source);
    assert_eq!(stdout(work.call(&["run", "main.mika"])), b"contents\n");
    work.write("main.mika", &source.replace("needs(fs, io)", "needs(io)"));
    let result = work.call(&["run", "main.mika"]);
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    let stderr = String::from_utf8(result.stderr).unwrap();
    assert!(stderr.contains("fs"), "{stderr}");
}

#[test]
fn branch_guards_build_portable_native_images_without_external_tools() {
    let work = Project::new();
    work.write(
        "main.mika",
        include_str!("../../../examples/mikasa/astra-guarded-month.mika"),
    );
    for (target, output, magic) in [
        ("linux-x86_64", "month.elf", &b"\x7fELF"[..]),
        ("windows-x86_64", "month.exe", &b"MZ"[..]),
    ] {
        stdout(work.call(&[
            "build",
            "--native",
            "--target",
            target,
            "main.mika",
            "-o",
            output,
        ]));
        let path = work.0.join(output);
        assert!(fs::read(&path).unwrap().starts_with(magic));
        if cfg!(all(target_arch = "x86_64", target_os = "linux")) && target == "linux-x86_64"
            || cfg!(all(target_arch = "x86_64", target_os = "windows"))
                && target == "windows-x86_64"
        {
            let out = Command::new(&path).current_dir(&work.0).output().unwrap();
            assert_eq!(
                String::from_utf8(stdout(out))
                    .unwrap()
                    .replace("\r\n", "\n"),
                "1\n1\n7\n12\n1\n"
            );
        }
    }
    work.write(
        "bad.mika",
        "func IntRange<1,12> month(n: int) { if 1 <= n || n <= 12 { return n } else { return 1 } }",
    );
    let failed = work.call(&[
        "build",
        "--native",
        "--target",
        "linux-x86_64",
        "bad.mika",
        "-o",
        "bad.elf",
    ]);
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("cannot prove"));
    assert!(!work.0.join("bad.elf").exists());
}
