//! True Cranelift execution with one explicitly granted bounded file snapshot.
#![cfg(all(
    feature = "jit",
    target_arch = "x86_64",
    any(target_os = "linux", windows)
))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const SOURCE: &str = include_str!("../../../tests/fixtures/hosted_file_main.mika");

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-jit-file-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        for name in ["main.mika", "granted.txt", "ignored.txt"] {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn run(source: &Path, file: Option<&Path>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_astra"));
    cmd.arg("jit-hosted-file")
        .arg(source)
        .arg("--trace")
        .env("PATH", "");
    if let Some(file) = file {
        cmd.arg("--allow-read").arg(file);
    }
    cmd.output().unwrap()
}

fn assert_output(source: &Path, file: &Path, expected: &str) {
    let got = run(source, Some(file));
    let stderr = String::from_utf8_lossy(&got.stderr);
    assert!(got.status.success(), "{stderr}");
    assert!(
        stderr.contains("execution=cranelift access=single-read"),
        "{stderr}"
    );
    assert!(!stderr.contains("granted.txt"), "{stderr}");
    assert_eq!(
        String::from_utf8(got.stdout).unwrap().replace("\r\n", "\n"),
        expected
    );
}

#[test]
fn true_jit_reads_only_the_granted_snapshot_with_exact_native_contract() {
    let scratch = Scratch::new();
    let source = scratch.write("main.mika", SOURCE);
    let other = scratch.write("ignored.txt", b"untouched");
    let selected = scratch.0.join("granted.txt");
    for (bytes, expected) in [
        ([0xc3, 0xa9, 0, 90].as_slice(), "4 3 195 90 -1 true false\n"),
        (b"", "0 0 -1 -1 -1 false true\n"),
        (b"123456", "error -3\n"),
        (&[0xff], "error -4\n"),
    ] {
        fs::write(&selected, bytes).unwrap();
        assert_output(&source, &selected, expected);
        assert_eq!(fs::read(&selected).unwrap(), bytes);
    }
    assert_output(&source, &scratch.0, "error -2\n");
    assert_output(&source, &scratch.0.join("missing.txt"), "error -1\n");
    let max = SOURCE
        .replace("read_text_limit(5)", "read_text_limit(65536)")
        .replace("file_byte_at(3)", "file_byte_at(65535)")
        .replace("file_byte_at(4)", "file_byte_at(65536)");
    fs::write(&source, max).unwrap();
    fs::write(&selected, vec![b'Q'; 65_536]).unwrap();
    assert_output(&source, &selected, "65536 65536 81 81 -1 false false\n");
    fs::write(&selected, vec![b'Q'; 65_537]).unwrap();
    assert_output(&source, &selected, "error -3\n");
    assert_eq!(fs::read(other).unwrap(), b"untouched");
}

#[test]
fn profile_refuses_missing_grant_and_ambient_filesystem_or_internal_calls() {
    let scratch = Scratch::new();
    let file = scratch.write("granted.txt", b"selected");
    let src = scratch.write("main.mika", SOURCE);
    let denial = run(&src, None);
    assert!(
        !denial.status.success() && denial.stdout.is_empty(),
        "{denial:?}"
    );
    for bad in [
        SOURCE.replacen("func main() {", "import(\"local.mika\")\nfunc main() {", 1),
        SOURCE.replace("read_text_limit(5)", "read_text_limit(65537)"),
        SOURCE.replace("file_byte_at(0)", "__astra_file_packet()"),
        SOURCE.replace(
            "file_byte_at(0)",
            "std::fs::read_to_string(\"granted.txt\")",
        ),
    ] {
        fs::write(&src, bad).unwrap();
        let denied = run(&src, Some(&file));
        assert!(
            !denied.status.success() && denied.stdout.is_empty(),
            "{denied:?}"
        );
    }
    assert_eq!(fs::read(file).unwrap(), b"selected");
}

#[test]
fn scoped_output_cap_publishes_no_partial_stdout_on_guest_trap() {
    let scratch = Scratch::new();
    let source = scratch.write(
        "main.mika",
        format!(
            r#"import {{ read_text_limit }} from hosted_file
func main() {{
    match read_text_limit(8) {{
        Ok(_) => {{
            line = "{}"
            println(line)
            println(line)
            println(line)
        }},
        Err(code) => println(code)
    }}
}}
"#,
            "x".repeat(23_000)
        ),
    );
    let selected = scratch.write("granted.txt", "ok");
    let out = run(&source, Some(&selected));
    assert!(
        !out.status.success() && out.stdout.is_empty(),
        "{:?}",
        out.status
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("hosted JIT output exceeds limit"));
}
