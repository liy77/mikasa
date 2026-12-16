//! Exercise the real Mikasa CLI with and without the Rust toolchain.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const PROPS: &str = "name = 'project_cli_test'\nversion = '0.1.0'\nedition = 2021\n";
const ARGS: &str = r#"
import { args } from mika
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

    let err = failure(f.command(".", false, &["build"]));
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
        stdout(f.command("nested", false, &["run", "--", "--first", "two words"])),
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
    let build = f.command("nested", true, &["build"]);
    stdout(build);
    assert!(f.0.join("custom output/rust/src/main.rs").is_file());

    let run = stdout(f.command(
        "nested",
        true,
        &["run", "--debug", "--", "--one", "two words"],
    ));
    assert!(run.ends_with("--one\ntwo words\n"), "{run}");
    assert!(f.0.join("cargo-target/debug").is_dir());
    assert!(!f.0.join("cargo-target/release").exists());
    let release = stdout(f.command("nested", true, &["run", "--", "release", "selected"]));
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
    stdout(f.command("nested", true, &["build"]));
    assert!(f.0.join("configured out/rust/Cargo.toml").is_file());
    assert!(!f.0.join("dist").exists());
    stdout(f.command("nested", true, &["build", "..", "--output", "explicit out"]));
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
        let error = failure(f.command(".", true, &["build", "--clean"]));
        assert!(error.contains("refusing to clean"), "{error}");
        assert!(f.get("main.mika").contains("println"));
        assert_eq!(f.get("unrelated/note.txt"), "do not delete");
    }
    f.put(
        "mikasa.toml",
        "[project]\nentry='main.mika'\n[build]\noutput_dir='generated'\n",
    );
    stdout(f.command(".", true, &["build"]));
    assert!(f.0.join("generated/.mikasa-build-output").is_file());
    let output = stdout(f.command(".", true, &["build", "--clean"]));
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
    let error = failure(f.command(".", true, &["build", "--clean"]));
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
