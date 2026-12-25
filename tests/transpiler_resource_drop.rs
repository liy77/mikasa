//! The same checked-source example also runs through actual Rust Drop.
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Output},
};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

#[test]
fn rust_transpiled_drop_matches_the_checked_vm() {
    rust_parity(include_str!("../examples/mikasa/resource-drop.mika"));
}

#[test]
fn rust_transpiled_result_matches_the_checked_vm() {
    rust_parity(include_str!("../examples/mikasa/result-propagation.mika"));
}

#[test]
fn rust_transpiled_result_operands_match_the_checked_vm() {
    rust_parity(include_str!("../examples/mikasa/result-operands.mika"));
}

fn rust_parity(source: &str) {
    let dir = Fixture(
        (0..100)
            .find_map(|i| {
                let path = env::temp_dir()
                    .join(format!("mikasa-transpile-drop-{}-{i}", std::process::id()));
                match fs::create_dir(&path) {
                    Ok(()) => Some(path),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(e) => panic!("{e}"),
                }
            })
            .expect("temporary directory"),
    );
    fs::write(
        dir.0.join("properties.kson"),
        "name = 'mikasa_resource_drop'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();

    fs::write(dir.0.join("main.mika"), source).unwrap();
    let tool = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
        cmd.current_dir(&dir.0)
            .env_remove("CFORGE_TARGET")
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_NET_OFFLINE", "true");
        cmd
    };
    let expected = success(
        tool()
            .args(["vm", "run", "--owned", "main.mika"])
            .env("PATH", dir.0.join("no-tools"))
            .output()
            .unwrap(),
    );
    success(
        tool()
            .args(["build", "--backend", "rust", "main.mika"])
            .output()
            .unwrap(),
    );
    let target = dir.0.join("cargo-target");
    success(
        Command::new("cargo")
            .args(["build", "--offline", "--quiet"])
            .current_dir(dir.0.join("dist/rust"))
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_TARGET_DIR", &target)
            .output()
            .unwrap(),
    );
    let executable = target
        .join("debug")
        .join(format!("mikasa_resource_drop{}", env::consts::EXE_SUFFIX));
    assert_eq!(
        success(
            Command::new(executable)
                .env("PATH", dir.0.join("no-tools"))
                .output()
                .unwrap()
        ),
        expected
    );
}
