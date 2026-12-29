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

const SOURCE: &str = include_str!("../../../tests/fixtures/jit_text_data.mika");
const GOLDEN: &str = include_str!("../../../tests/fixtures/jit_text_data.expected");
const IMPORT: &str = "import { scalar_count, scalar_slice } from @text_data\n";

struct Project(PathBuf);

impl Project {
    fn with(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let home = std::env::temp_dir().join(format!(
            "jit-text-data-{}-{}",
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
fn jit_produces_owned_utf8_and_matches_vm_by_value_and_error() {
    let project = Project::with(SOURCE);
    let gold = GOLDEN.replace("\r\n", "\n");
    assert_eq!(stdout(&project.run("run", &[])), gold);
    let jit = project.run("jit", &["--repeat", "2", "--timings"]);
    assert_eq!(stdout(&jit), gold.repeat(2));
    assert!(String::from_utf8_lossy(&jit.stderr).contains("astra jit: compile_us="));
    let built = project.run("native", &["-o", "native-text.exe"]);
    assert!(built.status.success(), "{built:?}");
    let native = Command::new(project.0.join("native-text.exe"))
        .current_dir(&project.0)
        .env("PATH", project.0.join("no-tools"))
        .output()
        .unwrap();
    assert_eq!(stdout(&native), gold);
}

#[test]
fn both_explicit_host_fuel_and_owned_arena_limits_fail_closed() {
    let input = "a".repeat(8_192);
    let program = Project::with(&format!(
        "{IMPORT}func main() {{ println(scalar_count(\"{input}\").unwrap()) }}"
    ));
    let result = program.run("jit", &["--fuel", "500"]);
    assert!(
        !result.status.success() && result.stdout.is_empty(),
        "{result:?}"
    );
    assert!(String::from_utf8_lossy(&result.stderr).contains("execution fuel exhausted"));

    let input = "a".repeat(65_536);
    let program = Project::with(&format!(
        "{IMPORT}func main() {{ for i in 0..33 {{ scalar_slice(\"{input}\", 0, 65536).unwrap() }}; println(1) }}"
    ));
    let result = program.run("jit", &[]);
    assert!(
        !result.status.success() && result.stdout.is_empty(),
        "{result:?}"
    );
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("text arena exceeds"),
        "{result:?}"
    );
}

#[test]
fn exact_surface_refuses_unknown_raw_result_and_local_shadow() {
    for (source, message) in [
        (
            "import { made_up_function } from @text_data\nprintln(9)",
            "unknown JIT text_data import",
        ),
        (
            "import { scalar_count } from @text_data\nprintln(scalar_count(\"x\"))",
            "direct .unwrap() or exhaustive",
        ),
        (
            "import { scalar_count } from @text_data\nfunc int scalar_count() { return 7 }\nprintln(9)",
            "cannot shadow JIT text_data import",
        ),
        (
            "import { scalar_count } from @text_data\nmatch scalar_count(\"x\") { Ok(n) => println(n) }",
            "unguarded Ok(value) and Err(error)",
        ),
        (
            "import { scalar_slice } from @text_data\nprintln(scalar_slice(\"x\", &0, 1).unwrap())",
            "a borrow must initialize a local loan",
        ),
        (
            "import { scalar_slice } from @text_data\nprintln(scalar_slice(\"x\", 2, 2).unwrap())",
            "text_data: scalar interval is out of range",
        ),
    ] {
        let output = Project::with(source).run("jit", &[]);
        assert!(!output.status.success() && output.stdout.is_empty(), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains(message), "{output:?}");
    }
}

#[test]
fn input_vector_is_moved_by_text_conversion_and_not_reusable() {
    let project = Project::with(
        "import { utf8_from_bytes } from @text_data\nfunc main() { bytes: Vec<int> = [65]; text = utf8_from_bytes(bytes).unwrap(); println(bytes.len()); println(text) }",
    );
    let result = project.run("jit", &[]);
    assert!(
        !result.status.success() && result.stdout.is_empty(),
        "{result:?}"
    );
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("moved"),
        "{result:?}"
    );
}
