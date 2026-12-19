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
