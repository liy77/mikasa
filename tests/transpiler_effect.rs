use std::{fs, path::PathBuf, process::Command};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn effect_plans_and_tasks_share_real_rust_runtime() {
    let dir = std::env::temp_dir().join(format!("mikasa-effect-rust-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let f = Fixture(dir);
    fs::write(
        f.0.join("properties.kson"),
        "name = 'mikasa_effect_rust'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/native/effect_advanced.mika"),
    )
    .unwrap();
    let cli = env!("CARGO_BIN_EXE_mikasa");
    let out = Command::new(cli)
        .current_dir(&f.0)
        .args(["check", "main.mika"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let out = Command::new(cli)
        .current_dir(&f.0)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let rust = f.0.join("dist/rust");
    let manifest =
        fs::read_to_string(rust.join("__mikasa__/std/native_effect/Cargo.toml")).unwrap();
    assert!(manifest.contains("mikasa_native_tasks") && manifest.contains("../native_tasks"));
    let out = Command::new("cargo")
        .current_dir(&rust)
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", f.0.join("cargo-target"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "true\n".repeat(40)
    );
    fs::write(
        f.0.join("main.mika"),
        "import { Effect } from @effect\nfunc main() { println(Effect::sleep(1).run().ok()) }\n",
    )
    .unwrap();
    let out = Command::new(cli)
        .current_dir(&f.0)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let out = Command::new("cargo")
        .current_dir(&rust)
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", f.0.join("cargo-target"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "true\n"
    );
    for (example, count) in [
        (include_str!("../examples/native/effect_race.mika"), 31),
        (include_str!("../examples/native/effect_operators.mika"), 27),
        (include_str!("../examples/native/effect_runtime.mika"), 28),
        (include_str!("../examples/native/effect_generic.mika"), 23),
        (include_str!("../examples/native/effect_escaping.mika"), 9),
        (include_str!("../examples/native/effect_recursive.mika"), 7),
        (include_str!("../examples/native/effect_heap.mika"), 29),
        (include_str!("../examples/native/effect_box.mika"), 8),
        (include_str!("../examples/native/effect_heap_auto.mika"), 8),
    ] {
        fs::write(f.0.join("main.mika"), example).unwrap();
        let out = Command::new(cli)
            .current_dir(&f.0)
            .env("CARGO_NET_OFFLINE", "true")
            .env_remove("CFORGE_TARGET")
            .env_remove("CARGO_BUILD_TARGET")
            .args(["build", "--backend", "rust", "main.mika"])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let out = Command::new("cargo")
            .current_dir(&rust)
            .args(["run", "--offline", "--quiet"])
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_TARGET_DIR", f.0.join("cargo-target"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(count)
        );
    }
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/native/effect_retry_budget.mika"),
    )
    .unwrap();
    let out = Command::new(cli)
        .current_dir(&f.0)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let out = Command::new("cargo")
        .current_dir(&rust)
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", f.0.join("cargo-target"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "true\n".repeat(8)
    );
}

#[test]
#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
fn pure_fx_runs_without_service_companion() {
    for (file, count) in [
        ("effect_generic.mika", 23),
        ("effect_escaping.mika", 9),
        ("effect_recursive.mika", 7),
        ("effect_box.mika", 8),
    ] {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples/native")
            .join(file);
        let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .arg("run")
            .arg(source)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(count)
        );
    }
}
