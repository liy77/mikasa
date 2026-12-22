use serde_json::Value;
use std::{
    fs,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const LIVE: &str = include_str!("fixtures/borrow-explain/live.mika");
const COMPETING: &str = include_str!("fixtures/borrow-explain/competing.mika");
const VALID: &str = include_str!("../examples/mikasa/borrow-last-use.mika");

fn run(source: &str) -> Output {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "mikasa-borrow-explain-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("input.mika");
    fs::write(&path, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&dir)
        .env("PATH", "")
        .args(["fix", "--explain", "input.mika"])
        .output()
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), source.as_bytes());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "unexpected files");
    fs::remove_dir_all(dir).unwrap();
    output
}

fn json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {out:?}"))
}

#[test]
fn original_shared_read_requires_the_old_value() {
    let out = run(LIVE);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = json(&out);
    assert_eq!(report["schema"], "mikasa.fix.explain.v1");
    assert_eq!(report["status"], "borrow_conflict");
    let d = &report["diagnostic"];
    assert_eq!(d["owner"], "score");
    assert_eq!(d["loan"], "shown");
    for (key, line, token) in [
        ("origin", 3, "score"),
        ("conflict", 4, "score"),
        ("live_use", 5, "shown"),
    ] {
        assert_eq!(d[key]["line"], line, "{report}");
        assert!(d[key]["snippet"].as_str().unwrap().contains(token), "{d}");
    }
    let suggestions = report["suggestions"].as_array().unwrap();
    assert!((1..=2).contains(&suggestions.len()));
}

#[test]
fn mutable_loan_blocks_competing_shared_loan() {
    let out = run(COMPETING);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let d = &json(&out)["diagnostic"];
    assert_eq!(d["origin"]["line"], 3, "{d}");
    assert_eq!(d["conflict"]["line"], 4);
    assert_eq!(d["live_use"]["line"], 5);
}

#[test]
fn owner_write_after_both_branch_uses_is_not_a_conflict() {
    let out = run(VALID);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(json(&out)["status"], "clear");
}

#[test]
fn malformed_source_is_not_reported_as_clear() {
    let out = run("func main() { mut n = ( }");
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert_eq!(json(&out)["status"], "unsupported");
}

#[test]
fn imports_and_target_specific_configs_are_not_analyzed_as_plain_source() {
    for (source, expected) in [
        ("import(\"never-open.mika\")\nfunc main() {}", "imports"),
        (
            "#[config(target_os = \"linux\")]\nfunc main() {}",
            "#[config]",
        ),
    ] {
        let out = run(source);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(
            json(&out)["reason"].as_str().unwrap().contains(expected),
            "{out:?}"
        );
    }
}

#[test]
fn source_byte_spans_keep_unicode_offsets_and_never_guess_interpolation() {
    let source = format!("// pontuação é UTF-8\n{LIVE}");
    let out = run(&source);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = json(&out);
    let use_site = &report["diagnostic"]["live_use"];
    let range = use_site["span_bytes"].as_array().unwrap();
    let start = range[0].as_u64().unwrap() as usize;
    let end = range[1].as_u64().unwrap() as usize;
    assert_eq!(use_site["line"], 6);
    assert!(source[start..end].contains("shown"));
    let out = run(&LIVE.replace("println(*shown)", "println(\"old: ${*shown}\")"));
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(json(&out)["reason"]
        .as_str()
        .unwrap()
        .contains("interpolat"));
}
