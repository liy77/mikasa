//! Invoke the real CLI and native child; do not substitute a host implementation.
#![cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "astra-property-test-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => {
                    fs::create_dir(dir.join("scratch")).unwrap();
                    return Self(dir);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
    fn run(&self, src: &str, args: &[&str]) -> (i32, String, String) {
        let file = self.0.join("pred.mika");
        fs::write(&file, src).unwrap();
        let temp = self.0.join("scratch");
        let Output {
            status,
            stdout,
            stderr,
        } = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("TMPDIR", &temp)
            .env("TMP", &temp)
            .env("TEMP", &temp)
            .env("PATH", self.0.join("no-tools"))
            .env("NO_COLOR", "1")
            .args(["property", "pred.mika"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), src);
        assert_eq!(
            fs::read_dir(temp).unwrap().count(),
            0,
            "leaked scratch artifacts"
        );
        (
            status.code().unwrap(),
            String::from_utf8(stdout).unwrap(),
            String::from_utf8(stderr).unwrap(),
        )
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn native_pass_default_zero_and_maximum_domain() {
    let f = Fixture::new();
    let src = include_str!("../../../examples/mikasa/property/bounded.mika");
    for (args, count) in [
        (&[][..], 257),
        (&["--radius", "0"][..], 1),
        (&["--radius", "65535"][..], 131071),
    ] {
        let (rc, out, err) = f.run(src, args);
        assert_eq!(rc, 0, "{err}");
        assert_eq!(out.trim(), format!("PASS property: {count} native case(s)"));
    }
}

#[test]
fn native_minimal_counterexample_tie_order_and_exact_replay() {
    let f = Fixture::new();
    let src = "func bool in_range(n: int) { return n > -3 && n < 3 }";
    for (args, expected) in [
        (&["--radius", "10"][..], -3),
        (&["--radius", "3"][..], -3),
        (&["--case", "-3"][..], -3),
        (&["--case", "3"][..], 3),
    ] {
        let mut args = args.to_vec();
        args.extend(["--function", "in_range"]);
        let (rc, out, err) = f.run(src, &args);
        assert_eq!(rc, 1, "{out}{err}");
        assert_eq!(
            err.trim(),
            format!("FAIL in_range: counterexample {expected}; replay with --case {expected}")
        );
    }
    let (rc, out, err) = f.run(src, &["--function", "in_range", "--case", "2"]);
    assert_eq!(rc, 0, "{err}");
    assert!(out.contains("1 native case(s)"));
    let (rc, _, err) = f.run(
        "func bool property(n: int) { return n < 5 }",
        &["--radius", "5"],
    );
    assert_eq!(rc, 1, "{err}");
    assert!(err.contains("counterexample 5"));
}

#[test]
fn native_timeout_and_runtime_trap_are_not_counterexamples_or_successes() {
    let f = Fixture::new();
    for (src, expected) in [
        (
            "func bool property(n: int) { while n == n { }; return true }",
            "exceeded",
        ),
        (
            "func bool property(n: int) { return 4 / n == n }",
            "stopped",
        ),
    ] {
        let (rc, out, err) = f.run(src, &["--timeout-ms", "200"]);
        assert_eq!(rc, 2, "{out}{err}");
        assert!(
            err.contains(expected) && err.contains("no verdict"),
            "{err}"
        );
        assert!(!out.contains("PASS") && !err.contains("counterexample"));
    }
}

#[test]
fn rejects_invalid_config_and_unsupported_programs_without_a_verdict() {
    let f = Fixture::new();
    let valid = "func bool property(n: int) { return true }";
    for (src, args) in [
        (valid, &["--function", "bad()"][..]),
        (valid, &["--case", "-65536"][..]),
        (valid, &["--radius", "65536"][..]),
        (valid, &["--radius", "10", "--case", "3"][..]),
        ("func bool property(n: bool) { return n }", &[][..]),
        ("func int property(n: int) { return n }", &[][..]),
        ("func bool property(n: int) { println(n); return true }", &[][..]),
        ("func bool imp(n: int) { println(n); return true } func bool property(x: int) { return imp(x) }", &[][..]),
        ("func bool property(n: int) { return true } func main() { println(1) }", &[][..]),
        ("import { absent } from missing\nfunc bool property(n: int) { return true }", &[][..]),
    ] {
        let (rc, out, err) = f.run(src, args);
        assert_eq!(rc, 2, "{src} {out}{err}"); assert!(!out.contains("PASS"));
    }
}

#[test]
fn binary_property_checks_entire_square_and_replays_each_first_failure() {
    let f = Fixture::new();
    let passing = "func bool property(x: int, y: int) { return x + y == y + x }";
    for (r, count) in [(0, 1), (2, 25), (180, 130321)] {
        let (rc, out, err) = f.run(passing, &["--radius", &r.to_string()]);
        assert_eq!(rc, 0, "{err}");
        assert_eq!(out.trim(), format!("PASS property: {count} native case(s)"));
    }
    // Check every coordinate separately; a skipped edge or corner would pass.
    for x in -2..=2 {
        for y in -2..=2 {
            let src =
                format!("func bool property(a: int, b: int) {{ return a != {x} || b != {y} }}");
            let pair = format!("{x},{y}");
            for args in [["--radius", "2"], ["--case", &pair]] {
                let (rc, _, err) = f.run(&src, &args);
                assert_eq!(rc, 1, "{pair}: {err}");
                assert!(err.contains(&format!("replay with --case {pair}")));
            }
        }
    }
    let (rc, _, err) = f.run(
        "func bool property(x: int, y: int) { return x == 0 && y == 0 }",
        &["--radius", "5"],
    );
    assert_eq!(rc, 1, "{err}");
    assert!(err.contains("counterexample -1,-1"));
}

#[test]
fn binary_property_refuses_bad_replays_and_excessive_work() {
    let f = Fixture::new();
    let src = "func bool property(x: int, y: int) { return true }";
    for args in [
        ["--radius", "181"],
        ["--case", "1"],
        ["--case", "-1,65536"],
        ["--case", "1,2,3"],
        ["--case", "1,"],
    ] {
        let (rc, _, _) = f.run(src, &args);
        assert_eq!(rc, 2);
    }
    let (rc, _, err) = f.run(src, &["--case", "-65535,65535"]);
    assert_eq!(rc, 0, "{err}");
    let (rc, _, _) = f.run(
        "func bool property(x: int) { return true }",
        &["--case", "3,4"],
    );
    assert_eq!(rc, 2);
    let (rc, _, _) = f.run(
        "func bool property(a: int,b: int) { println(b); return true }",
        &[],
    );
    assert_eq!(rc, 2);
}
