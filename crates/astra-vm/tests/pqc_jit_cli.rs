#![cfg(all(
    feature = "jit",
    target_arch = "x86_64",
    any(target_os = "windows", target_os = "linux")
))]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

const DEMO: &str = include_str!("../../../examples/mikasa/ml-kem-768-jit.mika");
const NORMAL_DEMO: &str = include_str!("../../../examples/mikasa/ml-kem-768.mika");

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("astra-pqc-jit-{}-{id}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, source: &str) -> PathBuf {
        let file = self.0.join("test.mika");
        fs::write(&file, source).unwrap();
        file
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(args: &[&str], source: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(args)
        .arg(source)
        .output()
        .unwrap()
}

fn reject(output: Output, message: &str) {
    assert!(!output.status.success(), "unexpected JIT PQC success");
    assert!(
        output.stdout.is_empty(),
        "JIT PQC emitted output on rejection"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(message),
        "wrong JIT PQC rejection"
    );
}

#[test]
fn provider_runs_in_genuine_jit_and_normal_source_still_runs() {
    let temp = Temp::new();
    let file = temp.write(DEMO);
    for _ in 0..2 {
        let out = run(&["jit-pqc", "--allow-ml-kem768"], &file);
        if !out.status.success() {
            panic!(
                "provider-backed Cranelift CLI failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        assert_eq!(out.stdout, b"JIT ML-KEM-768 exchange complete\n");
        assert!(out.stderr.is_empty());
    }
    let file = temp.write(NORMAL_DEMO);
    let output = run(&["run"], &file);
    assert!(output.status.success());
    assert_eq!(output.stdout, b"ML-KEM-768 exchange complete\n");
}

#[test]
fn authority_and_fuel_are_independent_of_source() {
    let temp = Temp::new();
    let file = temp.write(DEMO);
    reject(run(&["jit-pqc"], &file), "JIT PQC not authorized");
    // Authorization is checked before source lookup, parsing, or provider work.
    reject(
        run(&["jit-pqc"], &temp.0.join("not-present.mika")),
        "JIT PQC not authorized",
    );
    reject(run(&["jit"], &file), "pqc");
    reject(
        run(&["jit-pqc", "--allow-ml-kem768", "--fuel", "1"], &file),
        "fuel exhausted",
    );

    // The program diverges only because both ordinary, known derivation
    // contexts differ. Neither diagnostic nor output contains key bytes.
    let different = DEMO.replace(
        "derive_key_bytes(&receiver_secret, label)",
        "derive_key_bytes(&receiver_secret, \"example/other/v1\")",
    );
    // Even already-executed literal output is buffered until successful return.
    let different = different.replace("func main() {", "func main() {\n    println(\"partial\")");
    let file = temp.write(&different);
    reject(
        run(&["jit-pqc", "--allow-ml-kem768"], &file),
        "pqc_derived_keys_differ",
    );
}

#[test]
fn the_profile_has_no_secret_output_or_generic_host_calls() {
    let temp = Temp::new();
    for source in [
        DEMO.replace(
            "println(\"JIT ML-KEM-768 exchange complete\")",
            "println(sender_key_handle)",
        ),
        DEMO.replace(
            "println(\"JIT ML-KEM-768 exchange complete\")",
            "exec(\"unused\")",
        ),
        format!("{DEMO}\nprintln(\"trailing\")"),
        DEMO.replace("keygen, public_key", "keygen, unknown, public_key"),
    ] {
        let file = temp.write(&source);
        reject(
            run(&["jit-pqc", "--allow-ml-kem768"], &file),
            "unsupported hosted PQC source",
        );
    }
}
