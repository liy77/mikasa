#![cfg(all(
    target_arch = "x86_64",
    any(target_os = "windows", target_os = "linux")
))]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

const DEMO: &str = include_str!("../../../examples/mikasa/ml-kem-768-hosted-aot.mika");

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("astra-pqc-elf-test-{}-{id}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, source: &str) -> PathBuf {
        let source_path = self.0.join("source.mika");
        fs::write(&source_path, source).unwrap();
        source_path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("source.mika"));
        let _ = fs::remove_dir(&self.0);
    }
}

fn run(args: &[&str], file: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(args)
        .arg(file)
        .output()
        .unwrap()
}

fn reject(output: Output, marker: &str) {
    assert!(!output.status.success(), "unexpected hosted AOT result");
    assert!(
        output.stdout.is_empty(),
        "hosted AOT flushed partial output"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(marker),
        "unexpected rejection"
    );
}

#[cfg(windows)]
fn wsl_backend() -> Option<Vec<&'static str>> {
    #[cfg(windows)]
    {
        let mut wsl = Command::new("wsl.exe");
        use std::os::windows::process::CommandExt;
        if !wsl
            .creation_flags(0x08000000)
            .args(["-d", "Ubuntu", "--exec", "/bin/true"])
            .output()
            .is_ok_and(|result| result.status.success())
        {
            eprintln!("Ubuntu WSL unavailable; Linux ELF execution was not verified");
            return None;
        }
        Some(vec![
            "native-hosted-pqc",
            "--allow-ml-kem768",
            "--trace",
            "--wsl",
        ])
    }
}

const LOCAL: &[&str] = &["native-hosted-pqc", "--allow-ml-kem768", "--trace"];

#[test]
fn grant_is_checked_before_path_lookup() {
    let scratch = Scratch::new();
    let file = scratch.0.join("missing.mika");
    reject(run(&["native-hosted-pqc"], &file), "not authorized");
    reject(
        run(&["native-hosted-pqc", "--allow-ml-kem768"], &file),
        "regular .mika",
    );
}

fn fresh_worker_owns_control_flow_not_provider_objects(args: &[&str], route: &str) {
    let scratch = Scratch::new();
    let file = scratch.write(DEMO);
    let output = run(args, &file);
    assert!(
        output.status.success(),
        "hosted provider executable failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"Hosted ML-KEM-768 exchange complete\n");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(route));
    assert!(stderr.contains("broker=pqc-handles-v1"));
    reject(run(&["native"], &file), "pqc");
}

#[test]
fn fresh_native_worker_owns_control_flow_not_provider_objects() {
    let route = if cfg!(windows) {
        "target=windows-x86_64 execution=pe-child"
    } else {
        "target=linux-x86_64 execution=elf-child"
    };
    fresh_worker_owns_control_flow_not_provider_objects(LOCAL, route);
}

#[cfg(windows)]
#[test]
fn explicit_wsl_also_runs_the_pqc_hosted_linux_elf() {
    if std::env::var_os("MIKASA_TEST_WSL").as_deref() == Some(std::ffi::OsStr::new("1")) {
        let args = wsl_backend().expect("MIKASA_TEST_WSL=1 requires Ubuntu WSL");
        fresh_worker_owns_control_flow_not_provider_objects(
            &args,
            "target=linux-x86_64 execution=elf-child",
        );
    }
}

#[test]
fn failed_provider_assertion_does_not_flush_prior_literal_output() {
    let args = LOCAL;
    let scratch = Scratch::new();
    let mismatch = DEMO
        .replace(
            "derive_key_bytes(&receiver_secret, label)",
            "derive_key_bytes(&receiver_secret, \"sample/other/v1\")",
        )
        .replace("func main() {", "func main() {\n    println(\"partial\")");
    let file = scratch.write(&mismatch);
    reject(run(args, &file), "pqc_derived_keys_differ");
    let file = scratch.write(&DEMO.replace(
        "println(\"Hosted ML-KEM-768 exchange complete\")",
        "println(sender_key_handle)",
    ));
    reject(run(args, &file), "unsupported hosted PQC source");
}
