//! Live native source checks. The import loader records the complete selected
//! graph, including failed lookup candidates. A session keeps function proof
//! summaries in RAM and rechecks the program-level effect graph and x86-64
//! lowering after every input edit; it never publishes code or runs imports.
#![forbid(unsafe_code)]

use crate::{
    loader, native, native_cli,
    native_contract::{self, ProofCache, ProofStats},
};
use std::{
    collections::HashMap,
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Default)]
pub(crate) struct WatchFiles {
    reads: HashMap<PathBuf, Vec<u8>>,
    probes: HashMap<PathBuf, bool>,
    canonical: HashMap<PathBuf, Option<PathBuf>>,
    rust_adapters: Vec<WatchedRustAdapter>,
    unstable: bool,
    /// Something was used that these records do not describe (packages, native adapters, warnings).
    outside: bool,
}

struct WatchedRustAdapter {
    project: PathBuf,
    input: PathBuf,
    os: String,
    arch: String,
    wrapper: PathBuf,
}

impl WatchFiles {
    pub(crate) fn observe_rust_adapter(
        &mut self,
        project: &Path,
        input: &Path,
        target: mikasa_syntax::config::ConfigTarget<'_>,
        wrapper: &Path,
    ) {
        // The wrapper alone cannot witness changes to Rust sources or their
        // lockfiles. Revalidate the bounded receipt without executing Cargo.
        self.rust_adapters.push(WatchedRustAdapter {
            project: project.to_owned(),
            input: input.to_owned(),
            os: target.os.to_owned(),
            arch: target.arch.to_owned(),
            wrapper: wrapper.to_owned(),
        });
    }

    pub(crate) fn observe_read(&mut self, path: &Path, bytes: &[u8]) {
        if let Some(old) = self.reads.insert(path.to_owned(), bytes.to_vec()) {
            self.unstable |= old != bytes;
        }
    }

    pub(crate) fn probe(&mut self, path: &Path) -> bool {
        let observed = path.is_file();
        if let Some(old) = self.probes.insert(path.to_owned(), observed) {
            self.unstable |= old != observed;
        }
        observed
    }

    pub(crate) fn canonical(&mut self, path: &Path) -> Option<PathBuf> {
        let observed = path.canonicalize().ok();
        if let Some(old) = self.canonical.insert(path.to_owned(), observed.clone()) {
            self.unstable |= old != observed;
        }
        observed
    }

    pub(crate) fn observe_outside(&mut self) {
        self.outside = true;
    }

    /// The records in a form that can be kept between runs, when they say everything.
    pub(crate) fn inputs(self) -> Option<crate::run_cache::Inputs> {
        if self.unstable || self.outside || !self.rust_adapters.is_empty() {
            return None;
        }
        Some(crate::run_cache::Inputs {
            reads: self
                .reads
                .into_iter()
                .map(|(path, bytes)| (path, crate::run_cache::hash(&bytes)))
                .collect(),
            probes: self.probes.into_iter().collect(),
            canonical: self.canonical.into_iter().collect(),
        })
    }

    fn current(&self) -> bool {
        !self.unstable
            && self.rust_adapters.iter().all(|adapter| {
                crate::native_rust_import::lookup(
                    &adapter.project,
                    &adapter.input,
                    &adapter.os,
                    &adapter.arch,
                )
                .is_ok_and(|wrapper| wrapper == adapter.wrapper)
            })
            && self.probes.iter().all(|(p, &old)| p.is_file() == old)
            && self
                .canonical
                .iter()
                .all(|(p, old)| p.canonicalize().ok() == *old)
            && self
                .reads
                .iter()
                .all(|(p, old)| std::fs::read(p).is_ok_and(|now| now == *old))
    }
}

struct Session<'a> {
    file: &'a Path,
    target: native::Target,
    config: mikasa_syntax::config::ConfigTarget<'static>,
    cache: ProofCache,
    snapshot: Option<WatchFiles>,
}

impl<'a> Session<'a> {
    fn new(file: &'a Path, name: Option<&str>) -> Result<Self, String> {
        let target = native_cli::target(name)?;
        Ok(Self {
            file,
            target,
            config: native_cli::config(file, target)?,
            cache: ProofCache::default(),
            snapshot: None,
        })
    }

    fn poll(&mut self) -> Option<(Result<(), String>, ProofStats)> {
        if self.snapshot.as_ref().is_some_and(WatchFiles::current) {
            return None;
        }
        self.snapshot = None;
        let mut stats = ProofStats::default();
        let result = self.refresh(&mut stats);
        Some((result, stats))
    }

    fn refresh(&mut self, stats: &mut ProofStats) -> Result<(), String> {
        let (resolved, snapshot) = loader::resolve_watched_native_source(self.file, self.config)?;
        self.snapshot = Some(snapshot);
        if !resolved.rs_imports.is_empty() || !resolved.wasm_modules.is_empty() {
            return Err(
                "Rust and WebAssembly imports are not supported by the native backend".into(),
            );
        }
        let checked =
            native_contract::prepare_with_cache(resolved.program, Some(&mut self.cache), stats)?;
        native::compile_checked(&checked, self.target).map(|_| ())
    }
}

/// Check now (with `once`) or keep checking saved source changes until
/// interrupted. The interval affects only polling, not checker semantics.
pub fn run(
    file: &Path,
    target: Option<&str>,
    interval: Duration,
    once: bool,
) -> Result<(), String> {
    let mut session = Session::new(file, target)?;
    if once {
        let (result, stats) = session.poll().expect("initial watch check is not cached");
        result?;
        report(stats)?;
        return Ok(());
    }
    let interval = interval.max(Duration::from_millis(25));
    let mut last_error = None;
    loop {
        if let Some((result, stats)) = session.poll() {
            match result {
                Ok(()) => {
                    last_error = None;
                    report(stats)?;
                }
                Err(error) => {
                    if last_error.as_ref() != Some(&error) {
                        eprintln!("astra watch: {error}");
                    }
                    last_error = Some(error);
                }
            }
        }
        std::thread::sleep(interval);
    }
}

fn report(stats: ProofStats) -> Result<(), String> {
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "astra watch: ok ({} function proofs reused, {} checked)",
        stats.reused, stats.checked
    )
    .and_then(|()| out.flush())
    .map_err(|err| format!("could not report watch status: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            loop {
                let dir = std::env::temp_dir().join(format!(
                    "astra-watch-{}-{}",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                match std::fs::create_dir(&dir) {
                    Ok(()) => return Self(dir),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                    Err(e) => panic!("create fixture: {e}"),
                }
            }
        }

        fn write(&self, path: &str, source: &str) -> PathBuf {
            let out = self.0.join(path);
            std::fs::write(&out, source).unwrap();
            out
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn success(session: &mut Session<'_>) -> ProofStats {
        let (status, stats) = session.poll().expect("an input changed");
        status.unwrap();
        stats
    }

    #[test]
    fn a_same_length_dependency_edit_reuses_unchanged_functions_and_loan_lowering() {
        let dir = Fixture::new();
        let root = dir.write(
            "app.mika",
            r#"import { helper } from helper
func int keep() {
    mut value = 1
    a = &mut value;
    *a += 1;
    return *a
}
func main() { println(keep() + helper()) }
"#,
        );
        dir.write("helper.mika", "pub func int helper() { return 2 }");
        let mut session = Session::new(&root, Some("linux-x86_64")).unwrap();
        assert_eq!(
            success(&mut session),
            ProofStats {
                checked: 3,
                reused: 0
            }
        );
        assert!(session.poll().is_none());
        dir.write("helper.mika", "pub func int helper() { return 3 }");
        assert_eq!(
            success(&mut session),
            ProofStats {
                checked: 1,
                reused: 2
            }
        );
        assert!(session.poll().is_none());
        // A named import must also be invalidated when visibility changes.
        dir.write("helper.mika", "private func int helper() { return 3 }");
        let (result, _) = session.poll().expect("visibility changed");
        assert!(result
            .unwrap_err()
            .contains("private to its module or crate"));
        dir.write("helper.mika", "pub func int helper() { return 3 }");
        success(&mut session);
        assert!(session.poll().is_none());
    }

    #[test]
    fn changed_callee_contract_invalidates_its_direct_callers() {
        let dir = Fixture::new();
        let root = dir.write(
            "app.mika",
            r#"import("helper.mika")
func int confirm(x: Positive) { return x }
func int route() { return confirm(helper()) }
func main() { println(route()) }
"#,
        );
        dir.write("helper.mika", "func Positive helper() { return 1 }");
        let mut session = Session::new(&root, Some("linux-x86_64")).unwrap();
        assert_eq!(success(&mut session).checked, 4);
        dir.write("helper.mika", "func int helper() { return 0 }");
        let (result, stats) = session.poll().unwrap();
        assert!(result.unwrap_err().contains("cannot prove argument"));
        assert!(stats.checked >= 2, "{stats:?}");
        dir.write("helper.mika", "func Positive helper() { return 2 }");
        assert_eq!(success(&mut session).checked, 1);
    }

    #[test]
    fn uncached_global_effect_propagation_catches_changes_behind_cached_callers() {
        let dir = Fixture::new();
        let root = dir.write(
            "app.mika",
            r#"import("helper.mika")
func Pure<int> outer() { return inner() }
func int inner() { return helper() }
func main() { println(outer()) }
"#,
        );
        dir.write("helper.mika", "func int helper() { return 2 }");
        let mut session = Session::new(&root, Some("windows-x86_64")).unwrap();
        assert_eq!(success(&mut session).checked, 4);
        dir.write("helper.mika", "func int helper() { println(0); return 2 }");
        let (result, stats) = session.poll().unwrap();
        assert!(result.unwrap_err().contains("Pure function `outer`"));
        assert_eq!(
            stats,
            ProofStats {
                checked: 1,
                reused: 3
            }
        );
    }

    #[test]
    fn a_new_file_can_win_a_previously_missing_lookup() {
        let dir = Fixture::new();
        let root = dir.write(
            "app.mika",
            "import { helper } from helper\nfunc main() { println(helper()) }",
        );
        dir.write("helper.crs", "pub func int helper() { return 2 }");
        let mut session = Session::new(&root, Some("linux-x86_64")).unwrap();
        success(&mut session);
        let preferred = dir.write("helper.mika", "pub func bool helper() { return 2 }");
        assert!(session
            .poll()
            .unwrap()
            .0
            .unwrap_err()
            .contains("return value"));
        std::fs::remove_file(preferred).unwrap();
        success(&mut session);
        let foreign = dir.write("helper.rs", "pub fn helper() -> i64 { 2 }");
        let error = session.poll().unwrap().0.unwrap_err();
        assert!(
            error.contains("Rust native adapter not prepared"),
            "{error}"
        );
        assert!(error.contains("mikasa rust bind"), "{error}");
        std::fs::remove_file(foreign).unwrap();
        success(&mut session);
    }

    #[test]
    fn watch_invalidates_prepared_rust_when_source_or_receipt_changes() {
        use crate::native_rust_import::{alias, fingerprint, Receipt};

        let dir = Fixture::new();
        let project = dir.0.canonicalize().unwrap();
        let root = dir.write(
            "app.mika",
            "import { helper } from \"./helper.rs\"\nfunc main() { println(helper()) }",
        );
        let source = dir
            .write("helper.rs", "pub fn helper() -> i64 { 2 }")
            .canonicalize()
            .unwrap();
        let adapter = project.join(".mikasa/cargo").join(alias(&source).unwrap());
        std::fs::create_dir_all(&adapter).unwrap();
        let receipt = adapter.join("rust-input-linux-x86_64.json");
        // A synthetic pre-prepared wrapper tests the watcher's observation of
        // the receipt, not execution of a Rust adapter. No compiler runs here.
        let wrapper = adapter.join("adapter-linux-x86_64.mika");
        std::fs::write(&wrapper, "pub func int helper() { return 2 }").unwrap();
        let prepare = || {
            let paths = vec![source.clone()];
            let prepared = Receipt {
                input: source.clone(),
                sha256: fingerprint(&paths).unwrap(),
                paths,
            };
            std::fs::write(&receipt, serde_json::to_vec(&prepared).unwrap()).unwrap();
        };
        prepare();
        let mut session = Session::new(&root, Some("linux-x86_64")).unwrap();
        success(&mut session);
        assert!(session.poll().is_none());
        // Same-length edit to Rust input; the generated wrapper is untouched.
        std::fs::write(&source, "pub fn helper() -> i64 { 3 }").unwrap();
        let error = session.poll().unwrap().0.unwrap_err();
        assert!(error.contains("stale"), "{error}");
        prepare();
        success(&mut session);
        assert!(session.poll().is_none());
        std::fs::remove_file(&receipt).unwrap();
        let error = session.poll().unwrap().0.unwrap_err();
        assert!(error.contains("not prepared"), "{error}");
        prepare();
        success(&mut session);
        assert!(session.poll().is_none());
    }

    #[test]
    fn watch_invalidates_prepared_crate_on_dependency_or_lock_edit() {
        use crate::native_rust_import::{alias, fingerprint, Receipt};

        let dir = Fixture::new();
        let project = dir.0.canonicalize().unwrap();
        let root = dir.write(
            "app.mika",
            "import { helper } from \"./local-crate\"\nfunc main() { println(helper()) }",
        );
        let crate_dir = project.join("local-crate");
        let dependency = project.join("core");
        std::fs::create_dir_all(crate_dir.join("src")).unwrap();
        std::fs::create_dir_all(dependency.join("src")).unwrap();
        let input = dir.write(
            "local-crate/Cargo.toml",
            "[package]\nname='local-crate'\nversion='0.1.0'\n",
        );
        dir.write(
            "local-crate/src/lib.rs",
            "pub fn helper() -> i64 { core::helper() }",
        );
        let lock = dir.write("local-crate/Cargo.lock", "version = 4\n");
        let dep = dir.write("core/src/lib.rs", "pub fn helper() -> i64 { 2 }");
        let input = input.canonicalize().unwrap();
        let adapter = project.join(".mikasa/cargo").join(alias(&input).unwrap());
        std::fs::create_dir_all(&adapter).unwrap();
        let receipt = adapter.join("rust-input-linux-x86_64.json");
        std::fs::write(
            adapter.join("adapter-linux-x86_64.mika"),
            "pub func int helper() { return 2 }",
        )
        .unwrap();
        let prepare = || {
            let paths = vec![
                crate_dir.clone(),
                dependency.clone(),
                lock.canonicalize().unwrap(),
            ];
            let prepared = Receipt {
                input: input.clone(),
                sha256: fingerprint(&paths).unwrap(),
                paths,
            };
            std::fs::write(&receipt, serde_json::to_vec(&prepared).unwrap()).unwrap();
        };
        prepare();
        let mut session = Session::new(&root, Some("linux-x86_64")).unwrap();
        success(&mut session);
        assert!(session.poll().is_none());
        std::fs::write(&dep, "pub fn helper() -> i64 { 3 }").unwrap();
        let error = session.poll().unwrap().0.unwrap_err();
        assert!(error.contains("stale"), "{error}");
        prepare();
        success(&mut session);
        assert!(session.poll().is_none());
        std::fs::write(&lock, "version = 4\n# a changed lockfile\n").unwrap();
        let error = session.poll().unwrap().0.unwrap_err();
        assert!(error.contains("stale"), "{error}");
        prepare();
        success(&mut session);
        assert!(session.poll().is_none());
    }

    #[test]
    fn watch_recovers_from_a_missing_import_and_observes_only_selected_sources() {
        let dir = Fixture::new();
        let root = dir.write(
            "app.mika",
            r#"#[config(unix)]
import("later.mika")
#[config(windows)]
import("inactive.mika")
func main() { println(chosen()) }
"#,
        );
        let mut session = Session::new(&root, Some("linux-x86_64")).unwrap();
        assert!(session
            .poll()
            .unwrap()
            .0
            .unwrap_err()
            .contains("later.mika"));
        dir.write("inactive.mika", "not valid Mikasa!");
        dir.write("later.mika", "func int chosen() { return 7 }");
        success(&mut session);
        dir.write("inactive.mika", "still not valid");
        assert!(session.poll().is_none());
        dir.write("later.mika", "func int chosen() { return 8 }");
        assert_eq!(
            success(&mut session),
            ProofStats {
                checked: 1,
                reused: 1
            }
        );
    }

    #[test]
    fn dynamic_import_probe_recognizes_a_new_preferred_file() {
        let dir = Fixture::new();
        let root = dir.write(
            "app.mika",
            "import(\"value\")\nfunc main() { println(answer()) }",
        );
        dir.write("value.crs", "func int answer() { return 2 }");
        let mut session = Session::new(&root, Some("linux-x86_64")).unwrap();
        success(&mut session);
        let mika = dir.write("value.mika", "func bool answer() { return 2 }");
        assert!(session.poll().unwrap().0.is_err());
        std::fs::remove_file(mika).unwrap();
        success(&mut session);
    }

    #[cfg(unix)]
    #[test]
    fn retargeted_symlink_invalidates_even_if_contents_are_unchanged() {
        let dir = Fixture::new();
        let root = dir.write(
            "app.mika",
            "import(\"path.mika\")\nimport(\"first.mika\")\nfunc main() { println(answer()) }",
        );
        let first = dir.write("first.mika", "func int answer() { return 2 }");
        let second = dir.write("second.mika", "func int answer() { return 2 }");
        let link = dir.0.join("path.mika");
        std::os::unix::fs::symlink(first, &link).unwrap();
        let mut session = Session::new(&root, Some("linux-x86_64")).unwrap();
        success(&mut session);
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(second, &link).unwrap();
        assert!(session
            .poll()
            .unwrap()
            .0
            .unwrap_err()
            .contains("duplicate function"));
    }
}
