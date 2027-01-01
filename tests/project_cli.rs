//! Exercise the real Mikasa CLI with and without the Rust toolchain.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const PROPS: &str = "name = 'project_cli_test'\nversion = '0.1.0'\nedition = 2021\n";
const ARGS: &str = r#"
import { args } from @std
func main() {
    argv = args()
    println(argv[0])
    println(argv[1])
}
"#;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "mikasa-project-cli-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("{error}"),
            }
        }
    }

    fn put(&self, path: &str, source: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }

    fn get(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    fn command(&self, cwd: &str, rust: bool, args: &[&str]) -> Output {
        self.command_with_target(cwd, rust, args, None)
    }

    fn command_with_target(
        &self,
        cwd: &str,
        rust: bool,
        args: &[&str],
        inherited_target: Option<&str>,
    ) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
        cmd.current_dir(self.0.join(cwd))
            .env_remove("CFORGE_TARGET")
            .env_remove("CFORGE_RELEASE")
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_NET_OFFLINE", "true")
            .env("CARGO_TARGET_DIR", self.0.join("cargo-target"))
            .args(args);
        if !rust {
            cmd.env("PATH", self.0.join("no-tools"));
        }
        if let Some(target) = inherited_target {
            cmd.env("CFORGE_TARGET", target);
        }
        cmd.output().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(result: Output) -> String {
    assert!(
        result.status.success(),
        "{result:?}\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

fn failure(result: Output) -> String {
    assert!(!result.status.success(), "unexpected success: {result:?}");
    String::from_utf8(result.stderr).unwrap()
}

#[test]
fn help_doctor_and_config_init_do_not_require_or_install_tools() {
    let f = Fixture::new();
    f.put("properties.kson", PROPS);
    f.put("nested/keep", "keep");
    let help = stdout(f.command("nested", false, &[]));
    assert!(help.contains("doctor") && help.contains("config"), "{help}");
    let doctor = stdout(f.command("nested", false, &["doctor"]));
    assert!(
        doctor.contains("cargo: not available") && doctor.contains("Astra VM: built in"),
        "{doctor}"
    );
    assert!(!f.0.join("mikasa.toml").exists());
    assert!(!f.0.join("dist").exists());

    let created = stdout(f.command("nested", false, &["config", "init"]));
    assert!(created.contains("Created") && created.contains("mikasa.toml"));
    let original = f.get("mikasa.toml");
    assert!(original.contains("[project]") && original.contains("[astra]"));
    assert!(!f.0.join("nested/mikasa.toml").exists());
    failure(f.command("nested", false, &["config", "init"]));
    assert_eq!(f.get("mikasa.toml"), original);
    let view = stdout(f.command("nested", false, &["config"]));
    assert!(
        view.contains("Config:") && view.contains("Rust target: host"),
        "{view}"
    );

    let err = failure(f.command(".", false, &["build", "--backend", "rust"]));
    assert!(err.contains("Cargo is required"), "{err}");
}

#[test]
fn args_reach_vm_without_cargo_with_default_entry_and_explicit_file() {
    let f = Fixture::new();
    f.put(
        "mikasa.toml",
        "[project]\nentry='src/file.mika'\n[build]\noutput_dir='vm out'\n",
    );
    f.put("src/file.mika", ARGS);
    f.put("nested/other.mika", ARGS);
    assert_eq!(
        stdout(f.command(
            "nested",
            false,
            &["run", "--backend", "vm", "--", "--first", "two words"]
        )),
        "--first\ntwo words\n"
    );
    assert_eq!(
        stdout(f.command(
            "nested",
            false,
            &["vm", "run", "other.mika", "--", "one", "--two"]
        )),
        "one\n--two\n"
    );

    stdout(f.command("nested", false, &["vm", "build"]));
    assert!(fs::read(f.0.join("vm out/file.ast"))
        .unwrap()
        .starts_with(b"ASTRABC"));
    assert_eq!(
        stdout(f.command(".", true, &["run", "vm out/file.ast", "--", "--one", "two"])),
        "--one\ntwo\n"
    );
}

#[test]
fn missing_cargo_never_executes_targeted_rust_source_with_the_vm() {
    let f = Fixture::new();
    f.put("main.mika", "func main() { println(117171); }");
    let normal = f.command(".", false, &["run"]);
    assert!(!String::from_utf8_lossy(&normal.stderr).contains("running with the Astra VM"));
    if cfg!(any(
        all(target_arch = "x86_64", any(windows, target_os = "linux")),
        all(target_arch = "aarch64", target_os = "macos")
    )) {
        assert_eq!(stdout(normal), "117171\n");
    } else {
        assert!(failure(normal).contains("no native backend"));
    }

    let refuse = |result: Output| {
        assert!(!result.status.success(), "unexpected execution: {result:?}");
        assert!(
            result.stdout.is_empty(),
            "unexpected guest output: {result:?}"
        );
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(error.contains("requires Cargo"), "{error}");
        assert!(!error.contains("running with the Astra VM"), "{error}");
        assert!(!f.0.join("dist").exists());
    };

    refuse(f.command(".", false, &["run", "--target", "x86_64-unknown-linux-gnu"]));
    refuse(f.command_with_target(".", false, &["run"], Some("x86_64-unknown-linux-gnu")));
    f.put(
        "mikasa.toml",
        "[build]\ntarget='x86_64-unknown-linux-gnu'\n",
    );
    refuse(f.command(".", false, &["run"]));

    // Selecting the interpreter explicitly remains valid with a Rust target configured.
    assert_eq!(stdout(f.command(".", false, &["vm", "run"])), "117171\n");
}

#[test]
fn cargo_run_uses_project_defaults_and_explicit_paths_win() {
    let f = Fixture::new();
    f.put("properties.kson", PROPS);
    f.put(
        "mikasa.toml",
        "[project]\nentry='src/file.mika'\n[build]\noutput_dir='custom output'\nrelease=true\n",
    );
    f.put("src/file.mika", ARGS);
    f.put(
        "nested/alternative.mika",
        r#"func main() { println("explicit"); }"#,
    );
    let build = f.command("nested", true, &["build", "--backend", "rust"]);
    stdout(build);
    assert!(f.0.join("custom output/rust/src/main.rs").is_file());

    let run = stdout(f.command(
        "nested",
        true,
        &[
            "run",
            "--backend",
            "rust",
            "--debug",
            "--",
            "--one",
            "two words",
        ],
    ));
    assert!(run.ends_with("--one\ntwo words\n"), "{run}");
    assert!(f.0.join("cargo-target/debug").is_dir());
    assert!(!f.0.join("cargo-target/release").exists());
    let release = stdout(f.command(
        "nested",
        true,
        &["run", "--backend", "rust", "--", "release", "selected"],
    ));
    assert!(release.ends_with("release\nselected\n"), "{release}");
    assert!(f.0.join("cargo-target/release").is_dir());

    let legacy = f.command(
        "nested",
        true,
        &["-c", "-i", "alternative.mika", "-o", "relative"],
    );
    stdout(legacy);
    assert!(f
        .get("nested/relative/rust/src/main.rs")
        .contains("explicit"));
    assert!(!f.0.join("relative").exists());
}

#[test]
fn check_uses_default_entry_and_explicit_target() {
    let f = Fixture::new();
    f.put(
        "mikasa.toml",
        "[project]\nentry='src/chosen.mika'\n[build]\ntarget='linux'\n",
    );
    f.put(
        "src/chosen.mika",
        r#"
#[config(windows)]
import("missing_when_windows.mika");
func main() { println(42); }
"#,
    );
    f.put("nested/explicit.mika", "func main() { println(7); }");
    let ok = stdout(f.command("nested", false, &["check"]));
    assert!(ok.contains("1 file(s)"), "{ok}");
    let error = failure(f.command("nested", false, &["check", "--target", "windows"]));
    assert!(error.contains("missing_when_windows.mika"), "{error}");
    stdout(f.command(
        "nested",
        false,
        &["check", "--target", "windows", "explicit.mika"],
    ));
}

#[test]
fn vm_native_lock_uses_the_same_project_defaults_and_never_needs_cargo() {
    let f = Fixture::new();
    f.put(
        "mikasa.toml",
        "[project]\nentry='src/app.mika'\n[build]\noutput_dir='native dist'\n[astra]\nnative_target='linux-x86_64'\n",
    );
    f.put(
        "src/app.mika",
        "import(\"lib.mika\")\nfunc main() { println(answer()); }",
    );
    f.put("src/lib.mika", "func int answer() { return 42; }");
    let lock = "astra.linux-x86_64.lock";

    let missing = failure(f.command("src", false, &["vm", "build", "--native", "--locked"]));
    assert!(missing.contains(lock), "{missing}");
    assert!(!f.0.join("native dist").exists());

    stdout(f.command("src", false, &["vm", "lock"]));
    assert!(f.get(lock).contains("\"path\": \"src/lib.mika\""));
    assert!(!f.0.join("native dist").exists());

    f.put("src/lib.mika", "func int answer() { return 23; }");
    let changed = failure(f.command("src", false, &["vm", "build", "--native", "--locked"]));
    assert!(
        changed.contains("contents changed") && changed.contains("src/lib.mika"),
        "{changed}"
    );
    assert!(!f.0.join("native dist").exists());
    stdout(f.command("src", false, &["vm", "lock", "--update"]));
    let over = failure(f.command(
        "src",
        false,
        &["vm", "build", "--native", "--locked", "--max-bytes", "1"],
    ));
    assert!(over.contains("1-byte limit"), "{over}");
    assert!(!f.0.join("native dist").exists());
    stdout(f.command("src", false, &["vm", "build", "--native", "--locked"]));
    assert!(fs::read(f.0.join("native dist/app.native"))
        .unwrap()
        .starts_with(b"\x7fELF"));

    stdout(f.command("src", false, &["vm", "lock", "-o", "named.lock"]));
    assert_eq!(f.get("src/named.lock"), f.get(lock));
    stdout(f.command(
        "src",
        false,
        &[
            "vm",
            "build",
            "--native",
            "--locked",
            "--lockfile",
            "named.lock",
            "-o",
            "app",
        ],
    ));
    assert_eq!(
        fs::read(f.0.join("src/app")).unwrap(),
        fs::read(f.0.join("native dist/app.native")).unwrap()
    );
}

#[test]
fn fast_check_reads_cargo_settings_from_configured_output_and_never_writes() {
    let f = Fixture::new();
    f.put(
        "mikasa.toml",
        "[project]\nentry='main.mika'\n[build]\noutput_dir='generated'\n",
    );
    f.put(
        "main.mika",
        r#"
#[config(windows)]
import("windows_only_missing.mika");
func main() { println(42); }
"#,
    );
    f.put(
        "generated/rust/.cargo/config.toml",
        "[build]\ntarget='x86_64-pc-windows-msvc'\n",
    );
    let error = failure(f.command(".", false, &["check"]));
    assert!(error.contains("windows_only_missing.mika"), "{error}");
    stdout(f.command(".", false, &["check", "--target", "linux"]));
    assert!(!f.0.join("dist").exists());
    assert!(!f.0.join("generated/rust/src").exists());
}

#[test]
fn build_directory_packages_respect_explicit_and_configured_output() {
    let f = Fixture::new();
    f.put("properties.kson", PROPS);
    f.put("mikasa.toml", "[build]\noutput_dir='configured out'\n");
    f.put("src/lib.mika", "func int answer() { return 42; }");
    f.put("nested/keep", "keep");
    stdout(f.command("nested", true, &["build", "--backend", "rust"]));
    assert!(f.0.join("configured out/rust/Cargo.toml").is_file());
    assert!(!f.0.join("dist").exists());
    stdout(f.command(
        "nested",
        true,
        &[
            "build",
            "--backend",
            "rust",
            "..",
            "--output",
            "explicit out",
        ],
    ));
    assert!(f.0.join("nested/explicit out/rust/Cargo.toml").is_file());
}

#[test]
fn clean_rejects_configured_ancestors_and_unowned_directories() {
    let f = Fixture::new();
    f.put("properties.kson", PROPS);
    f.put("main.mika", "func main() { println(42); }");
    f.put("unrelated/note.txt", "do not delete");
    for dir in [".", "unrelated"] {
        f.put(
            "mikasa.toml",
            &format!("[project]\nentry='main.mika'\n[build]\noutput_dir='{dir}'\n"),
        );
        let error = failure(f.command(".", true, &["build", "--backend", "rust", "--clean"]));
        assert!(error.contains("refusing to clean"), "{error}");
        assert!(f.get("main.mika").contains("println"));
        assert_eq!(f.get("unrelated/note.txt"), "do not delete");
    }
    f.put(
        "mikasa.toml",
        "[project]\nentry='main.mika'\n[build]\noutput_dir='generated'\n",
    );
    stdout(f.command(".", true, &["build", "--backend", "rust"]));
    assert!(f.0.join("generated/.mikasa-build-output").is_file());
    let output = stdout(f.command(".", true, &["build", "--backend", "rust", "--clean"]));
    assert!(output.contains("Cleaned output directory"), "{output}");
    assert!(f.0.join("generated/rust/src/main.rs").is_file());
    assert_eq!(f.get("unrelated/note.txt"), "do not delete");
}

#[cfg(unix)]
#[test]
fn clean_never_follows_configured_output_symlinks() {
    let f = Fixture::new();
    f.put("properties.kson", PROPS);
    f.put("main.mika", "func main() { println(42); }");
    f.put("unrelated/note.txt", "safe");
    std::os::unix::fs::symlink(f.0.join("unrelated"), f.0.join("linked-output")).unwrap();
    f.put(
        "mikasa.toml",
        "[project]\nentry='main.mika'\n[build]\noutput_dir='linked-output'\n",
    );
    let error = failure(f.command(".", true, &["build", "--backend", "rust", "--clean"]));
    assert!(error.contains("refusing to clean a symlink"), "{error}");
    assert_eq!(f.get("unrelated/note.txt"), "safe");
}

#[test]
fn top_level_help_sends_users_to_subcommands_not_legacy_flags() {
    let f = Fixture::new();
    let help = stdout(f.command(".", false, &["--help"]));
    assert!(help.contains("mikasa config init"), "{help}");
    assert!(help.contains("Legacy -c -i FILE"), "{help}");
    assert!(!help.contains("--compile"), "{help}");
    assert!(!help.contains("--output"), "{help}");
    let build = stdout(f.command(".", false, &["build", "--help"]));
    assert!(
        build.contains("--output") && build.contains("--target"),
        "{build}"
    );
}
