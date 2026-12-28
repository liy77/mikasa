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
    check_backends(SOURCE, EXPECTED);
}

#[test]
fn a_return_type_after_the_name_is_refused() {
    let old = SOURCE.replace(
        "func<'a> &'a [int] middle(src: &'a Vec<int>, lo: usize, hi: usize)",
        "func<'a> middle(src: &'a Vec<int>, lo: usize, hi: usize) -> &'a [int]",
    );
    assert_ne!(old, SOURCE);
    let out = Project::new(&old).run(&["run", "--owned", "main.mika"]);
    assert!(!out.status.success(), "{out:?}");
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(said.contains("func &'a [int] middle(...)"), "{said}");
}

#[test]
fn prefix_slice_cannot_escape_a_local_vector() {
    let source = "func<'a> &'a [int] bad(v: &'a Vec<int>) { local: Vec<int> = [2]; return &local[0..1] }\nfunc main() {}";
    let out =
        Project::new(source).run(&["check", "--native", "--target", "linux-x86_64", "main.mika"]);
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{out:?}");
    assert!(
        error.contains("input") || error.contains("parameter"),
        "{error}"
    );
    assert!(!error.contains("expected function name"), "{error}");
}

fn check_backends(source: &str, expected: &[u8]) {
    let p = Project::new(source);
    let owned = p.run(&["run", "--owned", "main.mika"]);
    assert!(owned.status.success(), "{owned:?}");
    assert_eq!(owned.stdout, expected);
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
        assert_eq!(native.stdout, expected);
        #[cfg(feature = "jit")]
        {
            let jit = p.run(&["jit", "main.mika"]);
            assert!(jit.status.success(), "{jit:?}");
            assert_eq!(jit.stdout, expected);
        }
    }
    let artifact = p.run(&["build", "--owned", "main.mika", "-o", "frozen.ast"]);
    assert!(artifact.status.success(), "{artifact:?}");
    fs::remove_file(p.0.join("main.mika")).unwrap();
    let package = p.run(&["run", "--owned", "frozen.ast"]);
    assert!(package.status.success(), "{package:?}");
    assert_eq!(package.stdout, expected);
}

#[test]
fn illegal_slice_programs_do_not_pass_native_check() {
    for source in [
        "func main(){ mut v: Vec<int> = [0,1]; s = &v[0..1]; v.push(2); println(s.len()) }",
        "func main(){ mut v: Vec<int> = [0,1]; s = &v[0..1]; drop(v); println(s[0]) }",
        "func main(){ v: Vec<int> = [0,1]; s = &v[0..1]; s[0] = 3 }",
        "func main(){ v: Vec<int> = [0,1]; s = &v[0..1]; a = s; println(a) }",
        "func<'a> &'a [bool] bad(v: &'a Vec<int>) { return &v[0..1] }\nfunc main(){}",
        "func<'a> &'b [int] bad(v: &'a Vec<int>) { return &v[0..1] }\nfunc main(){}",
        "func<'a> &'a [int] bad(v: &'a Vec<int>) { other: Vec<int> = [1]; return &other[0..1] }\nfunc main(){}",
        "func<'a> &'a [bool] get(v: &'a Vec<bool>) { return &v[0..1] }\nfunc main(){ n: Vec<int> = [0]; wrong = get(&n); println(wrong[0]) }",
        "func<'a> &'a [int] bad(v: &'a Vec<int>, n: bool) { return &v[0..n] }\nfunc main(){}",
        "func<'a> &'a [int] bad(v: &'a Vec<int>, other: &'a Vec<int>, n: int) { return &other[0..n] }\nfunc main(){}",
        "func<'a> &'a [int] bad(v: &'a Vec<int>, n: int) { return &v[0..outside] }\nfunc main(){}",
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

#[test]
fn positional_projection_arguments_are_evaluated_once_in_source_order() {
    check_backends(
        r#"
func int mark(n: int) { println(n); return n }
func<'a> &'a [bool] window(hi: int, src: &'a Vec<bool>, unused: int, lo: int) {
    return &src[lo..hi]
}
func<'a> &'a [bool] empty(src: &'a Vec<bool>, pos: int) { return &src[pos..pos] }
func main() {
    mut flags: Vec<bool> = [false,true,false]
    part = window(mark(3), &flags, mark(9), mark(1))
    println(part[0])
    println(part.len())
    at_end = empty(&flags, mark(3))
    println(at_end.is_empty())
    flags.push(true)
    println(flags.len())
}
"#,
        b"3\n9\n1\ntrue\n2\n3\ntrue\n4\n",
    );
}

#[test]
fn dynamic_projection_checks_bounds_at_construction() {
    for args in ["-1, 1", "2, 1", "0, 4"] {
        let p = Project::new(&format!("func<'a> &'a [int] cut(v: &'a Vec<int>, lo: int, hi: int) {{ return &v[lo..hi] }}\nfunc main() {{ v: Vec<int> = [1,2,3]; part = cut(&v, {args}); println(42) }}"));
        let out = p.run(&["run", "--owned", "main.mika"]);
        assert!(
            !out.status.success()
                && out.stdout.is_empty()
                && String::from_utf8_lossy(&out.stderr).contains("out of bounds"),
            "{out:?}"
        );
    }
}

#[test]
fn dynamic_projection_preserves_call_types_and_loan_restrictions() {
    let cut = "func<'a> &'a [int] cut(v: &'a Vec<int>, n: int, unused: int) { return &v[0..n] }";
    for body in [
        "part = cut(&v, 2, false)", // unused arguments are still checked
        "part = cut(&v, true, 0)",
        "part = cut(&v, 2)",
        "part = cut([1,2,3], 2, 0)",
        "part = cut(&v, consume(v), 0)",
        "part = cut(v, 1, 0); drop(v); println(part.len())",
        "part = cut(&v, 1, 0); v.push(4); println(part.len())",
    ] {
        let p = Project::new(&format!("{cut}\nfunc int consume(v: Vec<int>) {{ return v.len() }}\nfunc main() {{ mut v: Vec<int> = [1,2,3]; {body} }}"));
        let out = p.run(&["check", "--native", "--target", "linux-x86_64", "main.mika"]);
        assert!(!out.status.success(), "accepted: {body}");
    }
}

#[test]
fn elided_lifetime_borrows_the_same_input_on_checked_backends() {
    check_backends(
        include_str!("../../../examples/mikasa/inferred-window.mika"),
        b"20\n2\n5\n",
    );
}

#[test]
fn elided_slice_cannot_guess_an_owner_escape_a_local_or_outlive_a_move() {
    let cut = "func &[int] cut(src: &Vec<int>) { return &src[0..1] }";
    for source in [
        "func &[int] cut(a: &Vec<int>, b: &Vec<int>) { return &a[0..1] }\nfunc main() {}".to_owned(),
        "func &[int] cut(a: &Vec<int>) { local: Vec<int> = [42]; return &local[0..1] }\nfunc main() {}".to_owned(),
        "func &[int] cut(a: Vec<int>) { return &a[0..1] }\nfunc main() {}".to_owned(),
        "func &[int] cut(a: &Vec<bool>) { return &a[0..1] }\nfunc main() {}".to_owned(),
        format!("{cut}\nfunc main() {{ mut a: Vec<int> = [2]; v = cut(&a); a.push(3); println(v[0]) }}"),
        format!("{cut}\nfunc main() {{ a: Vec<int> = [2]; v = cut(&a); drop(a); println(v[0]) }}"),
    ] {
        let p = Project::new(&source);
        for args in [vec!["check", "--native", "main.mika"], vec!["run", "--owned", "main.mika"]] {
            let out = p.run(&args);
            assert!(!out.status.success(), "{args:?} accepted: {source}");
            assert!(out.stdout.is_empty(), "{out:?}");
        }
        #[cfg(feature = "jit")]
        {
            let out = p.run(&["jit", "main.mika"]);
            assert!(!out.status.success(), "jit accepted: {source}");
        }
    }
}

#[test]
fn elided_boolean_slice_can_reuse_explicit_sole_input_region() {
    let src = "func<'origin> &[bool] head(flags: &'origin Vec<bool>) { return &flags[0..1] }\nfunc main() { flags: Vec<bool> = [true,false]; view = head(&flags); println(view[0]) }";
    check_backends(src, b"true\n");
}

const CHOOSE: &str = r#"
func &[int] choose(lo: int, a: &Vec<int>, flag: bool, b: &Vec<int>, hi: int) {
    if flag { return &a[lo..hi] } else { return &b[0..1] }
}
"#;

#[test]
fn conditional_projection_checks_only_the_chosen_range_on_all_checked_backends() {
    check_backends(
        &format!(
            r#"{CHOOSE}
func int mark(x: int) {{ println(x); return x }}
func bool flag(x: bool) {{ println(x); return x }}
func main() {{
    mut a: Vec<int> = [3,4,5]
    mut b: Vec<int> = [80]
    first = choose(mark(1), &a, flag(true), &b, mark(3))
    println(first[mark(1)])
    println(first.len())
    second = choose(mark(10), &a, flag(false), &b, mark(20))
    println(second[0])
    a.push(1)
    b.push(2)
    println(a.len())
    println(b.len())
}}
"#
        ),
        b"1\ntrue\n3\n1\n5\n2\n10\nfalse\n20\n80\n4\n2\n",
    );
}

#[test]
fn conditional_projection_locks_each_possible_origin_until_last_use() {
    for change in ["a.push(3)", "b.push(4)", "drop(a)", "drop(b)"] {
        let p = Project::new(&format!(
            r#"{CHOOSE}
func main() {{ mut a: Vec<int> = [1]; mut b: Vec<int> = [2]; s = choose(0, &a, true, &b, 1); {change}; println(s.len()) }}"#
        ));
        let out = p.run(&["check", "--native", "main.mika"]);
        assert!(!out.status.success(), "accepted {change}");
    }
    let p = Project::new(&format!(
        r#"{CHOOSE}
func main() {{ a: Vec<int> = [1]; b: Vec<int> = [2]; s = choose(0, &a, true, &b, 2); println(s.len()) }}"#
    ));
    let out = p.run(&["run", "--owned", "main.mika"]);
    assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("out of bounds"),
        "{out:?}"
    );
}

#[test]
fn conditional_projection_refuses_temporary_and_nonshared_origins() {
    for declaration in [
        "func &[int] cut(a: &Vec<int>, b: &Vec<int>, flag: bool) { if flag { return &a[0..1] } else { tmp: Vec<int> = [2]; return &tmp[0..1] } }",
        "func &[int] cut(a: &Vec<int>, b: &mut Vec<int>, flag: bool) { if flag { return &a[0..1] } else { return &b[0..1] } }",
        "func &[int] cut(a: &Vec<int>, b: &Vec<bool>, flag: bool) { if flag { return &a[0..1] } else { return &b[0..1] } }",
        "func &[int] cut(a: &Vec<int>, b: &Vec<int>, flag: bool) { if flag { return &a[0..1] } else { return &a[0..1] } }",
    ] {
        let p = Project::new(&format!("{declaration}\nfunc main() {{}}"));
        let out = p.run(&["check", "--native", "main.mika"]);
        assert!(!out.status.success(), "accepted {declaration}");
    }
    let p = Project::new(&format!("{CHOOSE}\nfunc main() {{ b: Vec<int> = [2]; s = choose(0, &[1], true, &b, 1); println(s.len()) }}"));
    let out = p.run(&["check", "--native", "main.mika"]);
    assert!(!out.status.success(), "accepted temporary shared vector");
}
