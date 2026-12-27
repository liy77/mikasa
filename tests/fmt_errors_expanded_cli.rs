//! Test the native-first formatting and typed diagnostic helpers through the public CLI.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
const SOURCE: &str = include_str!("../examples/mikasa/fmt-errors-native.mika");
const EXPECTED: &str = concat!(
    "café {x} 42 -7\n",
    "1.5 KiB\n",
    "1.0 MB\n",
    "8.0 EiB\n",
    "0 B\n",
    "true\ntrue\ntrue\n",
    "19.88\n",
    "1.25e-03\n",
    "-Mikasa-\n",
    "a😀…\n",
    "\"a\\x0a\"\n",
    "true\n42\ntrue\ntrue\ntrue\n"
);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p = std::env::temp_dir().join(format!(
            "mikasa-fmt-errors-{}-{nonce}-{serial}",
            std::process::id()
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn write(&self, name: &str, s: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, s).unwrap();
        path
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn cli(args: &[&str], file: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .args(args)
        .arg(file)
        .output()
        .unwrap()
}
fn success(out: Output) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        EXPECTED
    );
}
fn failed(out: Output) {
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("falha de teste"));
}
#[test]
fn template_units_errors_and_fatal_diagnostics() {
    let tmp = Scratch::new();
    let source = tmp.write("success.mika", SOURCE);
    success(cli(&["vm", "run"], &source));
    // The text_data UTF-8 decoder used to print the demonstration is not
    // available in checked-ownership mode. Exercise the same byte API there.
    let owned = tmp.write("owned.mika", r#"
import { Fmt } from @fmt
import { ErrorInfo, error_first } from @error
import { panic_assert_eq_int } from @panic
func main() {
    match Fmt::byte_size(1536,true) {
        Ok(bytes) => { println(bytes.len() == 7 && bytes[0] == 49 && bytes[2] == 53 && bytes[4] == 75 && bytes[6] == 66) }
        Err(_) => println(false)
    }
    values: Vec<int> = [42]
    match Fmt::template("{}",values) {
        Ok(bytes) => println(bytes.len() == 2 && bytes[0] == 52 && bytes[1] == 50)
        Err(_) => println(false)
    }
    info = ErrorInfo::new(-7,2,42)
    println(info.is_error() && error_first(-7,-9) == -7)
    panic_assert_eq_int(4,4)
}
"#);
    let owned_out = cli(&["vm", "run", "--owned"], &owned);
    assert!(
        owned_out.status.success(),
        "{}",
        String::from_utf8_lossy(&owned_out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&owned_out.stdout).replace("\r\n", "\n"),
        "true\ntrue\ntrue\n"
    );
    let fail=tmp.write("failure.mika","import { panic_assert_message } from @panic\nfunc main() { panic_assert_message(false,\"falha de teste\"); println(\"unexpected\") }\n");
    failed(cli(&["vm", "run"], &fail));
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    ))]
    {
        let target = if cfg!(windows) {
            "windows-x86_64"
        } else {
            "linux-x86_64"
        };
        for (path, name, expected_success) in
            [(&source, "success", true), (&fail, "failure", false)]
        {
            let exe = tmp.0.join(if cfg!(windows) {
                format!("{name}.exe")
            } else {
                name.into()
            });
            let built = Command::new(env!("CARGO_BIN_EXE_mikasa"))
                .args(["build", "--target", target])
                .arg(path)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(
                built.status.success(),
                "{}",
                String::from_utf8_lossy(&built.stderr)
            );
            let run = Command::new(&exe).output().unwrap();
            if expected_success {
                success(run)
            } else {
                failed(run)
            }
        }
    }
}

#[test]
fn typed_formatting_and_errors_match_generated_rust() {
    let tmp = Scratch::new();
    tmp.write("main.mika", SOURCE);
    tmp.write(
        "properties.kson",
        "name='mikasa_fmt_errors_fixture'\nversion='0.1.0'\nedition=2021\n",
    );
    let built = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&tmp.0)
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let out = Command::new("cargo")
        .current_dir(tmp.0.join("dist/rust"))
        .args(["run", "--offline", "--quiet"])
        .env("CARGO_TARGET_DIR", tmp.0.join("target"))
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .unwrap();
    success(out);
}
