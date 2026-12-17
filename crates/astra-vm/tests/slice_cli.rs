//! Borrowed subranges must reach real checked native and VM entry points.
#![forbid(unsafe_code)]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const SOURCE: &str = include_str!("../../../examples/mikasa/borrowed_slices.mika");
const EXPECTED: &[u8] = b"20\n30\n2\ntrue\ntrue\n";

struct Project(PathBuf);

impl Project {
    fn new(source: &str) -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-slices-{}-{}",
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
fn slice_projection_matches_checked_backends_and_owned_artifact() {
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
fn illegal_slice_programs_do_not_pass_native_check() {
    for source in [
        "func main(){ mut v: Vec<int> = [0,1]; s = &v[0..1]; v.push(2); println(s.len()) }",
        "func main(){ mut v: Vec<int> = [0,1]; s = &v[0..1]; drop(v); println(s[0]) }",
        "func main(){ v: Vec<int> = [0,1]; s = &v[0..1]; s[0] = 3 }",
        "func main(){ v: Vec<int> = [0,1]; s = &v[0..1]; a = s; println(a) }",
        "func<'a> bad(v: &'a Vec<int>) -> &'a [bool] { return &v[0..1] }\nfunc main(){}",
        "func<'a> bad(v: &'a Vec<int>) -> &'b [int] { return &v[0..1] }\nfunc main(){}",
        "func<'a> bad(v: &'a Vec<int>) -> &'a [int] { other: Vec<int> = [1]; return &other[0..1] }\nfunc main(){}",
        "func<'a> get(v: &'a Vec<bool>) -> &'a [bool] { return &v[0..1] }\nfunc main(){ n: Vec<int> = [0]; wrong = get(&n); println(wrong[0]) }",
    ] {
        let out=Project::new(source).run(&["check","--native","--target","linux-x86_64","main.mika"]);
        assert!(!out.status.success(),"{source} was accepted");
    }
}

#[test]
fn invalid_range_traps_at_construction_and_bad_index_stays_within_view() {
    for body in [
        "s = &v[4..4]; println(42)",
        "s = &v[2..1]; println(42)",
        "s = &v[-1..1]; println(42)",
        "s = &v[1..2]; println(s[1])",
        "s = &v[1..2]; println(s[-1])",
        "s = &v[1..1]; println(s[0])",
    ] {
        let p = Project::new(&format!("func main() {{ v: Vec<int> = [0,1,2]; {body} }}"));
        let out = p.run(&["run", "--owned", "main.mika"]);
        assert!(
            out.stdout.is_empty() && !out.status.success(),
            "{body}: {out:?}"
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("out of bounds"),
            "{body}: {out:?}"
        );
    }
}

#[test]
fn local_slice_evaluates_dynamic_endpoints_and_index_once() {
    let p=Project::new("func int one() { println(77); return 1 }\nfunc main() { v: Vec<int> = [12,34,56]; s = &v[one()..one()+2]; println(s[one()]) }");
    let out = p.run(&["run", "--owned", "main.mika"]);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(out.stdout, b"77\n77\n77\n56\n");
}
