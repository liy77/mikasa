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
