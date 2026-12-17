//! Lifetime signatures must reach real checked native and VM entry points.
#![forbid(unsafe_code)]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const SOURCE: &str = include_str!("../../../examples/mikasa/named_lifetimes.mika");
const EXPECTED: &[u8] = b"42\ntrue\n7\nfalse\n";

struct Project(PathBuf);

impl Project {
    fn new(source: &str) -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-lifetimes-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("main.mika"), source).unwrap();
        Self(path)
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", "")
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn named_input_lifetimes_preserve_checked_calls_and_owned_artifacts() {
    let p = Project::new(SOURCE);
    let owned = p.run(&["run", "--owned", "main.mika"]);
    assert!(owned.status.success(), "{owned:?}");
    assert_eq!(owned.stdout, EXPECTED);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    {
        let build = p.run(&["build", "--native", "main.mika", "-o", "program.exe"]);
        assert!(build.status.success(), "{build:?}");
        let native = Command::new(p.0.join("program.exe"))
            .env("PATH", "")
            .current_dir(&p.0)
            .output()
            .unwrap();
        assert!(native.status.success(), "{native:?}");
        assert_eq!(native.stdout, EXPECTED);
        #[cfg(feature = "jit")]
        {
            let jit = p.run(&["jit", "main.mika"]);
            assert!(jit.status.success(), "{jit:?}");
            assert_eq!(jit.stdout, EXPECTED);
        }
    }
    let artifact = p.run(&["build", "--owned", "main.mika", "-o", "frozen.ast"]);
    assert!(artifact.status.success(), "{artifact:?}");
    fs::remove_file(p.0.join("main.mika")).unwrap();
    let package = p.run(&["run", "--owned", "frozen.ast"]);
    assert!(package.status.success(), "{package:?}");
    assert_eq!(package.stdout, EXPECTED);
}

#[test]
fn invalid_lifetime_claims_never_reach_execution() {
    for (src, reason) in [
        ("func int read(x: &'a int) { return *x }\nprintln(0)", "undeclared input lifetime"),
        ("func<'a, 'a> int read(x: &'a int) { return *x }\nprintln(0)", "duplicate lifetime"),
        ("func<'a: 'b, 'b> int read(x: &'a int) { return *x }\nprintln(0)", "lifetime bounds"),
        ("func int read(x: &'static int) { return *x }\nprintln(0)", "input lifetime"),
        ("func<'a> int read(x: &int) { return *x }\nprintln(0)", "must be used on an input"),
        ("func<'a> read(x: &'a int) -> &'a int { return x }\nprintln(0)", "returning a reference"),
        ("func<'a> read(x: &'a int) -> &'a int { local = 1; return &local }\nprintln(0)", "returning a reference"),
        ("func main() { v = 1; bad: &'a int = &v; println(*bad) }", "only supported on function parameters"),
        ("func<'a> int read(x: &'a int) { return *x }\nfunc main() { v = 1; println(read::<'a>(&v)) }", "lifetimes are inferred"),
    ] {
        let p = Project::new(src);
        for result in [
            p.run(&["check", "--native", "--target", "linux-x86_64", "main.mika"]),
            p.run(&["run", "--owned", "main.mika"]),
        ] {
            assert!(!result.status.success(), "{src}: {result:?}");
            assert!(result.stdout.is_empty(), "{src}: {result:?}");
            assert!(String::from_utf8_lossy(&result.stderr).contains(reason), "{src}: {result:?}");
        }
    }
}

#[test]
fn matching_lifetime_names_do_not_authorize_conflicting_loans() {
    let p = Project::new(
        "func<'a> change(x: &'a mut int, y: &'a int) { *x = *y }\nfunc main() { mut v = 9; change(&mut v, &v); println(v) }",
    );
    let out = p.run(&["run", "--owned", "main.mika"]);
    assert!(!out.status.success(), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("conflicting loan"),
        "{out:?}"
    );
}
