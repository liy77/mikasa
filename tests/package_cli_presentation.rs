//! Exercise the user's package commands with an isolated home, no toolchain or
//! registry network. Redirected streams retain machine-readable plain text.
#![forbid(unsafe_code)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "mikasa-packages-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }

    fn put(&self, path: &str, content: impl AsRef<[u8]>) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    fn cache(&self, key: &str, version: &str) {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        self.put(
            "home/.mikasa/cache/registry.json",
            serde_json::json!({ "entries": { key: { "version": version, "timestamp": timestamp } } }).to_string(),
        );
    }

    fn run(&self, args: &[&str]) -> Output {
        let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env("HOME", self.0.join("home"))
            .env("USERPROFILE", self.0.join("home"))
            .env("PATH", self.0.join("no-tools"))
            .env("CARGO_NET_OFFLINE", "true")
            .env("TERM", "xterm-256color")
            .env("CLICOLOR_FORCE", "1")
            .env_remove("NO_COLOR")
            .args(args)
            .output()
            .unwrap();
        assert!(!out.stdout.contains(&0x1b), "{out:?}");
        assert!(!out.stderr.contains(&0x1b), "{out:?}");
        out
    }

    fn exists(&self, path: impl AsRef<Path>) -> bool {
        self.0.join(path).exists()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(out: Output) -> (String, String) {
    assert!(out.status.success(), "{out:?}");
    (text(&out.stdout), text(&out.stderr))
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

#[test]
fn single_install_distinguishes_cached_unverified_and_invalid_inputs() {
    let project = Project::new();
    project.put("properties.kson", "name = \"fixture\"\n\n$dependencies\n");
    project.cache("garden@*", "2.3.4");

    let (stdout, stderr) = success(project.run(&["install", "garden"]));
    assert!(
        stdout.contains("Added garden => 2.3.4 in properties.kson"),
        "{stdout}"
    );
    assert!(
        stderr.contains("Cached") && stderr.contains("garden 2.3.4"),
        "{stderr}"
    );
    assert!(!stdout.contains("Resolving"));
    assert!(project
        .read("properties.kson")
        .contains("garden = \"2.3.4\""));
    assert!(project
        .read("properties.lock")
        .contains("garden = \"2.3.4\""));

    let (stdout, stderr) = success(project.run(&["install", "garden@^3.0"]));
    assert!(stdout.contains("Updated garden => ^3.0"), "{stdout}");
    assert!(stderr.contains("Could not verify garden@^3.0"), "{stderr}");
    assert!(!stdout.contains("Could not verify"));
    let saved = project.read("properties.kson");
    let lock = project.read("properties.lock");

    for (spec, expected) in [
        (
            "unknown-test-crate",
            "Could not resolve a version for unknown-test-crate",
        ),
        ("garden@", "Invalid version requirement"),
        ("garden@1.0.0@x", "Invalid version requirement"),
        ("garden@1.0.0\"\n", "Invalid version requirement"),
        ("../garden", "Invalid crate name"),
    ] {
        let out = project.run(&["install", spec]);
        assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
        assert!(text(&out.stderr).contains(expected), "{out:?}");
        assert_eq!(project.read("properties.kson"), saved);
        assert_eq!(project.read("properties.lock"), lock);
    }
}

#[test]
fn install_all_lists_real_outcomes_and_remove_stays_within_dependencies() {
    let project = Project::new();
    let manifest = "\
name = \"fixture\"\n
$metadata\n    kept = \"custom metadata\"\n
$dependencies\n    kept = \"1.2\"\n    draft = \"^2\"\n    local = \"path:../local\"\n    lookup = \"*\"\n
$elsewhere\n    kept = \"other setting\"\n";
    project.put("properties.kson", manifest);
    project.put("properties.lock", "$locked\n    kept = \"1.2.3\"\n");
    project.cache("lookup@*", "5.6.7");
    let (stdout, stderr) = success(project.run(&["install"]));
    assert!(
        stdout.contains("1 reused, 1 local/custom, 1 cached, 0 resolved, 1 unverified"),
        "{stdout}"
    );
    for status in [
        "Locked",
        "Local",
        "Cached",
        "Unverified",
        "cargo not on PATH",
    ] {
        assert!(stderr.contains(status), "{stderr}");
    }
    assert_eq!(project.read("properties.kson"), manifest);
    assert!(!project.exists("dist"));
    let lock = project.read("properties.lock");
    for line in [
        "kept = \"1.2.3\"",
        "lookup = \"5.6.7\"",
        "draft = \"^2\"",
        "local = \"path:../local\"",
    ] {
        assert!(lock.contains(line), "{lock}");
    }

    let (list, stderr) = success(project.run(&["list"]));
    assert!(stderr.is_empty(), "{stderr}");
    assert!(list.contains("  kept => 1.2 (locked: 1.2.3)\n"), "{list}");
    assert!(list.contains("  lookup => * (locked: 5.6.7)\n"), "{list}");
    let (stdout, stderr) = success(project.run(&["remove", "kept"]));
    assert!(stdout.contains("Removed kept"), "{stdout}");
    assert!(stderr.is_empty(), "{stderr}");
    let manifest = project.read("properties.kson");
    assert!(manifest.contains("kept = \"custom metadata\""));
    assert!(manifest.contains("kept = \"other setting\""));
    assert!(!manifest.contains("kept = \"1.2\""));
    assert!(!project.read("properties.lock").contains("kept ="));
    let (stdout, stderr) = success(project.run(&["remove", "absent"]));
    assert!(stdout.is_empty());
    assert!(stderr.contains("not found"), "{stderr}");
}

#[test]
fn cache_status_and_clear_keep_plain_output_and_other_files() {
    let project = Project::new();
    project.cache("sample@*", "1.2.3");
    project.put(
        "dist/.cforge_cache.json",
        "{\"compiler_version\":\"sample\",\"entries\":{}}",
    );
    project.put("dist/keep", "untouched");
    let (stdout, stderr) = success(project.run(&["cache", "status"]));
    assert!(stderr.is_empty(), "{stderr}");
    assert!(
        stdout.contains("Registry cache:") && stdout.contains("(1 cached packages)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Transpile cache:") && stdout.contains("(0 cached modules)"),
        "{stdout}"
    );
    let (stdout, stderr) = success(project.run(&["cache", "clean"]));
    assert!(stdout.contains("2 cache file(s) removed"), "{stdout}");
    assert!(stderr.is_empty(), "{stderr}");
    assert_eq!(project.read("dist/keep"), "untouched");
    assert!(!project.exists("dist/.cforge_cache.json"));
    assert!(!project.exists("home/.mikasa/cache/registry.json"));
}
