use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

struct Case(PathBuf);

impl Case {
    fn new(src: &str) -> Self {
        static ID: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astra-contracts-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("case.mika"), src).unwrap();
        Self(dir)
    }

    fn run(&self, path: &Path) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .arg("run")
            .arg(path)
            .output()
            .unwrap()
    }

    fn run_source(&self) -> Output {
        self.run(&self.0.join("case.mika"))
    }

    fn build(&self) -> PathBuf {
        let artifact = self.0.join("case.ast");
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .arg("build")
            .arg(self.0.join("case.mika"))
            .arg("-o")
            .arg(&artifact)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        artifact
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0.join("case.mika"));
        let _ = std::fs::remove_file(self.0.join("case.ast"));
        let _ = std::fs::remove_dir(&self.0);
    }
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn entry_ghost_and_postcondition_follow_every_successful_path() {
    let case = Case::new(
        r#"
func int bounded(x: int)
    requires { x >= 0 }
    ghost { initial = x }
    ghost { limit = initial + 1 }
    ensures { result == old(x) || result == limit }
{
    if x == 0 { return 0 }
    x + 1 }
println(bounded(0))
println(bounded(3))
"#,
    );
    for out in [case.run_source(), case.run(&case.build())] {
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "0\n4\n"
        );
    }
}

#[test]
fn precondition_stops_before_body_side_effects() {
    let case = Case::new(
        r#"
func int valid(x: int) requires(x > 0) {
    println("body")
    return x
}
valid(0)
"#,
    );
    let out = case.run_source();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let text = stderr(&out);
    assert!(
        text.contains("contract requires failed in `valid`"),
        "{text}"
    );
    assert!(text.contains("in valid"), "{text}");
}

#[test]
fn postcondition_stops_both_early_returns_and_implicit_results() {
    for x in [0, 1] {
        let case = Case::new(&format!(
            r#"
func int bad(x: int) ensures {{ result > 5 }} {{
    if x == 0 {{ return 0 }}
    1 }}
println(bad({x}))
"#
        ));
        for out in [case.run_source(), case.run(&case.build())] {
            assert!(!out.status.success());
            assert!(out.stdout.is_empty());
            let text = stderr(&out);
            assert!(text.contains("contract ensures failed in `bad`"), "{text}");
        }
    }
}

#[test]
fn contracts_short_circuit_and_report_non_boolean_clauses() {
    let good = Case::new(
        "func int ok(x: int) requires { x == 0 || 10 / x > 0 } { return x }\nprintln(ok(0))",
    );
    let out = good.run_source();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "0");
    let bad = Case::new("func int bad(x: int) requires { x } { return x }\nbad(1)");
    let out = bad.run_source();
    assert!(!out.status.success());
    assert!(stderr(&out).contains("must be boolean"), "{}", stderr(&out));
}

#[test]
fn ghost_cannot_escape_into_runtime_and_calls_are_rejected() {
    for src in [
        "func int bad(x: int) ghost { hidden = x } requires { hidden > 0 } { return hidden }\nbad(1)",
        "func int bad(x: int) requires { println(x) } { return x }\nbad(1)",
    ] {
        let out = Case::new(src).run_source();
        assert!(!out.status.success(), "{src}");
        assert!(out.stdout.is_empty(), "{src}");
        let text = stderr(&out);
        assert!(text.contains("sintaxe @"), "{text}");
    }
}

#[test]
fn contract_scalar_operators_include_float_and_bool_comparisons() {
    let case = Case::new(
        "pub func bool ok(x: float) requires { x >= 1.5 } ensures { result > false } { return true }\nprintln(ok(1.5))",
    );
    let out = case.run_source();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "true");
}

#[test]
fn arrow_return_contract_runs_after_defer_cleanup() {
    let case = Case::new(
        r#"
func check(x: int) -> int ensures { result > old(x) } {
    defer { println("cleanup") }
    return x
}
check(1)
"#,
    );
    let out = case.run_source();
    assert!(!out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "cleanup");
    assert!(
        stderr(&out).contains("contract ensures failed in `check`"),
        "{}",
        stderr(&out)
    );
}

#[test]
fn lengths_are_taken_on_entry_and_from_the_result() {
    let source = |call: &str| {
        format!(
            r#"
func Vec<int> grown(v: Vec<int>, by: int)
    requires {{ v.len() > 0 && by >= 0 }}
    ensures {{ result.len() == v.len() + by }}
{{
    mut out = v
    mut i = 0
    while i < by {{
        out.push(i)
        i = i + 1
    }}
    return out
}}
func main() {{
    println("${{{call}.len()}}")
}}
"#
        )
    };
    let out = Case::new(&source("grown([1, 2], 3)")).run_source();
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "5");
    let out = Case::new(&source("grown(Vec::new(), 3)")).run_source();
    assert!(!out.status.success());
    assert!(stderr(&out).contains("requires"), "{}", stderr(&out));
}
