//! The same binary data and typed errors through VM, bytecode and generated Rust.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mikasa-zlib-bytes-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("properties.kson"),
            "name = 'zlib_bytes_test'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        Self(path)
    }

    fn source(&self, code: &str) {
        fs::write(self.0.join("main.mika"), code).unwrap();
    }

    fn mikasa(&self, args: &[&str]) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
        cmd.current_dir(&self.0)
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("CFORGE_TARGET")
            .args(args);
        if args[0] == "vm" {
            cmd.env("PATH", self.0.join("no-tools"))
                .env_remove("CARGO")
                .env_remove("RUSTC");
        }
        cmd.output().unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(out: Output) -> String {
    assert!(
        out.status.success(),
        "status {}, stdout={}, stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

#[test]
fn binary_roundtrip_and_bounded_errors_agree_in_vm_and_rust() {
    let project = Project::new();
    project.source(
        r#"
import { zlib_compress_bytes, zlib_decompress_bytes } from @zlib_bytes
#[needs()]
func pure_zlib_calls() {
    _enc = zlib_compress_bytes(vec![1, 255])
    _dec = zlib_decompress_bytes(vec![120, 156, 3, 0, 0, 0, 0, 1], 0)
}
func main() {
    pure_zlib_calls()
    encoded = zlib_compress_bytes(vec![0, 255, 10, 249, 0, 255, 10]).unwrap()
    raw = zlib_decompress_bytes(encoded, 7).unwrap()
    println(raw.len())
    println(raw[1])
    println(raw[3])

    // Independently generated RFC 1950 fixture for the same raw payload.
    oracle = zlib_decompress_bytes(vec![120, 156, 99, 248, 207, 245, 147, 225, 63, 23, 0, 12, 31, 3, 12], 7).unwrap()
    println(oracle[5])
    println(zlib_decompress_bytes(vec![120, 156, 3, 0, 0, 0, 0, 1], 0).unwrap().len())
    println(zlib_decompress_bytes(vec![120, 156, 99, 4, 0, 0, 2, 0, 2], 0).is_err())
    println(zlib_decompress_bytes(vec![120, 156, 3, 0, 0, 0, 0, 1, 0], 10).is_err())
    println(zlib_decompress_bytes(vec![120, 156, 3, 0, 0, 0, 0, 2], 10).is_err())
    println(zlib_decompress_bytes(vec![120, 156, 3, 0, 0, 0, 0], 10).is_err())
    println(zlib_decompress_bytes(vec![], -1).is_err())
    println(zlib_decompress_bytes(vec![], 2097153).is_err())
}
"#,
    );
    let expected = "7\n255\n249\n255\n0\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\n";
    assert_eq!(
        stdout(project.mikasa(&["vm", "run", "main.mika"])),
        expected
    );
    stdout(project.mikasa(&["vm", "build", "main.mika"]));
    assert_eq!(stdout(project.mikasa(&["vm", "run", "main.ast"])), expected);
    stdout(project.mikasa(&["build", "--backend", "rust", "main.mika"]));
    let generated = project.0.join("dist/rust");
    let manifest =
        fs::read_to_string(generated.join("__mikasa__/std/zlib_bytes/Cargo.toml")).unwrap();
    assert!(manifest.contains("miniz_oxide = \"=0.8.9\""));
    assert!(manifest.contains("zlib-rs = \"=0.6.10\""));
    let output = Command::new("cargo")
        .current_dir(generated)
        .env("CARGO_TARGET_DIR", project.0.join("target"))
        .env_remove("CARGO_BUILD_TARGET")
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert_eq!(stdout(output), expected);
}

#[test]
fn vm_rejects_out_of_range_and_non_integer_elements() {
    let p = Project::new();
    p.source(
        r#"
import { zlib_compress_bytes } from @zlib_bytes
func main() {
    println(zlib_compress_bytes(vec![256]).is_err())
    println(zlib_compress_bytes(vec![-1]).is_err())
    println(zlib_compress_bytes(vec!["not a byte"]).is_err())
}
"#,
    );
    assert_eq!(
        stdout(p.mikasa(&["vm", "run", "main.mika"])),
        "true\ntrue\ntrue\n"
    );
}

#[test]
fn an_unrecognized_import_does_not_inherit_pure_effects() {
    let p = Project::new();
    p.source(
        r#"
import { opaque } from @zlib_bytes
#[needs()]
func checked() { opaque() }
"#,
    );
    for args in [
        &["vm", "run", "main.mika"][..],
        &["build", "--backend", "rust", "main.mika"][..],
    ] {
        let out = p.mikasa(args);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("opaque imported call"));
    }
}
