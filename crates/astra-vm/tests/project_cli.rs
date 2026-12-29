//! End-to-end coverage for optional entry paths and shared mikasa.toml defaults.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-cli-project-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }

    fn put(&self, file: &str, text: &str) {
        let path = self.0.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn cli(&self, args: &[&str]) -> Output {
        self.cli_at(".", args)
    }

    fn cli_at(&self, dir: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(self.0.join(dir))
            .env("PATH", self.0.join("no-tools"))
            .args(args)
            .output()
            .unwrap()
    }

    fn bytes(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(out: Output) -> String {
    assert!(
        out.status.success(),
        "status={} stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

fn stderr(out: Output) -> String {
    assert!(!out.status.success(), "unexpected success: {out:?}");
    String::from_utf8(out.stderr).unwrap().replace("\r\n", "\n")
}

#[test]
fn no_config_uses_main_and_preserves_explicit_artifact_run() {
    let f = Fixture::new();
    f.put("main.mika", "func main() { println(42) }\n");
    assert_eq!(stdout(f.cli(&["run"])), "42\n");
    stdout(f.cli(&["build"]));
    assert!(f.bytes("main.ast").starts_with(b"ASTRABC"));
    fs::remove_file(f.0.join("main.mika")).unwrap();
    assert_eq!(stdout(f.cli(&["run", "main.ast"])), "42\n");
    let error = stderr(f.cli(&["run"]));
    assert!(
        error.contains("pass FILE") && error.contains("main.mika"),
        "{error}"
    );
}

#[test]
fn run_forwards_args_with_a_project_entry_or_an_explicit_file() {
    let f = Fixture::new();
    f.put("mikasa.toml", "[project]\nentry='src/script.mika'\n");
    f.put(
        "src/script.mika",
        r#"
import { args } from @std
func main() {
    argv = args()
    println(argv[0])
    println(argv[1])
}
"#,
    );
    f.put("nested/deep/keep", "");
    assert_eq!(
        stdout(f.cli_at("nested/deep", &["run", "--", "--first", "second"])),
        "--first\nsecond\n"
    );
    assert_eq!(
        stdout(f.cli(&["run", "src/script.mika", "first", "--second"])),
        "first\n--second\n"
    );
    assert_eq!(
        stdout(f.cli(&["run", "src/script.mika", "--", "--first", "second"])),
        "--first\nsecond\n"
    );
}

#[test]
fn configured_outputs_and_native_target_are_defaults_not_modes() {
    let f = Fixture::new();
    f.put(
        "mikasa.toml",
        "[project]\nentry='src/start.mika'\n[build]\noutput_dir='my builds'\n\
         [astra]\nnative_target='windows-x86_64'\nwatch_interval_ms=50\n",
    );
    f.put("src/start.mika", "func main() { println(42) }\n");
    f.put("nested/keep", "");
    stdout(f.cli_at("nested", &["build"]));
    assert!(f.bytes("my builds/start.ast").starts_with(b"ASTRABC"));
    assert!(!f.0.join("my builds/start.exe").exists());

    stdout(f.cli_at("nested", &["native"]));
    assert!(f.bytes("my builds/start.exe").starts_with(b"MZ"));
    stdout(f.cli_at(
        "nested",
        &["native", "--target", "linux-x86_64", "-o", "choose.elf"],
    ));
    assert!(f.bytes("nested/choose.elf").starts_with(b"\x7fELF"));
    assert!(!f.0.join("my builds/start.native").exists());

    stdout(f.cli_at("nested", &["build", "-o", "choose.ast"]));
    assert!(f.bytes("nested/choose.ast").starts_with(b"ASTRABC"));
    assert_eq!(stdout(f.cli(&["run", "my builds/start.ast"])), "42\n");
    assert!(stderr(f.cli(&["build", "--target", "linux-x86_64"])).contains("--native"));
}

#[test]
fn native_check_and_watch_use_configured_target_but_accept_overrides() {
    let f = Fixture::new();
    f.put(
        "mikasa.toml",
        "[project]\nentry='src/start.mika'\n[astra]\nnative_target='windows-x86_64'\nwatch_interval_ms=65\n",
    );
    f.put(
        "src/start.mika",
        r#"
#[config(target_os="windows")]
func int wrong() { return false }
func main() { println(42) }
"#,
    );
    assert!(!stderr(f.cli(&["check", "--native"])).is_empty());
    assert!(!stderr(f.cli(&["watch", "--once"])).is_empty());
    stdout(f.cli(&["check", "--native", "--target", "linux-x86_64"]));
    stdout(f.cli(&[
        "watch",
        "--once",
        "--target",
        "linux-x86_64",
        "--interval-ms",
        "25",
    ]));
    assert!(!f.0.join("src/start.native").exists());
    assert!(!f.0.join("src/start.exe").exists());
}

#[test]
fn test_default_entry_keeps_clock_and_fixtures() {
    let f = Fixture::new();
    f.put("mikasa.toml", "[project]\nentry='suite/tests.mika'\n");
    f.put("seed.txt", "payload");
    f.put(
        "suite/tests.mika",
        r#"
import { read } from @fs
import { now_ms } from @time
func main() {
    println(read("virtual.txt"))
    println(now_ms())
}
"#,
    );
    assert_eq!(
        stdout(f.cli(&["test", "--time-ms", "17", "--file", "virtual.txt=seed.txt",])),
        "payload\n17\n"
    );
    assert!(!f.0.join("virtual.txt").exists());
}

#[test]
fn explicit_file_overrides_entry_and_uses_its_own_project_config() {
    let f = Fixture::new();
    f.put("here/mikasa.toml", "[project]\nentry='unavailable.mika'\n");
    f.put(
        "there/mikasa.toml",
        "[project]\nentry='unavailable.mika'\n[build]\noutput_dir='out'\n",
    );
    f.put("there/call.mika", "func main() { println(23) }\n");
    assert!(stderr(f.cli_at("here", &["run"])).contains("configured entry"));
    assert_eq!(
        stdout(f.cli_at("here", &["run", "../there/call.mika"])),
        "23\n"
    );
    stdout(f.cli_at("here", &["build", "../there/call.mika"]));
    assert!(f.bytes("there/out/call.ast").starts_with(b"ASTRABC"));
    assert!(!f.0.join("here/out").exists());
}

#[test]
fn targets_lists_formats_without_loading_project_config() {
    let f = Fixture::new();
    f.put("mikasa.toml", "intentionally invalid");
    let list = stdout(f.cli(&["targets"]));
    assert!(
        list.contains("linux-x86_64") && list.contains("ELF"),
        "{list}"
    );
    assert!(
        list.contains("windows-x86_64") && list.contains("PE"),
        "{list}"
    );
    assert!(list.contains(".ast"), "{list}");
}

#[test]
fn explicit_vm_artifact_does_not_require_valid_project_defaults() {
    let f = Fixture::new();
    f.put("main.mika", "func main() { println(42) }\n");
    stdout(f.cli(&["build"]));
    f.put("mikasa.toml", "intentionally invalid");
    assert_eq!(stdout(f.cli(&["run", "main.ast"])), "42\n");
    assert_eq!(stdout(f.cli(&["test", "main.ast"])), "42\n");
    assert!(stderr(f.cli(&["run"])).contains("mikasa.toml"));
}
