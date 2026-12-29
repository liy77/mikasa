use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static CTR: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "mikasa-builtin-check-{}-{}",
            std::process::id(),
            CTR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn check(&self, source: &str) -> Output {
        let main = self.0.join("main.mika");
        fs::write(&main, source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .arg("check")
            .arg(main)
            .output()
            .unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reserved_libraries_are_known_to_fast_check_and_typos_match_lsp() {
    let temp = Scratch::new();
    let valid = temp.check(concat!(
        "import { input } from @std\n",
        "import { read_text_bounded } from @fs\n",
        "import { now_ms } from @time\n",
        "import { mutex_lock } from @sync\n",
        "import { min } from @cmp\n",
        "import { mqtt_publish } from @mqtt\n",
        "import { quic_client } from @quic\n",
        "func main() { println(min(1,2)) }\n",
    ));
    assert!(valid.status.success(), "{valid:?}");
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&valid.stdout),
        String::from_utf8_lossy(&valid.stderr)
    );
    assert!(
        !all.contains("not found") && !all.contains("unknown Mikasa"),
        "{all}"
    );
    let invalid = temp.check(concat!(
        "// source location must not be collapsed to the first line\n",
        "import { mni } from @cmp\n",
        "import { quic_client } from @qiuic\n",
        "func main() { pritnln(1) }\n",
    ));
    assert!(!invalid.status.success(), "{invalid:?}");
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&invalid.stdout),
        String::from_utf8_lossy(&invalid.stderr)
    );
    for expected in [
        "did you mean `min`",
        "did you mean `@quic`",
        "did you mean `println`",
    ] {
        assert!(all.contains(expected), "{expected}: {all}");
    }
    assert!(!all.contains("install @"), "{all}");
}

#[test]
fn every_registered_library_export_and_managed_class_is_known_to_check() {
    use mikasa_syntax::{builtin_catalog, builtin_imports};
    let temp = Scratch::new();
    for alias in builtin_imports::reserved_names() {
        let lib = builtin_catalog::get(&alias).unwrap();
        // Check every class and closed-export symbol, and one representative
        // from backend-dependent modules rather than assuming universal availability.
        let names = if lib.closed_exports {
            lib.symbols.keys().map(String::as_str).collect::<Vec<_>>()
        } else {
            lib.classes
                .keys()
                .chain(lib.symbols.keys().take(1))
                .map(String::as_str)
                .collect()
        };
        assert!(!names.is_empty(), "{alias}");
        let source = format!(
            "import {{ {} }} from {alias}\nfunc main() {{}}\n",
            names.join(", ")
        );
        let result = temp.check(&source);
        assert!(
            result.status.success(),
            "{alias}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let bad = temp.check("import { __mika_event_status } from @events\nfunc main() {}\n");
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("unknown Mikasa built-in export"));
}

#[test]
fn bare_builtin_imports_are_errors() {
    let temp = Scratch::new();
    for (bare, wanted) in [
        ("mika", "@std"),
        ("cstd", "@std"),
        ("fs", "@fs"),
        ("crypto", "@crypto"),
        ("grep", "@grep"),
    ] {
        let result = temp.check(&format!("import {{ x }} from {bare}\nfunc main() {{}}\n"));
        let err = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success(), "{bare}: {err}");
        assert!(err.contains(&format!("from {wanted}")), "{bare}: {err}");
    }
    fs::write(temp.0.join("grep.mika"), "pub func int x() { return 1 }\n").unwrap();
    let local = temp.check("import { x } from grep\nfunc main() {}\n");
    assert!(local.status.success(), "{local:?}");
}
