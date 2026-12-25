//! Verify that the ordinary Rust transpiler expands the same macro source.
use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "mikasa-macro-rust-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn macros_expand_through_mikasa_and_generated_rust_executes() {
    let p = Scratch::new();
    fs::write(
        p.0.join("properties.kson"),
        "name = \"macro_test\"\nversion = \"0.1.0\"\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        p.0.join("main.mika"),
        include_str!("../examples/native/declarative_macros.mika"),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&p.0)
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--backend", "rust", "main.mika", "-o", "dist"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rust = p.0.join("dist/rust");
    let text = fs::read_to_string(rust.join("src/main.rs")).unwrap();
    assert!(
        !text.contains("accumulate!(") && text.contains("__mika_macro_"),
        "{text}"
    );
    let output = Command::new("cargo")
        .current_dir(&rust)
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_BUILD_JOBS", "2")
        .env("CARGO_INCREMENTAL", "0")
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "true\ntrue\ntrue\ntrue\ntrue\n"
    );
}

#[test]
fn metaprogramming_asserts_and_metadata_lower_in_rust() {
    let p = Scratch::new();
    fs::write(
        p.0.join("properties.kson"),
        "name = \"meta_test\"\nversion = \"0.1.0\"\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        p.0.join("main.mika"),
        include_str!("../examples/native/metaprogramming.mika"),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&p.0)
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--backend", "rust", "main.mika", "-o", "dist"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = fs::read_to_string(p.0.join("dist/rust/src/main.rs")).unwrap();
    assert!(
        !text.contains("comptime(")
            && !text.contains("comptime_const")
            && !text.contains("ct_field_count"),
        "{text}"
    );
    let output = Command::new("cargo")
        .current_dir(p.0.join("dist/rust"))
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_BUILD_JOBS", "2")
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "true\n".repeat(10)
    );
    fs::write(
        p.0.join("bad.mika"),
        "comptime_assert(false,\"broken layout\")\nfunc main(){}",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&p.0)
        .args(["check", "bad.mika"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("broken layout"));
}
