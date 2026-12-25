//! Exercise config at the command-line entry point, not a substitute parser.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

const LIN: &str = "x86_64-unknown-linux-gnu";
const WIN: &str = "x86_64-pc-windows-gnu";
const PROPS: &str = "name = \"config_test\"\nversion = \"0.1.0\"\nedition = 2021\n";

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static ID: AtomicU64 = AtomicU64::new(0);
        let id = ID.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("mikasa-config-{}-{id}", std::process::id()));
        fs::create_dir(&p).unwrap();
        let this = Self(p);
        this.write("properties.kson", PROPS);
        this
    }

    fn write(&self, path: &str, src: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, src).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    fn mikasa(&self, arguments: &[&str], cargo_target: Option<&str>) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
        cmd.current_dir(&self.0)
            .env_remove("CFORGE_TARGET")
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("RUSTC")
            .env("CARGO_NET_OFFLINE", "true")
            .args(arguments);
        if let Some(target) = cargo_target {
            cmd.env("CARGO_BUILD_TARGET", target);
        }
        cmd.output().unwrap()
    }

    fn build(&self, arguments: &[&str], cargo_target: Option<&str>) {
        success(self.mikasa(arguments, cargo_target));
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.path());
    }
}

fn success(out: Output) {
    assert!(
        out.status.success(),
        "status={}\nstdout:\n{}\nstderr:\n{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn config_selects_imports_before_resolving_and_transpiling_recursively() {
    let p = Project::new();
    p.write(
        "main.mika",
        r#"
#[config(target_os = "linux")]
import("impl/linux.mika");

#[config(target_os = "windows")]
import("impl/windows.mika");

#[config(backend = "native")]
import { now } from nonexistent_compiler_only_dep;

func main() { println(platform()); }
"#,
    );
    p.write(
        "impl/linux.mika",
        r#"
#[config(target_os = "windows")]
import("missing_should_not_be_opened.mika");

#[config(backend = "rust")]
import("linux_leaf.mika");

func string platform() { return linux_name(); }
"#,
    );
    p.write(
        "impl/linux_leaf.mika",
        r#"
#[config(all(target_os = "linux", target_family = "unix", target_arch = "x86_64"))]
func string linux_name() { return "linux_impl"; }
"#,
    );
    p.write(
        "impl/windows.mika",
        r#"
#[config(target_family = "windows")]
func string platform() { return "windows_impl"; }
"#,
    );
    p.build(
        &["build", "--backend", "rust", "main.mika", "-o", "custom"],
        Some(LIN),
    );
    let linux = p.read("custom/rust/src/main.rs");
    let manifest = p.read("custom/rust/Cargo.toml");
    assert!(linux.contains("linux_impl"), "{linux}");
    assert!(
        !linux.contains("windows_impl") && !linux.contains("#[config"),
        "{linux}"
    );
    assert!(
        !manifest.contains("nonexistent_compiler_only_dep"),
        "{manifest}"
    );

    let before = fs::metadata(p.path().join("custom/rust/src/main.rs"))
        .unwrap()
        .modified()
        .unwrap();
    p.build(
        &["build", "--backend", "rust", "main.mika", "-o", "custom"],
        Some(LIN),
    );
    let after = fs::metadata(p.path().join("custom/rust/src/main.rs"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(
        before, after,
        "identical transpilation must not dirty Cargo inputs"
    );

    p.build(
        &["build", "--backend", "rust", "main.mika", "-o", "custom"],
        Some(WIN),
    );
    let windows = p.read("custom/rust/src/main.rs");
    assert!(
        windows.contains("windows_impl") && !windows.contains("linux_impl"),
        "{windows}"
    );
}

#[test]
fn local_package_cache_accounts_for_target_and_nested_changes() {
    let p = Project::new();
    p.write("src/lib.mika", "// Entry module; no deps.");
    p.write(
        "src/provider.mika",
        r#"
#[config(target_os = "linux")]
import("../provider/linux.mika");
#[config(target_os = "windows")]
import("../provider/windows.mika");
"#,
    );
    p.write(
        "provider/linux.mika",
        r#"func string selected() { return "linux_first"; }"#,
    );
    p.write(
        "provider/windows.mika",
        r#"func string selected() { return "windows"; }"#,
    );

    p.build(&["build", "--backend", "rust", "."], Some(LIN));
    let generated = "dist/rust/src/provider.rs";
    assert!(p.read(generated).contains("linux_first"));

    p.write(
        "provider/linux.mika",
        r#"func string selected() { return "linux_second"; }"#,
    );
    p.build(&["build", "--backend", "rust", "."], Some(LIN));
    assert!(p.read(generated).contains("linux_second"));

    p.build(&["build", "--backend", "rust", "."], Some(WIN));
    let windows = p.read(generated);
    assert!(
        windows.contains("\"windows\"") && !windows.contains("linux_second"),
        "{windows}"
    );
}

#[test]
fn cargo_config_dir_and_environment_match_selected_target() {
    let p = Project::new();
    p.write(
        ".cargo/config.toml",
        &format!("[build]\ntarget = \"{LIN}\"\n"),
    );
    p.write(
        "custom/rust/.cargo/config.toml",
        &format!("[build]\ntarget = \"{WIN}\"\n"),
    );
    p.write(
        "main.mika",
        r#"
#[config(target_os = "linux")]
func string platform() { return "linux_pick"; }
#[config(target_os = "windows")]
func string platform() { return "windows_pick"; }
func main() { println(platform()); }
"#,
    );
    p.build(
        &["build", "--backend", "rust", "main.mika", "-o", "custom"],
        None,
    );
    assert!(p.read("custom/rust/src/main.rs").contains("windows_pick"));

    // Cargo uses CARGO_BUILD_TARGET over build.target from file.
    p.build(
        &["build", "--backend", "rust", "main.mika", "-o", "custom"],
        Some(LIN),
    );
    assert!(p.read("custom/rust/src/main.rs").contains("linux_pick"));
}

#[test]
fn fast_check_skips_dead_import_but_reports_live_failure() {
    let p = Project::new();
    p.write(
        "main.mika",
        r#"
#[config(target_os = "windows")]
import("missing.mika");

func main() { println("hello"); }
"#,
    );

    success(p.mikasa(&["check", "main.mika"], Some(LIN)));
    let windows = p.mikasa(&["check", "main.mika"], Some(WIN));
    assert!(!windows.status.success());
    let error = String::from_utf8_lossy(&windows.stderr);
    assert!(error.contains("missing.mika"), "{error}");
}

#[test]
fn annotated_files_fail_closed_for_ambiguous_targets_but_comments_are_not_gates() {
    let p = Project::new();
    let ambig = format!("[build]\ntarget = [\"{LIN}\", \"{WIN}\"]\n");
    p.write(".cargo/config.toml", &ambig);
    p.write(
        "main.mika",
        r#"
    // Example only: #[config(target_os = "windows")]
    func main() { println("hello"); }
"#,
    );
    p.build(&["build", "--backend", "rust", "main.mika"], None);
    p.write(
        "main.mika",
        r#"
#[config(target_os = "linux")]
func main() { println("hello"); }
"#,
    );
    let out = p.mikasa(&["build", "--backend", "rust", "main.mika"], None);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("requires one Cargo build.target"));

    p.write(".cargo/config.toml", "include = \"hidden.toml\"\n");
    let out = p.mikasa(&["build", "--backend", "rust", "main.mika"], None);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Cargo config include"));
}

#[test]
fn local_dependency_inherits_root_target_and_errors_fail_the_build() {
    let p = Project::new();
    p.write(
        "properties.kson",
        &format!("{PROPS}\n$dependencies\n    dep = \"path:dep\"\n"),
    );
    p.write("main.mika", "func main() { println(1); }\n");
    p.write(
        "dep/properties.kson",
        "name = \"dep\"\nversion = \"0.1.0\"\nedition = 2021\n",
    );
    p.write(
        "dep/src/lib.mika",
        r#"
#[config(target_os = "windows")]
func int target_id() { return 17; }
#[config(target_os = "linux")]
func int target_id() { return 13; }
"#,
    );
    p.write(
        ".cargo/config.toml",
        &format!("[build]\ntarget = \"{WIN}\"\n"),
    );
    p.write(
        "dep/.cargo/config.toml",
        &format!("[build]\ntarget = \"{LIN}\"\n"),
    );
    p.build(&["build", "--backend", "rust", "main.mika"], None);
    let generated = p.read("dep/dist/rust/src/lib.rs");
    assert!(
        generated.contains("17") && !generated.contains("13"),
        "{generated}"
    );

    // A previously generated library is still present, but a missing live
    // include must fail rather than silently linking the old library.
    p.write(
        "dep/src/lib.mika",
        r#"
#[config(target_os = "windows")]
import("broken_dependency.mika");
"#,
    );
    let out = p.mikasa(&["build", "--backend", "rust", "main.mika"], None);
    assert!(!out.status.success());
    let message = String::from_utf8_lossy(&out.stderr);
    assert!(message.contains("broken_dependency.mika"), "{message}");
}
