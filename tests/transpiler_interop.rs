//! CForge CLI actually links and runs the same local ABI source used by Astra.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static ID: AtomicU64 = AtomicU64::new(0);
        let id = ID.fetch_add(1, Ordering::Relaxed);
        let f =
            Self(std::env::temp_dir().join(format!("cforge-interop-{}-{id}", std::process::id())));
        fs::create_dir(&f.0).unwrap();
        f.put(
            "properties.kson",
            "name = \"interop_test\"\nversion = \"0.1.0\"\nedition = 2021\n",
        );
        f
    }

    fn put(&self, file: &str, body: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    fn bridge(&self, directory: &str, answer: i64) {
        self.put(
            &format!("{directory}/Cargo.toml"),
            r#"
[package]
name = "test-bridge-package"
version = "0.1.0"
edition = "2021"
[lib]
name = "test_bridge_native"
crate-type = ["rlib", "cdylib"]
"#,
        );
        self.put(
            &format!("{directory}/src/lib.rs"),
            &format!(
                r#"
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn answer(x: i64) -> i64 {{
    let mut result = {answer};
    #[cfg(windows)]
    {{ result += 2; }}
    result + x
}}
"#
            ),
        );
    }

    fn mikasa(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env("CARGO_NET_OFFLINE", "true")
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("CFORGE_TARGET")
            .args(args)
            .output()
            .unwrap()
    }

    fn cargo_run(&self, dir: &str) -> Output {
        Command::new("cargo")
            .args(["run", "--offline", "--quiet"])
            .current_dir(self.0.join(dir))
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_TARGET_DIR", self.0.join("artifacts"))
            .output()
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}\n{}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn actual_cargo_links_dir_import_with_custom_lib_name_and_nested_origin() {
    let f = Fixture::new();
    f.bridge("nested/bridge", 40);
    f.put("nested/bridge.rs", "pub fn answer(_x: i64) -> i64 { -1 }");
    f.put(
        "nested/wrapper.mika",
        r#"
#[config(backend = "rust")]
import { answer } from "./bridge";
"#,
    );
    f.put(
        "main.mika",
        r#"
import("nested/wrapper.mika");
#[config(backend = "vm")]
import { answer } from "./inactive";
func main() { println(answer(2)); }
"#,
    );
    success(f.mikasa(&["build", "--backend", "rust", "main.mika"]));
    let manifest = fs::read_to_string(f.0.join("dist/rust/Cargo.toml")).unwrap();
    assert!(
        manifest.contains("test-bridge-package = { path"),
        "{manifest}"
    );
    assert!(!manifest.contains("inactive"), "{manifest}");
    let expected = if cfg!(windows) { "44" } else { "42" };
    assert_eq!(success(f.cargo_run("dist/rust")).trim(), expected);
}

#[test]
fn reject_conflicting_local_crate_origins() {
    let f = Fixture::new();
    f.bridge("left", 1);
    f.bridge("right", 2);
    f.put(
        "main.mika",
        r#"
import { answer } from "./left";
import { answer2 } from "./right";
func main() { println(answer(0)); }
"#,
    );
    let out = f.mikasa(&["build", "--backend", "rust", "main.mika"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("two local paths"));
}

#[test]
fn capability_checks_happen_before_codegen_and_after_config() {
    let f = Fixture::new();
    f.put(
        "relay.mika",
        r#"
func relay() { println(42); }
"#,
    );
    f.put(
        "main.mika",
        r#"
import("relay.mika");
#[config(backend = "vm")]
#[needs()]
func inactive() { println(1); }

#[needs(io)]
func main() { relay(); }
"#,
    );
    success(f.mikasa(&["build", "--backend", "rust", "main.mika"]));
    assert_eq!(success(f.cargo_run("dist/rust")).trim(), "42");

    f.put(
        "main.mika",
        r#"
import("relay.mika");
#[needs()]
func main() { relay(); }
"#,
    );
    let out = f.mikasa(&["build", "--backend", "rust", "main.mika"]);
    assert!(!out.status.success());
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(error.contains("io"), "{error}");
}

#[test]
fn foreign_symbols_are_not_assumed_pure() {
    let f = Fixture::new();
    f.bridge("bridge", 40);
    f.put(
        "main.mika",
        r#"
import { answer } from "./bridge";
#[needs()]
func int innocent() { return answer(2); }
func main() { println(innocent()); }
"#,
    );
    let out = f.mikasa(&["build", "--backend", "rust", "main.mika"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("answer"));
}

#[test]
fn package_entry_transpiles_native_cargo_import_and_fast_check_validates_effects() {
    let f = Fixture::new();
    f.bridge("bridge", 40);
    f.put(
        "src/main.mika",
        r#"
import { answer } from "../bridge";
func main() { println(answer(2)); }
"#,
    );
    success(f.mikasa(&["build", "--backend", "rust", "."]));
    let expected = if cfg!(windows) { "44" } else { "42" };
    assert_eq!(success(f.cargo_run("dist/rust")).trim(), expected);

    f.put("src/helper.mika", "func hello() { println(1); }\n");
    f.put(
        "src/check.mika",
        r#"
import("helper.mika");
#[needs()]
func main() { hello(); }
"#,
    );
    let err = f.mikasa(&["check", "src/check.mika"]);
    assert!(!err.status.success());
    let msg = String::from_utf8_lossy(&err.stderr);
    assert!(msg.contains("io"), "{msg}");
}

#[test]
fn comptime_agrees_through_transpiler_vm_and_native() {
    let f = Fixture::new();
    f.put(
        "leaf.mika",
        r#"
#[config(all(backend = "rust", backend = "vm"))]
func int dead() { return comptime(1 / 0); }
#[needs()]
func int answer() { return comptime(6 * 7); }
"#,
    );
    f.put(
        "main.mika",
        r#"
import("leaf.mika");
func main() { println(answer()); println(comptime(!false && (1 < 2))); }
"#,
    );
    success(f.mikasa(&["check", "main.mika"]));
    success(f.mikasa(&["build", "--backend", "rust", "main.mika"]));
    let expected = "42\ntrue";
    assert_eq!(
        success(f.cargo_run("dist/rust"))
            .trim()
            .replace("\r\n", "\n"),
        expected
    );
    assert_eq!(
        success(f.mikasa(&["vm", "run", "main.mika"]))
            .trim()
            .replace("\r\n", "\n"),
        expected
    );
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    {
        let executable = if cfg!(windows) {
            "comptime.exe"
        } else {
            "comptime.out"
        };
        success(f.mikasa(&["vm", "build", "main.mika", "--native", "-o", executable]));
        assert_eq!(
            success(Command::new(f.0.join(executable)).output().unwrap())
                .trim()
                .replace("\r\n", "\n"),
            expected
        );
    }
}

#[test]
fn bad_comptime_in_an_active_import_is_rejected_before_codegen() {
    let f = Fixture::new();
    f.put("main.mika", "import(\"leaf.mika\");\nfunc main() {}\n");
    f.put("leaf.mika", "func int bad() { return comptime(1 / 0); }\n");
    for args in [
        &["check", "main.mika"][..],
        &["build", "--backend", "rust", "main.mika"],
        &["vm", "run", "main.mika"],
    ] {
        let out = f.mikasa(args);
        assert!(!out.status.success(), "{args:?}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("comptime"),
            "{out:?}"
        );
    }
    assert!(!f.0.join("dist/rust/src/main.rs").exists());
}
