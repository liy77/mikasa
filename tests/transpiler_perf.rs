//! Regression tests for the optimized CForge CLI paths. Wall time is measured
//! separately: scheduler noise must not make the repository tests flaky.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static ID: AtomicU64 = AtomicU64::new(0);
        let id = ID.fetch_add(1, Ordering::Relaxed);
        let p =
            Self(std::env::temp_dir().join(format!("mk-cforge-perf-{}-{id}", std::process::id())));
        fs::create_dir(&p.0).unwrap();
        p.write(
            "properties.kson",
            "name = \"perf_regression\"\nversion = \"0.1.0\"\nedition = 2021\n",
        );
        p
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn bytes(&self, path: &str) -> Vec<u8> {
        fs::read(self.0.join(path)).unwrap()
    }

    fn cli(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
        cmd.current_dir(&self.0)
            .env_remove("CFORGE_TARGET")
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_NET_OFFLINE", "true")
            .args(args);
        cmd
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(out: Output) -> Output {
    assert!(
        out.status.success(),
        "status {}:\n{}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

#[test]
fn indexed_diagnostics_preserve_regions_and_identifier_boundaries() {
    let p = Project::new();
    p.write(
        "main.mika",
        concat!(
            "// é: unused\n",
            "func int unused() { return 1; }\n",
            "func int used() { return 7; }\n",
            "pub func int offered() { return 2; }\n",
        "func int café() { return 4; }\n",
            "func int uses_used() { return used(); }\n",
            "func main() { println(\"{ unused} uses_usedness\"); println(uses_used() + café()); }\n",
            "/* ignored { unused } */\n",
        ),
    );
    let out = success(p.cli(&["check", "main.mika"]).output().unwrap());
    let warnings = String::from_utf8_lossy(&out.stderr);
    assert_eq!(warnings.matches("is never used").count(), 1, "{warnings}");
    assert!(
        warnings.contains("function \x60unused\x60 is never used"),
        "{warnings}"
    );
    assert!(warnings.contains("main.mika:2:"), "{warnings}");
    assert!(!warnings.contains("unbalanced braces"), "{warnings}");
}

#[test]
fn cold_and_warm_package_outputs_are_deterministic_and_child_edits_invalidate() {
    let p = Project::new();
    p.write("src/lib.mika", "// package lib\n");
    let paths: Vec<_> = (0..12).map(|i| format!("dist/rust/src/m{i}.rs")).collect();
    for i in 0..12 {
        p.write(&format!("src/m{i}.mika"),&format!(
            "import(\"../parts/m{i}.mika\");\nfunc int add{i}(x: int) {{ return x + value{i}(); }}\n"
        ));
        p.write(
            &format!("parts/m{i}.mika"),
            &format!("func int value{i}() {{ return {i}; }}\n"),
        );
    }
    success(
        p.cli(&["build", "--backend", "rust", "."])
            .output()
            .unwrap(),
    );
    let emitted: Vec<_> = paths.iter().map(|path| p.bytes(path)).collect();
    let cache = p.bytes("dist/.cforge_cache.json");
    let unchanged_time = fs::metadata(p.0.join(&paths[4]))
        .unwrap()
        .modified()
        .unwrap();
    success(
        p.cli(&["build", "--backend", "rust", "."])
            .output()
            .unwrap(),
    );
    assert_eq!(
        p.bytes("dist/.cforge_cache.json"),
        cache,
        "warm cache should be byte-identical"
    );
    assert_eq!(
        fs::metadata(p.0.join(&paths[4]))
            .unwrap()
            .modified()
            .unwrap(),
        unchanged_time
    );
    p.write("parts/m3.mika", "func int value3() { return 317; }\n");
    success(
        p.cli(&["build", "--backend", "rust", "."])
            .output()
            .unwrap(),
    );
    for (i, path) in paths.iter().enumerate() {
        let content = p.bytes(path);
        if i == 3 {
            assert_ne!(content, emitted[i]);
            assert!(String::from_utf8_lossy(&content).contains("317"));
        } else {
            assert_eq!(content, emitted[i], "unexpected rewrite: {path}");
        }
    }
}

#[test]
fn ambiguous_flattened_destinations_fail_without_racing_writes() {
    let p = Project::new();
    p.write("src/lib.mika", "// package lib\n");
    p.write("src/a/same.mika", "func int first() { return 1; }\n");
    p.write("src/b/same.mika", "func int second() { return 2; }\n");
    let out = p
        .cli(&["build", "--backend", "rust", "."])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("multiple sources map"));
}

#[cfg(unix)]
#[test]
fn normal_run_delegates_to_cargo_only_once_and_keeps_exit_code() {
    use std::os::unix::fs::PermissionsExt;
    let p = Project::new();
    p.write("main.mika", "func main() { println(42); }");
    p.write(
        "bin/cargo",
        r#"#!/bin/sh
printf '%s\n' "$1" >> "$MIKASA_TEST_CARGO_LOG"
case "$1" in
  --version) printf 'cargo 1.0\n';;
  run) exit 23;;
  *) exit 51;;
esac
"#,
    );
    let shim = p.0.join("bin/cargo");
    fs::set_permissions(shim, fs::Permissions::from_mode(0o755)).unwrap();
    let mut paths = vec![p.0.join("bin")];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let log = p.0.join("cargo-log");
    let out = p
        .cli(&["run", "--backend", "rust", "main.mika"])
        .env("PATH", std::env::join_paths(paths).unwrap())
        .env("MIKASA_TEST_CARGO_LOG", &log)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(23), "{out:?}");
    let invocations = fs::read_to_string(log).unwrap();
    assert_eq!(
        invocations
            .lines()
            .filter(|line| *line != "--version")
            .collect::<Vec<_>>(),
        vec!["run"]
    );
}
