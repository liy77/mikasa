#![cfg(all(
    feature = "jit",
    target_arch = "x86_64",
    any(target_os = "linux", windows)
))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const SOURCE: &str = include_str!("../../../tests/fixtures/jit_json.mika");
const GOLDEN: &str = include_str!("../../../tests/fixtures/jit_json.expected");

struct Project(PathBuf);

impl Project {
    fn with(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!(
            "astra-jit-json-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&home).unwrap();
        fs::write(home.join("main.mika"), source).unwrap();
        Self(home)
    }

    fn run(&self, mode: &str, flags: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .arg(mode)
            .arg("main.mika")
            .args(flags)
            .output()
            .unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(output: &Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout.clone())
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn typed_json_keeps_null_absence_and_pointer_errors_distinct() {
    let project = Project::with(SOURCE);
    let gold = GOLDEN.replace("\r\n", "\n");
    assert_eq!(stdout(&project.run("run", &[])), gold);
    let jit = project.run("jit", &["--repeat", "2", "--timings"]);
    assert_eq!(stdout(&jit), gold.repeat(2));
    assert!(String::from_utf8_lossy(&jit.stderr).contains("astra jit: compile_us="));
    assert!(project.run("native", &[]).status.success());
}

#[test]
fn typed_json_does_not_print_or_accept_forged_document_handles() {
    for (source, message) in [
        (
            "import { decode } from @json\nfunc main() { d = decode(\"null\").unwrap(); println(d) }",
            "JSON documents are opaque",
        ),
        (
            "import { kind } from @json\nprintln(kind(0))",
            "requires JitJsonDocument",
        ),
        (
            "import { imaginary } from @json\nprintln(2)",
            "unknown JIT json import",
        ),
        (
            "import { decode } from @json\nfunc main() { d = decode(\"[1,\").unwrap(); println(1) }",
            "json_invalid",
        ),
        (
            "import { decode, lookup } from @json\nfunc main() { d = decode(\"{}\").unwrap(); other = lookup(&d,\"/absent\").unwrap().unwrap(); println(1) }",
            "cannot unwrap missing JSON document",
        ),
    ] {
        let out = Project::with(source).run("jit", &[]);
        assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains(message), "{out:?}");
    }
}

#[test]
fn float_and_object_keys_are_typed_on_real_jit_and_vm() {
    let project = Project::with(include_str!(
        "../../../tests/fixtures/jit_json_projections.mika"
    ));
    let gold =
        include_str!("../../../tests/fixtures/jit_json_projections.expected").replace("\r\n", "\n");
    assert_eq!(stdout(&project.run("run", &[])), gold);
    let jit = project.run("jit", &["--repeat", "2", "--timings"]);
    assert_eq!(stdout(&jit), gold.repeat(2));
    assert!(String::from_utf8_lossy(&jit.stderr).contains("astra jit: compile_us="));
    assert!(!project.run("native", &[]).status.success());
}

#[test]
fn typed_key_lists_keep_bounds_and_cap_retained_projections() {
    for (commands, error) in [
        (
            "keys = object_keys(&doc).unwrap(); println(keys[-1])",
            "JSON key index out of bounds",
        ),
        (
            "keys = object_keys(&doc).unwrap(); println(keys[1])",
            "JSON key index out of bounds",
        ),
        (
            "keys = object_keys(&doc).unwrap(); keys[0] = \"wrong\"",
            "expected a local or a dereferenced local loan",
        ),
        (
            "keys = object_keys(&doc).unwrap(); println(keys)",
            "JSON key lists are opaque",
        ),
        (
            "for i in 0..33 { object_keys(&doc).unwrap() }; println(1)",
            "arena exceeds 32 lists",
        ),
        ("println(as_float(&doc).unwrap())", "json_type"),
        (
            "println(object_keys(0).unwrap().len())",
            "requires JitJsonDocument",
        ),
    ] {
        let source = format!("import {{ decode, object_keys, as_float }} from @json\nfunc main() {{ doc = decode(\"{{\\\"x\\\":1}}\").unwrap(); {commands} }}");
        let out = Project::with(&source).run("jit", &[]);
        assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(error),
            "{out:?}"
        );
    }
}

#[test]
fn typed_json_charges_host_work_and_caps_document_handles() {
    let padded = format!("{}[]", " ".repeat(1024));
    let project = Project::with(&format!(
        "import {{ decode }} from @json\nfunc main() {{ d = decode(\"{padded}\").unwrap(); println(1) }}"
    ));
    let fuel = project.run("jit", &["--fuel", "500"]);
    assert!(!fuel.status.success() && fuel.stdout.is_empty(), "{fuel:?}");
    assert!(
        String::from_utf8_lossy(&fuel.stderr).contains("fuel exhausted"),
        "{fuel:?}"
    );
    let project = Project::with(
        "import { decode } from @json\nfunc main() { for i in 0..33 { decode(\"[]\").unwrap() }; println(1) }",
    );
    let bounded = project.run("jit", &[]);
    assert!(
        !bounded.status.success() && bounded.stdout.is_empty(),
        "{bounded:?}"
    );
    assert!(
        String::from_utf8_lossy(&bounded.stderr).contains("arena exceeds 32 documents"),
        "{bounded:?}"
    );
}
