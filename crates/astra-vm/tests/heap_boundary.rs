//! User-facing ownership checks for vectors transferred through calls.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);

impl Scratch {
    fn new(source: &str) -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astra-heap-call-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("main.mika");
        fs::write(&file, source).unwrap();
        Self(file)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0.parent().unwrap());
    }
}

fn astra(args: &[&str], source: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(args)
        .arg(source)
        .env("PATH", "")
        .output()
        .unwrap()
}

// Check both output targets even on hosts that cannot run either format.
const OWNERSHIP_CHECKS: &[&[&str]] = &[
    &["check", "--native", "--target", "linux-x86_64"],
    &["check", "--native", "--target", "windows-x86_64"],
    &["run", "--owned"],
];

fn ok(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

const GOOD: &str = r#"
func Vec<int> build(n: int) { return [n] }
func Vec<int> recurse(incoming: Vec<int>, depth: int) {
    if depth == 0 { return incoming }
    mut work = incoming
    work.push(depth)
    return recurse(work, depth - 1)
}
func Vec<int> choose(yes: bool, left: Vec<int>, right: Vec<int>) {
    return if yes { left } else { right }
}
func Vec<bool> keep(flags: Vec<bool>) { flags }
func int inspect(n: int, values: Vec<int>) { return n + values[0] }
func main() {
    mut values = recurse(build(7), 4)
    values = choose(true, values, build(5))
    let_view = &values;
    println(inspect(let_view[4], values))
    flags = keep([true])
    println(flags[0])
    for i in 0..22000 {
        build(i);
        drop(choose(true, build(i), build(i + 1)))
    }
}
"#;

#[test]
fn callee_drops_transferred_and_discarded_vectors_after_last_use() {
    let input = Scratch::new(GOOD);
    assert_eq!(ok(astra(&["run", "--owned"], &input.0)), b"8\ntrue\n");
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn aot_and_jit_move_the_same_owners_as_the_checked_vm() {
    let input = Scratch::new(GOOD);
    ok(astra(&["build", "--native"], &input.0));
    let native = input.0.with_extension("native");
    let run = Command::new(native).env_clear().output().unwrap();
    assert_eq!(ok(run), b"8\ntrue\n");
    #[cfg(feature = "jit")]
    assert_eq!(ok(astra(&["jit"], &input.0)), b"8\ntrue\n");
}

#[test]
fn transfers_reject_wrong_types_double_moves_aliases_and_nonlocal_exits() {
    let helpers = r#"
func Vec<int> source() { return [1] }
func Vec<int> send(v: Vec<int>) { return v }
func read2(a: Vec<int>, b: int) { println(a[0], b) }
func transfer2(a: Vec<int>, b: Vec<int>) { println(a[0], b[0]) }
"#;
    let cases = [
        (
            "v = source(); other = send(v); println(v[0])",
            "moved or dropped",
        ),
        ("v = source(); transfer2(v, v)", "moved or dropped"),
        ("v = source(); read2(v, v[0])", "moved or dropped"),
        ("v = source(); r = &v; read2(v, r[0])", "moved or dropped"),
        (
            "mut v = source(); r = &v; owned = send(v); v = source(); println(r[0])",
            "while borrowed",
        ),
        (
            "v = source(); r = &v; other = send(*r)",
            "loan cannot escape",
        ),
        (
            "v = source(); read2(v, { return; 0 })",
            "return inside a checked value block",
        ),
        (
            "transfer2(source(), { return; [1] })",
            "return inside a checked value block",
        ),
        (
            "other = send([1]); v: Vec<bool> = send(other)",
            "required element type",
        ),
        ("v: int = source()", "non-vector type"),
        (
            "v: Vec<bool> = [true]; other = send(v)",
            "same element type",
        ),
    ];
    for (body, why) in cases {
        let input = Scratch::new(&format!("{helpers}\nfunc main() {{ {body} }}"));
        for &args in OWNERSHIP_CHECKS {
            let out = astra(args, &input.0);
            let error = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success(), "{body}");
            assert!(error.contains(why), "{body}: {error}");
            assert!(out.stdout.is_empty(), "{body}");
        }
    }
    // Printing a vector shows its elements in native code.
    let input = Scratch::new(&format!("{helpers}\nfunc main() {{ println(source()) }}"));
    let out = astra(&["run", "--owned"], &input.0);
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot escape"));
    ok(astra(OWNERSHIP_CHECKS[0], &input.0));
}

#[test]
fn never_return_a_loan_or_an_unowned_public_handle() {
    for (source, why) in [
        (
            "func Vec<int> bad(v: Vec<int>) { r = &v; return *r }",
            "loan cannot escape",
        ),
        (
            "func Vec<int> bad(v: Vec<int>) { drop(v); return v }",
            "moved or dropped",
        ),
        ("func Vec<int> bad() { return }", "requires an owned vector"),
        (
            "func IO<Vec<int>> main() { return [1] }",
            "main cannot accept or return",
        ),
        ("func main(v: Vec<int>) {}", "main cannot accept or return"),
    ] {
        let input = Scratch::new(source);
        let out = astra(&["run", "--owned"], &input.0);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{source}");
        assert!(error.contains(why), "{source}: {error}");
    }
}

#[test]
fn shared_vector_parameters_reborrow_without_transferring_the_owner() {
    let source = include_str!("../../../examples/mikasa/borrowed-vec-functions.mika");
    let input = Scratch::new(source);
    assert_eq!(ok(astra(&["run", "--owned"], &input.0)), b"5\n5 2\ntrue\n");
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        ok(astra(&["build", "--native"], &input.0));
        let native = input.0.with_extension("native");
        let run = Command::new(native).env_clear().output().unwrap();
        assert_eq!(ok(run), b"5\n5 2\ntrue\n");
    }
    #[cfg(feature = "jit")]
    assert_eq!(ok(astra(&["jit"], &input.0)), b"5\n5 2\ntrue\n");
}

#[test]
fn rejects_write_move_escape_and_live_alias_through_a_shared_call() {
    let definitions = r#"
func int read(view: &Vec<int>, k: int) { return view[0] + k }
func int with_owned(view: &Vec<int>, owned: Vec<int>) { return view[0] + owned[0] }
func int together(a: &Vec<int>, b: &Vec<int>) { return a[0] + b[0] }
"#;
    let valid = Scratch::new(&format!(
        "{definitions}\nfunc main() {{ v: Vec<int> = [2]; println(together(&v, &v)) }}"
    ));
    assert_eq!(ok(astra(&["run", "--owned"], &valid.0)), b"4\n");
    let cases = [
        (
            "func main() { mut v: Vec<int> = [1]; println(read(&v, { v.push(2); 0 })) }",
            "while borrowed",
        ),
        (
            "func main() { v: Vec<int> = [1]; println(read(&v, { drop(v); 0 })) }",
            "while borrowed",
        ),
        (
            "func main() { v: Vec<int> = [1]; println(with_owned(&v, v)) }",
            "while borrowed",
        ),
        (
            "func main() { mut v: Vec<int> = [1]; loan = &mut v; println(read(&*loan, v[0])) }",
            "while borrowed",
        ),
        (
            "func main() { v: Vec<bool> = [true]; println(read(&v, 0)) }",
            "same element type",
        ),
        (
            "func write(v: &Vec<int>) { v[0] = 9 }",
            "shared vector parameter",
        ),
        (
            "func write(v: &Vec<int>) { r = &*v; r.push(2) }",
            "shared loan",
        ),
        (
            "func Vec<int> move_it(v: &Vec<int>) { return *v }",
            "loan cannot escape",
        ),
        ("func drop_it(v: &Vec<int>) { drop(v) }", "cannot escape"),
        (
            "func int write(v: &mut Vec<int>) { return 0 }",
            "must return void",
        ),
        ("func main(v: &Vec<int>) {}", "main cannot accept or return"),
    ];
    for (body, why) in cases {
        let source = Scratch::new(&format!("{definitions}\n{body}"));
        for &args in OWNERSHIP_CHECKS {
            let out = astra(args, &source.0);
            let error = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success(), "{body}");
            assert!(error.contains(why), "{body}: {error}");
            assert!(out.stdout.is_empty(), "{body}");
        }
    }
    // Native code lends a temporary vector to a shared parameter.
    let source = Scratch::new(&format!(
        "{definitions}\nfunc main() {{ println(read([1], 0)) }}"
    ));
    let out = astra(&["run", "--owned"], &source.0);
    assert!(String::from_utf8_lossy(&out.stderr).contains("needs &owner"));
    ok(astra(OWNERSHIP_CHECKS[0], &source.0));
}

#[test]
fn exclusive_calls_write_back_grown_replaced_and_recursively_borrowed_vectors() {
    let source = include_str!("../../../examples/mikasa/exclusive-vec-functions.mika");
    let input = Scratch::new(source);
    let expected = b"3004 2999 12 20\n42 43 5\ntrue\n";
    assert_eq!(ok(astra(&["run", "--owned"], &input.0)), expected);
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        ok(astra(&["build", "--native"], &input.0));
        let native = input.0.with_extension("native");
        let run = Command::new(native).env_clear().output().unwrap();
        assert_eq!(ok(run), expected);
    }
    #[cfg(feature = "jit")]
    assert_eq!(ok(astra(&["jit"], &input.0)), expected);
}

#[test]
fn exclusive_calls_reject_aliasing_moves_escapes_and_nonvoid_returns() {
    let helpers = r#"
func edit(v: &mut Vec<int>, count: int) { v.push(count) }
func mixed(v: &mut Vec<int>, view: &Vec<int>) { v.push(view[0]) }
func taking(v: &mut Vec<int>, other: Vec<int>) { v.push(other[0]) }
"#;
    let cases = [
        (
            "func main() { mut v: Vec<int> = [1]; edit(&mut v, v[0]) }",
            "while borrowed",
        ),
        (
            "func main() { mut v: Vec<int> = [1]; edit(&mut v, { edit(&mut v, 2); 0 }) }",
            "conflicting loan",
        ),
        (
            "func main() { mut v: Vec<int> = [1]; mixed(&mut v, &v) }",
            "conflicting loan",
        ),
        (
            "func main() { mut v: Vec<int> = [1]; taking(&mut v, v) }",
            "while borrowed",
        ),
        (
            "func main() { v: Vec<int> = [1]; edit(&mut v, 2) }",
            "immutable",
        ),
        (
            "func main() { mut v: Vec<int> = [1]; edit(&v, 2) }",
            "needs &mut owner",
        ),
        (
            "func main() { mut v: Vec<int> = [1]; edit([1], 2) }",
            "needs &mut owner",
        ),
        (
            "func main() { mut v: Vec<int> = [1]; r = &v; edit(r, 2) }",
            "mutably reborrow shared",
        ),
        (
            "func main() { mut v: Vec<int> = [1]; r = &v; edit(&mut v, 2); println(r[0]) }",
            "conflicting loan",
        ),
        ("func bad(v: &mut Vec<int>) { saved = *v }", "cannot escape"),
        ("func bad(v: &mut Vec<int>) { drop(*v) }", "cannot escape"),
        (
            "func bad(v: &mut Vec<int>, w: &mut Vec<int>) {}",
            "at most one",
        ),
        (
            "func int bad(v: &mut Vec<int>) { return v.len() }",
            "must return void",
        ),
        (
            "func main(v: &mut Vec<int>) {}",
            "main cannot accept or return",
        ),
    ];
    for (body, why) in cases {
        let source = Scratch::new(&format!("{helpers}\n{body}"));
        for &args in OWNERSHIP_CHECKS {
            let out = astra(args, &source.0);
            let error = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success(), "{body}");
            assert!(error.contains(why), "{body}: {error}");
            assert!(out.stdout.is_empty(), "{body}");
        }
    }
}

#[test]
fn inferred_call_loans_preserve_writeback_and_actual_order() {
    let src = r#"
func flip(v: &mut bool) { *v = !*v }
func int read(x: &int) { return *x }
func push(v: &mut Vec<int>, n: int) { v.push(n) }
func int first(v: &Vec<int>) { return v[0] }
func main() {
    mut flag = false
    flip(flag)
    println(flag)
    mut xs: Vec<int> = [3]
    n = 9
    push(xs, read(n))
    println(first(xs) + xs[1])
}"#;
    let input = Scratch::new(src);
    let expected = b"true\n12\n";
    assert_eq!(ok(astra(&["run", "--owned"], &input.0)), expected);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    {
        let exe = input.0.with_extension("exe");
        ok(astra(
            &["build", "--native", "-o", exe.to_str().unwrap()],
            &input.0,
        ));
        assert_eq!(
            ok(Command::new(exe).env("PATH", "").output().unwrap()),
            expected
        );
        #[cfg(feature = "jit")]
        assert_eq!(ok(astra(&["jit"], &input.0)), expected);
    }
}

#[test]
fn inferred_call_loans_never_weaken_ownership() {
    let helpers = "func edit(x: &mut int, y: &int) { *x = *y }\nfunc int see(x: &int) { return *x }\nfunc push(v: &mut Vec<int>, n: int) { v.push(n) }";
    for body in [
        "mut n = 3; edit(n,n)",
        "n = 3; edit(n,n)",
        "mut n = 3; r = &n; edit(n, n); println(*r)",
        "println(see(1 + 2))",
        "x = false; println(see(x))",
        "v: Vec<int> = [1]; push(v, 2)",
        "mut v: Vec<int> = [1]; push(v, v[0])",
        "mut v: Vec<bool> = [true]; push(v, 1)",
        "v: Vec<int> = [2]; println(see(v))",
        "mut v: Vec<int> = [1]; drop(v); push(v, 1)",
    ] {
        let p = Scratch::new(&format!("{helpers}\nfunc main() {{ {body} }}"));
        for args in OWNERSHIP_CHECKS {
            assert!(
                !astra(args, &p.0).status.success(),
                "{args:?} accepted {body}"
            );
        }
        #[cfg(feature = "jit")]
        assert!(
            !astra(&["jit"], &p.0).status.success(),
            "jit accepted {body}"
        );
    }
}
