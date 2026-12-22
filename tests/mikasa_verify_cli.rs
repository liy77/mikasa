//! Smoke-test the real command with no external toolchain on PATH.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "mikasa-verify-cli-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("{error}"),
            }
        }
    }

    fn run(&self, source: &str, flags: &[&str]) -> Output {
        fs::write(self.0.join("main.mika"), source).unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .args(["verify", "main.mika"])
            .args(flags)
            .output()
            .unwrap();
        assert_eq!(
            fs::read_to_string(self.0.join("main.mika")).unwrap(),
            source
        );
        assert_eq!(fs::read_dir(&self.0).unwrap().count(), 1);
        result
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn expect(result: Output, code: i32, text: &str) {
    let output = format!(
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr),
    );
    assert_eq!(result.status.code(), Some(code), "{output}");
    assert!(output.contains(text), "{output}");
}

#[test]
fn checked_preconditions_bound_indices_and_exclude_zero() {
    let f = Fixture::new();
    expect(
        f.run(
            r#"
func int damage_at(index: int, divisor: int)
    requires { 0 <= index && index < 3 && divisor != 0 }
{
    damage = [12, 24, 36]
    return damage[index as usize] / divisor
}
func main() {
    println("not executed")
}
"#,
            &["--function", "damage_at"],
        ),
        0,
        "3 obligation(s) proved",
    );
}

#[test]
fn open_or_empty_cases_never_succeed() {
    let f = Fixture::new();
    for (source, issue) in [
        (
            "func int damage(a: int) { return 14 / a }",
            "divisor may be zero",
        ),
        ("func int damage() { return 14 / 0 }", "divisor may be zero"),
        (
            "func int damage() { return [12, 24][2] }",
            "index may be out of bounds",
        ),
        (
            "func int damage() { return [12, 24][-1] }",
            "index may be out of bounds",
        ),
        (
            "func int damage() { return 2147483647 + 1 }",
            "integer arithmetic may overflow",
        ),
        (
            "func int damage() { return 12 / (2147483647 + 1) }",
            "integer arithmetic may overflow",
        ),
        (
            "func int damage(a: int) { return a / -1 }",
            "signed division or remainder may overflow",
        ),
        (
            "func int damage(a: int) requires { a > 0 && a <= 0 } { return 12 / a }",
            "contradictory",
        ),
        (
            "func int damage(a: int) { if a == 0 { return 0 }; return 14 / a }",
            "control flow",
        ),
        (
            "func int damage(a: int) { return a.value / 2 }",
            "outside the checked subset",
        ),
        ("func int damage() { return 7 }", "no supported obligations"),
        (
            "func int damage(i: int) requires { i == -1 } { return [12, 24][i as usize] }",
            "index may be out of bounds",
        ),
    ] {
        expect(f.run(source, &[]), 1, issue);
    }
}

#[test]
fn misuse_and_unparsed_source_are_errors() {
    let f = Fixture::new();
    expect(
        f.run(
            "func int damage() { return 12 / 2 }",
            &["--function", "other"],
        ),
        2,
        "expected one free function",
    );
    expect(
        f.run(
            "func int damage() { return 12 / 2 }\n}\nfunc int also_bad() { return 1 / 0 }",
            &[],
        ),
        2,
        "unrecognized or unparsed source",
    );
}

#[test]
fn narrow_integer_types_and_unsupported_syntax_do_not_prove() {
    let f = Fixture::new();
    expect(
        f.run("func i8 damage() { return 120 + 20 }", &[]),
        1,
        "unsupported return type",
    );
    expect(
        f.run("func int damage(a: u8) { return a / 2 }", &[]),
        1,
        "typed int/i64",
    );
    expect(
        f.run("func int damage() { n: i8 = 120 + 20; return n / 2 }", &[]),
        1,
        "outside the checked subset",
    );
}

#[test]
fn opaque_effect_does_not_leave_array_length_facts_available() {
    let f = Fixture::new();
    expect(
        f.run(
            r#"
func int damage() {
    damage = [12, 24]
    return unknown_call(damage) + damage[1]
}
"#,
            &[],
        ),
        1,
        "0 obligation(s) proved",
    );
}

#[test]
fn default_input_uses_project_entry_without_a_toolchain() {
    let f = Fixture::new();
    fs::write(
        f.0.join("mikasa.toml"),
        "[project]\nentry = \"damage.mika\"\n",
    )
    .unwrap();
    fs::write(
        f.0.join("damage.mika"),
        "func int damage() { return 28 / 2 }",
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&f.0)
        .env("PATH", f.0.join("no-tools"))
        .args(["verify", "--function", "damage"])
        .output()
        .unwrap();
    expect(result, 0, "2 obligation(s) proved");
    assert_eq!(fs::read_dir(&f.0).unwrap().count(), 2);
}

fn machine(result: Output, exit: i32, status: &str) -> serde_json::Value {
    assert_eq!(result.status.code(), Some(exit), "{result:?}");
    assert!(result.stderr.is_empty(), "{result:?}");
    assert_eq!(result.stdout.iter().filter(|b| **b == b'\n').count(), 1);
    let value: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["command"], "mikasa.verify");
    assert_eq!(value["scope"], "selected_straight_line_integer_checks");
    assert_eq!(value["status"], status);
    value
}

#[test]
fn machine_reports_stable_goals_and_scoped_proof_basis() {
    let f = Fixture::new();
    let source = "func int div(n: int) requires { n > 0 } { return 12 / n }\n\
        func main() { println(\"must not run\") }";
    let data = machine(
        f.run(source, &["--function", "div", "--format", "json"]),
        0,
        "proved",
    );
    assert_eq!(data["function"], "div");
    assert_eq!(data["summary"]["proved"], 2);
    assert_eq!(data["summary"]["open"], 0);
    assert_eq!(data["summary"]["shown"], 0);
    assert_eq!(data["summary"]["omitted"], 0);
    let data = machine(
        f.run(
            source,
            &["--function", "div", "--format", "json", "--show-proved"],
        ),
        0,
        "proved",
    );
    assert_eq!(data["findings"][0]["code"], "divisor_nonzero");
    assert_eq!(data["findings"][0]["status"], "proved");
    assert_eq!(data["findings"][0]["function"], "div");
    assert_eq!(data["findings"][0]["location"]["line"], 1);
    assert_eq!(data["findings"][0]["location"]["column"], 55);
    assert_eq!(data["findings"][0]["reason"], "divisor range excludes zero");
    assert_eq!(data["findings"][1]["code"], "division_overflow");
}

#[test]
fn machine_distinguishes_open_errors_and_empty_scope() {
    let f = Fixture::new();
    for (source, code, exit, status) in [
        (
            "func int div(n: int) { return 12 / n }",
            "divisor_nonzero",
            1,
            "open",
        ),
        (
            "func int div() { mystery(); return 12 / 3 }",
            "unsupported_expression",
            1,
            "open",
        ),
        (
            "func int div() { return [3, 9][2] }",
            "index_bounds",
            1,
            "open",
        ),
        ("func int div() { return 12 / 3", "syntax_error", 2, "error"),
        (
            "view Greeting { Text { text: \"hello\" } }",
            "unsupported_mocidaui",
            2,
            "error",
        ),
        (
            "func int div() { return 7 }",
            "no_supported_obligations",
            1,
            "open",
        ),
    ] {
        let data = machine(f.run(source, &["--format", "json"]), exit, status);
        if code == "no_supported_obligations" {
            assert_eq!(data["reason"], code);
            assert!(data["findings"].as_array().unwrap().is_empty());
        } else {
            assert_eq!(data["findings"][0]["status"], status, "{data}");
            assert_eq!(data["findings"][0]["code"], code, "{data}");
        }
    }
    let data = machine(
        f.run(
            "func int div() { return 12 / 3 }",
            &["--format", "json", "--function", "missing"],
        ),
        2,
        "error",
    );
    assert_eq!(data["findings"][0]["code"], "function_not_found");
}

#[test]
fn machine_caps_rows_without_dropping_counts_or_prioritizing_proofs() {
    let f = Fixture::new();
    let source = (0..30)
        .map(|n| format!("func int f{n}(d: int) {{ return 12 / d }}\n"))
        .collect::<String>();
    let result = f.run(
        &source,
        &["--format", "json", "--show-proved", "--max-findings", "2"],
    );
    assert!(result.stdout.len() < 1200);
    let data = machine(result, 1, "open");
    assert_eq!(
        data["summary"],
        serde_json::json!({"open":30, "proved":30, "shown":2, "omitted":58})
    );
    assert_eq!(data["findings"][0]["status"], "open");
    assert_eq!(data["findings"][1]["status"], "open");
    let data = machine(f.run(&source, &["--format", "json"]), 1, "open");
    assert_eq!(data["summary"]["shown"], 8);
    assert_eq!(data["summary"]["omitted"], 22);
}

#[test]
fn machine_explicit_source_skips_project_config_and_missing_imports() {
    let f = Fixture::new();
    let source = "import { spin } from \"./does-not-exist\"\nfunc int div() { return 12 / 3 }";
    fs::write(f.0.join("mikasa.toml"), "[intentionally invalid TOML").unwrap();
    fs::write(f.0.join("main.mika"), source).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&f.0)
        .env("PATH", f.0.join("no-tools"))
        .args([
            "verify",
            "main.mika",
            "--function",
            "div",
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    let data = machine(result, 0, "proved");
    assert_eq!(data["summary"]["proved"], 2);
    assert_eq!(fs::read_dir(&f.0).unwrap().count(), 2);
}

#[test]
fn compact_report_matches_all_findings_counts_exit_codes_and_source_errors() {
    let f = Fixture::new();
    for (src, flags, exit) in [
        ("func int f(n: int) { return 10 / n }", vec![], 1),
        (
            "func int f(n: int) { return 10 / n + 20 / n }",
            vec!["--max-findings", "1"],
            1,
        ),
        (
            "func int f(n: int) requires { n != 0 } { return 10 / n }",
            vec!["--show-proved"],
            0,
        ),
        ("func int f() { return 42 }", vec![], 1),
        (
            "func int f() { return 42 }",
            vec!["--function", "absent"],
            2,
        ),
    ] {
        let run = |format| {
            let mut opts = flags.clone();
            opts.extend(["--format", format]);
            f.run(src, &opts)
        };
        let n = run("json");
        let c = run("compact");
        assert_eq!(n.status.code(), Some(exit), "{src} {n:?}");
        assert_eq!(c.status.code(), n.status.code());
        assert!(c.stderr.is_empty() && c.stdout.len() < n.stdout.len());
        let n: serde_json::Value = serde_json::from_slice(&n.stdout).unwrap();
        let c: serde_json::Value = serde_json::from_slice(&c.stdout).unwrap();
        let rows: Vec<_> = n["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                let loc = &f["location"];
                let at = (!loc.is_null()).then(|| serde_json::json!([loc["line"], loc["column"]]));
                serde_json::json!([f["status"], f["code"], f["function"], f["reason"], at])
            })
            .collect();
        let s = &n["summary"];
        assert_eq!(
            c,
            serde_json::json!([
                "mv1",
                n["path"],
                n["function"],
                n["status"],
                n["reason"],
                [s["proved"], s["open"], s["shown"], s["omitted"]],
                rows
            ])
        );
    }
}

#[test]
fn named_goals_are_stable_scoped_and_preserve_open_status() {
    let f = Fixture::new();
    let src = "// café\nfunc int ratio(d: int) { return 12 / d }\nfunc main() { println(\"must never run\") }";
    let call = |extra: &[&str]| {
        let mut flags = vec!["--format", "goals", "--function", "ratio"];
        flags.extend_from_slice(extra);
        let out = f.run(src, &flags);
        assert_eq!(out.status.code(), Some(1));
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    let open = call(&[]);
    let all = call(&["--show-proved"]);
    assert_eq!(open, call(&[]));
    assert_eq!(open["schema"], "mikasa.verify.goals.v1");
    assert_eq!(open["goals"][0], all["goals"][0]);
    let g = &open["goals"][0];
    let p = src.find("/ d").unwrap() + 2;
    assert_eq!(g["span_bytes"], serde_json::json!([p, p + 1]));
    assert_eq!(g["id"], format!("divisor_nonzero:{p}:{}", p + 1));
    assert_eq!(g["target"], "divisor != 0");
    assert_eq!(g["status"], "open");
    assert_eq!(g["facts"]["divisor"]["lo"], i64::MIN.to_string());
    assert_eq!(g["facts"]["divisor"]["excludes_zero"], false);
    assert_eq!(all["goals"][1]["status"], "proved");
    assert_eq!(all["summary"]["open"], 1);
}

#[test]
fn named_goals_distinguish_conditional_bounds_blockers_and_errors() {
    let f = Fixture::new();
    let flags = ["--format", "goals", "--show-proved"];
    let report = |src: &str, code: i32| {
        let out = f.run(src, &flags);
        assert_eq!(
            out.status.code(),
            Some(code),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    let valid = report(
        "func int f(i: int) requires { i >= 0 && i < 2 } { a = [4,7]; return a[i as usize] }",
        0,
    );
    let index = &valid["goals"][0];
    assert_eq!(index["target"], "0 <= index < length");
    assert_eq!(index["facts"]["index"]["hi"], "1");
    assert_eq!(index["facts"]["length"], 2);
    let blocked = report("func main() { println(\"not run\") }", 1);
    assert_eq!(blocked["goals"][0]["kind"], "analysis_blocker");
    assert!(blocked["goals"][0]["target"].is_null());
    assert!(blocked["goals"][0]["facts"].is_null());
    let error = report("func int broken( {", 2);
    assert!(error["goals"].as_array().unwrap().is_empty());
    assert_eq!(error["errors"][0]["status"], "error");
}
