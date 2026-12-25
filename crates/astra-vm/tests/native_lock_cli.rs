//! Real CLI coverage: direct native inputs, no Rust toolchain at runtime.
#![forbid(unsafe_code)]

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const LINUX: &str = "linux-x86_64";
const WINDOWS: &str = "windows-x86_64";
const LINUX_LOCK: &str = "astra.linux-x86_64.lock";
const WINDOWS_LOCK: &str = "astra.windows-x86_64.lock";
const MAIN: &str = r#"
import { answer } from "../lib/display"
func main() { println(answer()); }
"#;
const LIB: &str = r#"
#[config(target_os = "linux")]
import("linux.mika")
#[config(target_os = "windows")]
import("windows.mika")
#[config(not(backend = "native"))]
import("missing-for-native.mika")
pub func int answer() { return selected(); }
"#;
const LINUX_LIB: &str = r#"
import("../common")
import("../common.mika")
func int selected() { return base() + 2; }
"#;
const WINDOWS_LIB: &str = r#"
import("../common.mika")
func int selected() { return base() + 3; }
"#;

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-native-lock-{}-{}",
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

    fn setup() -> Self {
        let project = Self::new();
        project.put(
            "mikasa.toml",
            "[project]\nentry='src/main.mika'\n[build]\noutput_dir='build out'\n[astra]\nnative_target='linux-x86_64'\n",
        );
        project.put("src/main.mika", MAIN);
        project.put("lib/display.crs", LIB);
        project.put("lib/linux.mika", LINUX_LIB);
        project.put("lib/windows.mika", WINDOWS_LIB);
        project.put("common.mika", "func int base() { return 40; }\n");
        project
    }

    fn put(&self, path: &str, contents: impl AsRef<[u8]>) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn get(&self, path: &str) -> Vec<u8> {
        fs::read(self.0.join(path)).unwrap()
    }

    fn lock(&self, path: &str) -> Value {
        serde_json::from_slice(&self.get(path)).unwrap()
    }

    fn exists(&self, path: &str) -> bool {
        self.0.join(path).exists()
    }

    fn cli(&self, cwd: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(self.0.join(cwd))
            .env("PATH", self.0.join("no-tools"))
            .env_remove("CARGO")
            .env_remove("RUSTC")
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

fn error(output: Output) -> String {
    assert!(!output.status.success(), "{output:?}");
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn independent_checkouts_lock_and_emit_identical_artifacts_for_both_targets() {
    let a = Project::setup();
    let b = Project::setup();
    for (target, lock, platform_file, output, magic) in [
        (
            LINUX,
            LINUX_LOCK,
            "lib/linux.mika",
            "main.native",
            b"\x7fELF".as_slice(),
        ),
        (
            WINDOWS,
            WINDOWS_LOCK,
            "lib/windows.mika",
            "main.exe",
            b"MZ".as_slice(),
        ),
    ] {
        for (project, cwd) in [(&a, "src"), (&b, "lib")] {
            let _ = success(project.cli(cwd, &["lock", "--target", target]));
            let _ =
                success(project.cli(cwd, &["check", "--native", "--locked", "--target", target]));
            assert!(!project.exists(&format!("build out/{output}")));
            let _ = success(project.cli(cwd, &["native", "--locked", "--target", target]));
        }
        let raw = a.get(lock);
        assert_eq!(raw, b.get(lock));
        assert!(!String::from_utf8(raw)
            .unwrap()
            .contains(&a.0.display().to_string()));
        let snapshot = a.lock(lock);
        assert_eq!(snapshot["version"], 1);
        assert_eq!(snapshot["target"], target);
        let inputs = snapshot["inputs"].as_array().unwrap();
        assert_eq!(inputs.len(), 4);
        for (input, name) in inputs.iter().zip([
            "src/main.mika",
            "lib/display.crs",
            platform_file,
            "common.mika",
        ]) {
            assert_eq!(input["path"], name);
            assert_eq!(
                input["sha256"],
                format!("{:x}", Sha256::digest(a.get(name)))
            );
        }
        let output = format!("build out/{output}");
        let artifact = a.get(&output);
        assert!(artifact.starts_with(magic));
        assert_eq!(artifact, b.get(&output));
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        if target == LINUX {
            assert_eq!(
                success(Command::new(a.0.join(output)).output().unwrap()),
                "42\n"
            );
        }
    }
}

#[test]
fn stale_missing_or_invalid_lock_blocks_the_build_before_creating_outputs() {
    let project = Project::setup();
    let args = ["native", "--locked"];
    assert!(error(project.cli(".", &args)).contains(LINUX_LOCK));
    assert!(!project.exists("build out"));

    success(project.cli(".", &["lock"]));
    let original = project.get(LINUX_LOCK);
    project.put("lib/windows.mika", [0xff]);
    success(project.cli(".", &["check", "--native", "--locked"]));
    fs::remove_file(project.0.join("lib/linux.mika")).unwrap();
    let missing_input = error(project.cli(".", &args));
    assert!(
        missing_input.contains("linux.mika") && missing_input.contains("file not found"),
        "{missing_input}"
    );
    assert!(!project.exists("build out"));
    project.put("lib/linux.mika", [0xff]);
    let message = error(project.cli(".", &args));
    assert!(
        message.contains("contents changed") && message.contains("lib/linux.mika"),
        "{message}"
    );
    assert!(!project.exists("build out"));

    assert!(error(project.cli(".", &["lock", "--update"])).contains("UTF-8"));
    assert_eq!(original, project.get(LINUX_LOCK));
    project.put("lib/linux.mika", LINUX_LIB.replace("+ 2", "+ 4"));
    assert!(error(project.cli(".", &["lock"])).contains("already exists"));
    assert_eq!(original, project.get(LINUX_LOCK));
    success(project.cli(".", &["lock", "--update"]));
    assert_ne!(original, project.get(LINUX_LOCK));
    success(project.cli(".", &["native", "--locked"]));

    let diff = error(project.cli(
        ".",
        &[
            "build",
            "--native",
            "--target",
            WINDOWS,
            "--locked",
            "--lockfile",
            LINUX_LOCK,
        ],
    ));
    assert!(
        diff.contains("target mismatch") && diff.contains(LINUX) && diff.contains(WINDOWS),
        "{diff}"
    );
    assert!(!project.exists("build out/main.exe"));

    let mut unknown = project.lock(LINUX_LOCK);
    unknown["version"] = 9.into();
    project.put(LINUX_LOCK, serde_json::to_vec(&unknown).unwrap());
    assert!(error(project.cli(".", &["check", "--native", "--locked"]))
        .contains("unsupported format version 9"));
    project.put(LINUX_LOCK, "unrelated file");
    assert!(error(project.cli(".", &["lock", "--update"])).contains(LINUX_LOCK));
    assert_eq!(project.get(LINUX_LOCK), b"unrelated file");
    success(project.cli(".", &["native", "-o", "unlocked.elf"]));
    assert!(project.get("unlocked.elf").starts_with(b"\x7fELF"));
    assert_eq!(project.get(LINUX_LOCK), b"unrelated file");
}

#[test]
fn file_precedence_and_unexpected_entries_cannot_reuse_a_lock() {
    let project = Project::setup();
    success(project.cli("src", &["lock", "-o", "../custom lock.json"]));
    let check = [
        "check",
        "--native",
        "--locked",
        "--lockfile",
        "../custom lock.json",
    ];
    success(project.cli("src", &check));

    // Existing .crs and its hash have not changed; a new .mika changes resolution.
    project.put("lib/display.mika", LIB);
    let message = error(project.cli("src", &check));
    assert!(
        message.contains("expected \"lib/display.crs\", resolved \"lib/display.mika\""),
        "{message}"
    );
    fs::remove_file(project.0.join("lib/display.mika")).unwrap();

    let mut data = project.lock("custom lock.json");
    data["inputs"].as_array_mut().unwrap().pop();
    project.put("custom lock.json", serde_json::to_vec(&data).unwrap());
    assert!(error(project.cli("src", &check)).contains("unexpected input \"common.mika\""));

    success(project.cli("src", &["lock", "--update", "-o", "../custom lock.json"]));
    let mut data = project.lock("custom lock.json");
    let extra = data["inputs"][3].clone();
    data["inputs"].as_array_mut().unwrap().push(extra);
    project.put("custom lock.json", serde_json::to_vec(&data).unwrap());
    assert!(error(project.cli("src", &check)).contains("no longer resolves \"common.mika\""));
    assert!(!project.exists("build out"));
}

#[test]
fn standalone_projects_and_flag_restrictions_need_no_config_or_cargo() {
    let project = Project::new();
    project.put("app/main.mika", "func main() { println(42); }");
    success(project.cli(".", &["lock", "app/main.mika", "--target", LINUX]));
    assert!(project.exists(&format!("app/{LINUX_LOCK}")));
    assert!(!project.exists(LINUX_LOCK));
    assert!(error(project.cli(".", &["build", "app/main.mika", "--locked"])).contains("--native"));
    assert!(error(project.cli(".", &["check", "app/main.mika", "--locked"])).contains("--native"));
    assert!(
        error(project.cli(".", &["native", "app/main.mika", "--lockfile", LINUX_LOCK]))
            .contains("--locked")
    );
    success(project.cli(
        ".",
        &[
            "build",
            "app/main.mika",
            "--native",
            "--locked",
            "--target",
            LINUX,
        ],
    ));
    assert!(project.get("app/main.native").starts_with(b"\x7fELF"));
    assert!(!project.exists("app/main.ast"));

    project.put("app/main.mika", "import * from legacy\nfunc main() {}");
    project.put("app/legacy.rs", [0xff]);
    let message = error(project.cli(
        ".",
        &["lock", "app/main.mika", "--target", LINUX, "-o", "new.lock"],
    ));
    assert!(
        message.contains("native Rust adapters cannot be captured by frozen source artifacts"),
        "{message}"
    );
    assert!(!project.exists("new.lock"));
}

#[cfg(unix)]
#[test]
fn a_symlink_cannot_hide_an_external_or_changed_source() {
    use std::os::unix::fs::symlink;
    let project = Project::new();
    let outside = Project::new();
    let source = "pub func int answer() { return 42; }";
    outside.put("outside.mika", source);
    project.put(
        "main.mika",
        "import(\"alias.mika\")\nfunc main() { println(answer()); }",
    );
    let link = project.0.join("alias.mika");
    symlink(outside.0.join("outside.mika"), &link).unwrap();
    let message = error(project.cli(".", &["lock", "--target", LINUX]));
    assert!(message.contains("outside project root"), "{message}");
    assert!(!project.exists(LINUX_LOCK));
    fs::remove_file(&link).unwrap();

    project.put("inside.mika", source);
    project.put("identical.mika", source);
    symlink("inside.mika", &link).unwrap();
    success(project.cli(".", &["lock", "--target", LINUX]));
    fs::remove_file(&link).unwrap();
    symlink("identical.mika", &link).unwrap();
    let message = error(project.cli(".", &["native", "--locked", "--target", LINUX]));
    assert!(
        message.contains("expected \"inside.mika\", resolved \"identical.mika\""),
        "{message}"
    );
    assert!(!project.exists("main.native"));

    fs::rename(project.0.join(LINUX_LOCK), project.0.join("genuine.lock")).unwrap();
    symlink("genuine.lock", project.0.join(LINUX_LOCK)).unwrap();
    let message = error(project.cli(".", &["native", "--locked", "--target", LINUX]));
    assert!(message.contains("regular lockfile"), "{message}");
}
