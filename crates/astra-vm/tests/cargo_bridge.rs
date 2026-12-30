//! Actual locked Cargo → Wasm → Astra CLI integration, with trusted fixtures.
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "astra-cargo-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("could not create fixture: {e}"),
            }
        }
    }

    fn put(&self, path: &str, contents: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn example(&self) {
        macro_rules! fixture {
            ($file:literal) => {
                self.put(
                    $file,
                    include_str!(concat!(
                        "../../../examples/mikasa/rust-interop-cargo/",
                        $file
                    )),
                );
            };
        }
        fixture!("main.mika");
        fixture!("bridge/Cargo.toml");
        fixture!("bridge/Cargo.lock");
        fixture!("bridge/src/lib.rs");
        fixture!("bridge/score-core/Cargo.toml");
        fixture!("bridge/score-core/src/lib.rs");
    }

    fn cli(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_astra"));
        command
            .current_dir(&self.0)
            .env("ASTRA_CACHE_DIR", self.0.join("cache"))
            .env("ASTRA_CARGO", tool("CARGO", "cargo"));
        command
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tool(key: &str, fallback: &str) -> OsString {
    std::env::var_os(key).unwrap_or_else(|| fallback.into())
}

fn wasm_target_installed() -> bool {
    Command::new(tool("RUSTC", "rustc"))
        .args([
            "--print",
            "target-libdir",
            "--target",
            "wasm32-unknown-unknown",
        ])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .is_some_and(|path| std::path::Path::new(path.trim()).is_dir())
}

fn success(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

#[test]
fn explicit_directory_wins_and_same_package_is_loaded_once() {
    let p = Project::new();
    p.example();
    p.put("bridge.rs", "pub fn score() -> i64 { 0 }");
    p.put("lib/helpers.mika", "import { total } from \"../bridge\"");
    p.put(
        "main.mika",
        r#"
import { score, score } from "./bridge"
import("lib/helpers.mika")
func main() { println(score(6), total(6, 7)) }
"#,
    );
    let graph = astra_vm::loader::resolve_runnable_wasm(&p.0.join("main.mika")).unwrap();
    assert_eq!(graph.rs_imports.len(), 1);
    assert!(graph.rs_imports[0].is_cargo());
    assert_eq!(graph.rs_imports[0].names, ["score", "total"]);
    // Existing .rs explicit syntax and bare sibling names stay standalone.
    for from in ["bridge", "\"./bridge.rs\""] {
        p.put("main.mika", &format!("import {{ score }} from {from}"));
        let graph = astra_vm::loader::resolve_runnable_wasm(&p.0.join("main.mika")).unwrap();
        assert_eq!(graph.rs_imports.len(), 1);
        assert!(!graph.rs_imports[0].is_cargo());
    }
}

#[test]
fn direct_and_embedded_wasm_use_real_path_dependency_and_cargo_freshness() {
    if !wasm_target_installed() {
        eprintln!("skipped: install wasm32-unknown-unknown Rust target for real Cargo bridge test");
        return;
    }
    let p = Project::new();
    p.example();
    assert_eq!(
        success(p.cli().args(["run", "main.mika"]).output().unwrap()),
        "42\n91\n"
    );
    // Edit only the transitive library. Cargo must invalidate the bridge even
    // though the bridge source and manifest path are unchanged.
    p.put(
        "bridge/score-core/src/lib.rs",
        "pub fn points(n: i64) -> i64 { n.saturating_mul(11) }",
    );
    assert_eq!(
        success(p.cli().args(["run", "main.mika"]).output().unwrap()),
        "66\n143\n"
    );
    let build = success(p.cli().args(["build", "main.mika"]).output().unwrap());
    assert!(build.contains("1 embedded wasm module(s)"), "{build}");
    fs::remove_file(p.0.join("main.mika")).unwrap();
    fs::remove_dir_all(p.0.join("bridge")).unwrap();
    fs::remove_dir_all(p.0.join("cache")).unwrap();
    let frozen = success(
        p.cli()
            .env("PATH", p.0.join("no-tools"))
            .env("ASTRA_CARGO", p.0.join("no-cargo"))
            .env("RUSTC", p.0.join("no-rustc"))
            .args(["run", "main.ast"])
            .output()
            .unwrap(),
    );
    assert_eq!(frozen, "66\n143\n");
}

#[test]
fn missing_export_and_missing_lock_fail_loudly_before_producing_artifact() {
    if !wasm_target_installed() {
        eprintln!("skipped: install wasm32-unknown-unknown Rust target for real Cargo bridge test");
        return;
    }
    let p = Project::new();
    p.example();
    p.put(
        "main.mika",
        "import { missing } from \"./bridge\"\nprintln(missing())",
    );
    let not_exported = p.cli().args(["build", "main.mika"]).output().unwrap();
    let stderr = String::from_utf8_lossy(&not_exported.stderr);
    assert!(
        !not_exported.status.success() && stderr.contains("no function export `missing`"),
        "{stderr}"
    );
    assert!(!p.0.join("main.ast").exists());
    fs::remove_file(p.0.join("bridge/Cargo.lock")).unwrap();
    let not_locked = p.cli().args(["run", "main.mika"]).output().unwrap();
    let stderr = String::from_utf8_lossy(&not_locked.stderr);
    assert!(
        !not_locked.status.success() && stderr.contains("--locked"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("delegating") && !stderr.contains("Install mikasa"),
        "{stderr}"
    );
    assert!(
        !p.0.join("bridge/Cargo.lock").exists(),
        "build should not create a bridge lockfile"
    );
}

#[test]
fn inactive_cargo_branch_does_not_require_toolchain() {
    let p = Project::new();
    // Even a valid manifest or installed Cargo is unnecessary to a dormant branch.
    p.put("bridge/Cargo.toml", "not toml");
    p.put(
        "main.mika",
        r#"
#[config(backend = "rust")]
import { score } from "./bridge"
func main() { println("no cargo") }
"#,
    );
    assert_eq!(
        success(
            p.cli()
                .env("ASTRA_CARGO", p.0.join("no-cargo"))
                .args(["run", "main.mika"])
                .output()
                .unwrap()
        ),
        "no cargo\n"
    );
    p.put(
        "main.mika",
        "import { score } from \"./bridge\"\nfunc main() {}",
    );
    let native = p
        .cli()
        .env("ASTRA_CARGO", p.0.join("no-cargo"))
        .args(["check", "--native", "--target", "linux-x86_64", "main.mika"])
        .output()
        .unwrap();
    assert!(!native.status.success());
    let diagnostic = String::from_utf8_lossy(&native.stderr);
    assert!(
        diagnostic.contains("Rust native adapter not prepared"),
        "{diagnostic}"
    );
    assert!(diagnostic.contains("mikasa rust bind"), "{diagnostic}");
}

#[cfg(unix)]
#[test]
fn standalone_wasm_fallback_explicitly_requests_rust_backend() {
    use std::os::unix::fs::PermissionsExt;
    let p = Project::new();
    // Not `math`: that name is a built-in library and needs `@`.
    p.put("helpers.rs", "pub fn double(x: i64) -> i64 { x * 2 }");
    p.put(
        "main.mika",
        "import { double } from helpers\nfunc main() { println(double(21)) }",
    );
    // Isolate Astra from any real installation beside it or on PATH. Force
    // the standalone Wasm compiler error, then observe the delegation and
    // exit status with a local stand-in for the Mikasa command.
    let astra = p.0.join("astra");
    let real = env!("CARGO_BIN_EXE_astra");
    if fs::hard_link(real, &astra).is_err() {
        fs::copy(real, &astra).unwrap();
    }
    p.put("mikasa", "#!/bin/sh\nprintf '%s\\n' \"$@\"\nexit 23\n");
    fs::set_permissions(p.0.join("mikasa"), fs::Permissions::from_mode(0o755)).unwrap();
    let input = p.0.join("main.mika");
    let out = Command::new(astra)
        .current_dir(&p.0)
        .env("PATH", "")
        .env("RUSTC", p.0.join("missing-rustc"))
        .env("ASTRA_CACHE_DIR", p.0.join("cache"))
        .arg("run")
        .arg(&input)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(23), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        format!("run\n--backend\nrust\n{}\n", input.display())
    );
}
