//! Real Cargo download against a deterministic local replacement registry.
//! The packaged crate has a failing build.rs: a download must never run it.
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};
const NAME: &str = "mikasa-fetch-fixture";
const ARCHIVE: &[u8] = include_bytes!("fixtures/cargo-fetch/mikasa-fetch-fixture-0.1.0.crate");
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mikasa-cargo-fetch-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let this = Self(path);
        let registry = this.0.join("registry");
        let index = registry.join("index/mi/ka");
        fs::create_dir_all(&index).unwrap();
        fs::write(registry.join(format!("{NAME}-0.1.0.crate")), ARCHIVE).unwrap();
        let sha = format!("{:x}", Sha256::digest(ARCHIVE));
        fs::write(index.join(NAME),format!("{{\"name\":\"{NAME}\",\"vers\":\"0.1.0\",\"deps\":[],\"cksum\":\"{sha}\",\"features\":{{}},\"yanked\":false}}\n")).unwrap();
        let home = this.0.join("cargo-home");
        fs::create_dir(&home).unwrap();
        let config=format!("[source.crates-io]\nreplace-with = \"fixture\"\n[source.fixture]\nlocal-registry = {:?}\n",registry.to_string_lossy().replace('\\',"/"));
        fs::write(home.join("config.toml"), config).unwrap();
        for project in ["one", "two"] {
            let root = this.0.join(project);
            fs::create_dir(&root).unwrap();
            fs::write(
                root.join("properties.kson"),
                "name = \"cargo_fetch_test\"\nversion = \"0.1.0\"\n$dependencies\n",
            )
            .unwrap();
            fs::create_dir(root.join(".cargo")).unwrap();
            // If Cargo honors project-local configuration the fetch must fail.
            fs::write(
                root.join(".cargo/config.toml"),
                "INVALID PROJECT LOCAL CONFIG",
            )
            .unwrap();
        }
        this
    }
    fn run(&self, project: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(self.0.join(project))
            .env("CARGO_HOME", self.0.join("cargo-home"))
            .env("CARGO_NET_OFFLINE", "true")
            .env_remove("CARGO_TARGET_DIR")
            .args(args)
            .output()
            .unwrap()
    }
    fn read(&self, project: &str, path: &str) -> Vec<u8> {
        fs::read(self.0.join(project).join(path)).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn ok(out: Output) -> String {
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
fn extracted(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Ok(registries) = fs::read_dir(root.join("registry/src")) {
        for entry in registries.flatten() {
            let path = entry.path().join(format!("{NAME}-0.1.0"));
            if path.is_dir() {
                found.push(path);
            }
        }
    }
    found
}
fn bytes(path: &Path) -> u64 {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => m.len(),
        Ok(m) if m.is_dir() => fs::read_dir(path)
            .unwrap()
            .flatten()
            .map(|entry| bytes(&entry.path()))
            .sum(),
        _ => 0,
    }
}

#[test]
fn actual_download_uses_single_shared_cache_and_lock_without_build() {
    let f = Fixture::new();
    let home = f.0.join("cargo-home");
    assert!(extracted(&home).is_empty());
    let initial = bytes(&home);
    let start = Instant::now();
    let cold = ok(f.run(
        "one",
        &[
            "cargo",
            "fetch",
            "@cargo/mikasa-fetch-fixture@0.1.0",
            "--offline",
        ],
    ));
    let cold_ms = start.elapsed();
    assert!(cold.contains("@cargo/mikasa-fetch-fixture 0.1.0"));
    let after_cold = bytes(&home);
    assert_eq!(extracted(&home).len(), 1);
    let lock = f.read("one", ".mikasa/cargo/Cargo.lock");
    let direct_lock = f.read("one", "properties.lock");
    let manifest = f.read("one", ".mikasa/cargo/Cargo.toml");
    assert!(String::from_utf8_lossy(&lock).contains("checksum"));
    assert!(String::from_utf8_lossy(&manifest).contains("mikasa-fetch-fixture = \"=0.1.0\""));
    assert!(String::from_utf8_lossy(&direct_lock).contains("mikasa-fetch-fixture = \"0.1.0\""));
    let start = Instant::now();
    ok(f.run("one", &["cargo", "fetch", "--offline"]));
    let warm_ms = start.elapsed();
    assert_eq!(lock, f.read("one", ".mikasa/cargo/Cargo.lock"));
    assert_eq!(manifest, f.read("one", ".mikasa/cargo/Cargo.toml"));
    let after_warm = bytes(&home);
    let start = Instant::now();
    ok(f.run(
        "two",
        &["install", "@cargo/mikasa-fetch-fixture@^0.1", "--offline"],
    ));
    let other_ms = start.elapsed();
    assert_eq!(extracted(&home).len(), 1, "registry sources duplicated");
    let after_other = bytes(&home);
    for project in ["one", "two"] {
        assert!(!f.0.join(project).join("dist").exists());
        assert!(!f.0.join(project).join(".mikasa/cargo/target").exists());
        assert!(!f
            .0
            .join(project)
            .join(".mikasa/cargo/fetch-only.rs")
            .exists());
        assert!(!f.0.join(project).join(".mikasa/cargo/fetch.lock").exists());
    }
    println!("local registry cold={cold_ms:?}, same-project warm={warm_ms:?}, second-project warm={other_ms:?}; Cargo home bytes before={initial}, cold={after_cold}, warm={after_warm}, other={after_other}; extracted copies=1");
}

#[test]
fn failure_rolls_back_metadata_and_never_claims_missing_package() {
    let f = Fixture::new();
    ok(f.run(
        "one",
        &[
            "cargo",
            "fetch",
            "@cargo/mikasa-fetch-fixture@0.1.0",
            "--offline",
        ],
    ));
    let paths = [
        "properties.kson",
        "properties.lock",
        ".mikasa/cargo/Cargo.toml",
        ".mikasa/cargo/Cargo.lock",
    ];
    let before: Vec<_> = paths.iter().map(|p| f.read("one", p)).collect();
    let out = f.run(
        "one",
        &[
            "cargo",
            "fetch",
            "@cargo/missing-package@9.9.9",
            "--offline",
        ],
    );
    assert!(!out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("cargo fetch failed"),
        "{out:?}"
    );
    for (path, bytes) in paths.iter().zip(before) {
        assert_eq!(f.read("one", path), bytes, "changed {path}");
    }
    let out = f.run("two", &["cargo", "fetch", "@cargo/../outside", "--offline"]);
    assert!(!out.status.success());
    assert!(!f.0.join("two/.mikasa").exists());
}

#[test]
fn remove_updates_project_graph_but_retains_shared_registry_source() {
    let f = Fixture::new();
    ok(f.run(
        "one",
        &["cargo", "fetch", "@cargo/mikasa-fetch-fixture", "--offline"],
    ));
    ok(f.run(
        "two",
        &["cargo", "fetch", "@cargo/mikasa-fetch-fixture", "--offline"],
    ));
    ok(f.run("one", &["cargo", "remove", "@cargo/mikasa-fetch-fixture"]));
    for path in [
        "properties.kson",
        "properties.lock",
        ".mikasa/cargo/Cargo.toml",
        ".mikasa/cargo/Cargo.lock",
    ] {
        assert!(
            !String::from_utf8_lossy(&f.read("one", path)).contains("mikasa-fetch-fixture"),
            "{path}"
        );
    }
    assert_eq!(extracted(&f.0.join("cargo-home")).len(), 1);
    ok(f.run("two", &["cargo", "fetch", "--offline"]));
}

#[test]
fn kson_prepare_downloads_declared_graph_without_rewriting_properties_or_implicit_fetch() {
    let f = Fixture::new();
    let root = f.0.join("one");
    let config = "name = \"configured\"\nversion = \"0.1.0\"\n$cargo\n    mikasa-fetch-fixture = \"0.1.0\"\n$runtime\n    backend = \"vm\"\n    entry = \"main.mika\"\n";
    fs::write(root.join("properties.kson"), config).unwrap();
    fs::write(root.join("main.mika"), "func main() { println(42) }").unwrap();
    let shown = ok(f.run("one", &["config"]));
    assert!(shown.contains("vm"), "{shown}");
    assert_eq!(ok(f.run("one", &["run"])).trim(), "42");
    assert!(!root.join(".mikasa").exists(), "run auto-prepared packages");
    ok(f.run("one", &["prepare", "--offline"]));
    let lock = f.read("one", ".mikasa/cargo/Cargo.lock");
    assert!(String::from_utf8_lossy(&lock).contains(NAME));
    assert_eq!(
        fs::read_to_string(root.join("properties.kson")).unwrap(),
        config
    );
    assert!(
        !root.join("properties.lock").exists(),
        "declarative restore should not rewrite project declarations"
    );
    assert!(!root.join("dist").exists());
    assert_eq!(extracted(&f.0.join("cargo-home")).len(), 1);
    ok(f.run("one", &["prepare", "--offline"]));
    assert_eq!(lock, f.read("one", ".mikasa/cargo/Cargo.lock"));
    // An invalid second requirement must fail before any fetch/manifest writes.
    fs::write(f.0.join("two/properties.kson"),"name = \"invalid\"\n$cargo\n    mikasa-fetch-fixture = \"0.1.0\"\n    invalid = \"https://example.com\"\n").unwrap();
    assert!(!f.run("two", &["prepare", "--offline"]).status.success());
    assert!(!f.0.join("two/.mikasa").exists());
}
