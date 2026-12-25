use std::{env, fs, path::PathBuf, process::Command};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn async_rust_uses_real_tokio_and_concurrently_polls_futures() {
    let dir = (0..100)
        .find_map(|i| {
            let dir = env::temp_dir().join(format!("mikasa-tokio-cli-{}-{i}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => Some(dir),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(e) => panic!("{e}"),
            }
        })
        .expect("fixture directory");
    let f = Fixture(dir);
    // A user declaration without features must retain its version while the
    // runtime features needed by generated async code are merged.
    fs::write(
        f.0.join("Cargo.toml"),
        "[package]\nname = \"mikasa_tokio_cli\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\ntokio = \"1\"\n",
    )
    .unwrap();
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/mikasa/async_tokio_concurrent.mika"),
    )
    .unwrap();

    let emitted = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&f.0)
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_NET_OFFLINE", "true")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(
        emitted.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&emitted.stdout),
        String::from_utf8_lossy(&emitted.stderr),
    );
    let rust = f.0.join("dist/rust");
    let manifest = fs::read_to_string(rust.join("Cargo.toml")).unwrap();
    assert!(manifest.contains("tokio"), "{manifest}");
    for feature in ["rt-multi-thread", "time", "macros", "sync"] {
        assert!(manifest.contains(feature), "{manifest}");
    }
    let output = Command::new("cargo")
        .current_dir(rust)
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", f.0.join("cargo-target"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "async Tokio: 42\n",
    );
}
