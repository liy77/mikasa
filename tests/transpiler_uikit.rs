use std::{env, fs, path::PathBuf, process::Command};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn rust_uikit_builds_and_runs_same_window_state_fixture() {
    let dir = (0..100)
        .find_map(|i| {
            let p = env::temp_dir().join(format!("mikasa-uikit-rust-{}-{i}", std::process::id()));
            match fs::create_dir(&p) {
                Ok(()) => Some(p),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(e) => panic!("{e}"),
            }
        })
        .expect("unique fixture");
    let f = Fixture(dir);
    fs::write(
        f.0.join("properties.kson"),
        "name = 'mikasa_uikit_cli'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/native/uikit_state.mika"),
    )
    .unwrap();
    // The legacy compile-only form explicitly requests the Rust transpiler,
    // including in the native-first CLI.
    let emitted = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&f.0)
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_NET_OFFLINE", "true")
        .args(["-c", "-i", "main.mika"])
        .output()
        .unwrap();
    assert!(emitted.status.success(), "{emitted:?}");
    let rust = f.0.join("dist/rust");
    assert!(rust
        .join("__mikasa__/std/native_uikit/src/lib.rs")
        .is_file());
    let output = Command::new("cargo")
        .current_dir(&rust)
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", f.0.join("cargo-target"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "true\n".repeat(10)
    );
}
