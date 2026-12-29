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

const SOURCE: &str = include_str!("../../../tests/fixtures/jit_csv_text.mika");
const GOLDEN: &str = include_str!("../../../tests/fixtures/jit_csv_text.expected");

struct Project(PathBuf);

impl Project {
    fn with(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!(
            "astra-jit-csv-{}-{}",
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
fn materialized_rows_cells_and_stringify_match_vm_jit_and_aot() {
    let project = Project::with(SOURCE);
    let gold = GOLDEN.replace("\r\n", "\n");
    assert_eq!(stdout(&project.run("run", &[])), gold);
    let jit = project.run("jit", &["--repeat", "2", "--timings"]);
    assert_eq!(stdout(&jit), gold.repeat(2));
    assert!(String::from_utf8_lossy(&jit.stderr).contains("astra jit: compile_us="));
    let built = project.run("native", &["-o", "native-csv.exe"]);
    assert!(built.status.success(), "{built:?}");
    let native = Command::new(project.0.join("native-csv.exe"))
        .current_dir(&project.0)
        .env("PATH", project.0.join("no-tools"))
        .output()
        .unwrap();
    assert_eq!(stdout(&native), gold);
}

#[test]
fn csv_host_result_handles_are_opaque_and_indexes_checked() {
    for (source, message) in [
        (
            "import { parse } from @csv_text\nfunc main() { rows = parse(\"abc\").unwrap(); println(rows[-1][0]) }",
            "CSV row index out of bounds",
        ),
        (
            "import { parse } from @csv_text\nfunc main() { rows = parse(\"abc\").unwrap(); println(rows[0][1]) }",
            "CSV column index out of bounds",
        ),
        (
            "import { stringify } from @csv_text\nprintln(stringify(0).unwrap())",
            "requires JitCsvRows",
        ),
        (
            "import { parse } from @csv_text\nfunc int parse() { return 2 }\nprintln(7)",
            "cannot shadow JIT csv_text import",
        ),
        (
            "import { parse } from @csv_text\nfunc main() { rows = parse(\"a\").unwrap(); println(rows) }",
            "CSV storage handles are opaque",
        ),
        (
            "import { parse } from @csv_text\nprintln(\"foo\"[0])",
            "unsupported indexed read",
        ),
    ] {
        let out = Project::with(source).run("jit", &[]);
        assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains(message), "{out:?}");
    }
}

#[test]
fn csv_host_work_charges_fuel_and_retained_tables_are_bounded() {
    let text = "a".repeat(1024);
    let program = Project::with(&format!(
        "import {{ parse }} from @csv_text\nfunc main() {{ rows = parse(\"{text}\").unwrap(); println(1) }}"
    ));
    let fuel = program.run("jit", &["--fuel", "500"]);
    assert!(!fuel.status.success() && fuel.stdout.is_empty(), "{fuel:?}");
    assert!(
        String::from_utf8_lossy(&fuel.stderr).contains("fuel exhausted"),
        "{fuel:?}"
    );
    let program = Project::with(
        "import { parse } from @csv_text\nfunc main() { for i in 0..17 { parse(\"a\").unwrap() }; println(1) }",
    );
    let bounded = program.run("jit", &[]);
    assert!(
        !bounded.status.success() && bounded.stdout.is_empty(),
        "{bounded:?}"
    );
    assert!(
        String::from_utf8_lossy(&bounded.stderr).contains("arena exceeds 16 tables"),
        "{bounded:?}"
    );
}
