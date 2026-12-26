use std::{env, fs, path::PathBuf, process::Command};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn rust_task_and_promise_classes_run_real_tokio_jobs() {
    let dir = (0..100)
        .find_map(|i| {
            let dir = env::temp_dir().join(format!("mikasa-tasks-cli-{}-{i}", std::process::id()));
            match fs::create_dir(&dir) {
                Ok(()) => Some(dir),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(e) => panic!("{e}"),
            }
        })
        .expect("fixture directory");
    let f = Fixture(dir);
    fs::write(
        f.0.join("properties.kson"),
        "name = 'mikasa_tasks_cli'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/mikasa/async_tokio_tasks.mika"),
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
    assert!(emitted.status.success(), "{emitted:?}");
    let rust = f.0.join("dist/rust");
    let manifest = fs::read_to_string(rust.join("__mikasa__/std/native_tasks/Cargo.toml")).unwrap();
    assert!(
        manifest.contains("tokio") && manifest.contains("rt-multi-thread"),
        "{manifest}"
    );
    let output = Command::new("cargo")
        .current_dir(rust)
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
        "Tokio Task and Promise: 42\n",
    );
}

#[test]
fn portable_async_fixture_runs_unchanged_on_tokio() {
    let dir = env::temp_dir().join(format!("mikasa-portable-async-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let f = Fixture(dir);
    fs::write(
        f.0.join("properties.kson"),
        "name = 'mikasa_portable_async'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/native/task_await_syntax.mika"),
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
    assert!(emitted.status.success(), "{emitted:?}");
    let out = Command::new("cargo")
        .current_dir(f.0.join("dist/rust"))
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", f.0.join("cargo-target"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
        "true\n".repeat(6)
    );
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/native/task_groups.mika"),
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
    assert!(emitted.status.success(), "{emitted:?}");
    let out = Command::new("cargo")
        .current_dir(f.0.join("dist/rust"))
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", f.0.join("cargo-target"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
        "true\n".repeat(13)
    );
}
