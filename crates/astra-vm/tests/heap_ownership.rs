//! Owned vectors are checked before either emitting a native binary or
//! running the opt-in VM. These are user-source tests, not synthetic IR.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "astra-heap-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn put(&self, name: &str, src: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, src).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn astra(args: &[&str], path: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(args)
        .arg(path)
        .env("PATH", "")
        .output()
        .unwrap()
}

fn ok(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

#[test]
fn checked_vm_and_native_match_movements_and_control_exits() {
    let dir = Scratch::new();
    let source = dir.put(
        "owned.mika",
        r#"
func int trace(n: int) { println(n); return n }
func int replace(flag: bool) {
    mut current: Vec<int> = [trace(1), trace(2)]
    if flag {
        moved = current
        println(moved[0])
        drop(moved)
    } else {
        current[1] = trace(3)
    }
    current = [42]
    return current[0]
}
func int early(i: int) {
    here: Vec<int> = [i]
    return here[0]
}
func main() {
    println(replace(true))
    println(replace(false))
    mut live: Vec<int> = [9]
    let_view = &mut live;
    let_view.push(7)
    println(let_view.pop().unwrap())
    println(live.len())
    mut last = 0
    for i in 0..17000 {
        local: Vec<int> = [i]
        last = early(local[0])
        if i < 16999 { continue }
        println(last)
        break
    }
    mut lights: Vec<bool> = Vec::new()
    lights.push(false)
    lights[0] = true
    println(lights[0], lights.is_empty())
}
"#,
    );
    let expected = b"1\n2\n1\n42\n1\n2\n3\n42\n7\n1\n16999\ntrue false\n";
    assert_eq!(ok(astra(&["run", "--owned"], &source)), expected);
    ok(astra(&["build", "--native"], &source));
    let executable = source.with_extension("native");
    let output = Command::new(executable).env_clear().output().unwrap();
    assert_eq!(ok(output), expected);
    #[cfg(feature = "jit")]
    assert_eq!(ok(astra(&["jit"], &source)), expected);
}

#[test]
fn rejects_use_after_move_drop_conflicts_and_leaking_loans() {
    let dir = Scratch::new();
    let cases = [
        (
            "mut v: Vec<int> = [1]; moved = v; println(v[0])",
            "moved or dropped",
        ),
        (
            "mut v: Vec<int> = [1]; drop(v); drop(v)",
            "moved or dropped",
        ),
        (
            "mut v: Vec<int> = [1]; if true { moved = v }; println(v[0])",
            "moved or dropped",
        ),
        (
            "mut v: Vec<int> = [1]; for i in 0..2 { moved = v }",
            "loop backedge",
        ),
        (
            "mut v: Vec<int> = [1]; loop { drop(v); continue }",
            "loop backedge",
        ),
        ("v: Vec<int> = [1]; r = &mut v; println(r[0])", "immutable"),
        (
            "mut v: Vec<int> = [1]; r = &v; v.push(7); println(r[0])",
            "while borrowed",
        ),
        ("mut v: Vec<int> = [1]; r = &v; r.push(7)", "shared loan"),
        (
            "mut v: Vec<int> = [1]; r = &mut v; s = &mut v; println(r[0])",
            "conflicting loan",
        ),
        (
            "mut v: Vec<int> = [1]; r = &mut v; escaped = r",
            "cannot escape",
        ),
        (
            "mut v: Vec<int> = [1]; r = &v; escaped = *r",
            "cannot escape",
        ),
        (
            "mut v: Vec<int> = [1]; v.push({ drop(v); 9 })",
            "while evaluating its operands",
        ),
        (
            "mut v: Vec<int> = [1]; drop(v); println(v.len())",
            "moved or dropped",
        ),
        (
            "v: Vec<int> = [1]; escaped = v.pop()",
            "pop() as a statement",
        ),
        (
            "mut v: Vec<int> = [1]; { mut v: Vec<int> = [2] }; println(v[0])",
            "cannot shadow",
        ),
        (
            "mut v: Vec<int> = [1]; __astra_vec_drop(v)",
            "reserved compiler",
        ),
        (
            "v: Vec<int> = [1, { return; 0 }]",
            "return inside a checked value block",
        ),
    ];
    for (body, why) in cases {
        let src = dir.put("rejected.mika", &format!("func main() {{ {body} }}"));
        // Native AOT also takes `pop()` as a value and block shadowing, like the
        // ordinary VM.
        let extended = matches!(why, "pop() as a statement" | "cannot shadow");
        for cmd in [["check", "--native"], ["run", "--owned"]] {
            if extended && cmd[0] == "check" {
                continue;
            }
            let result = astra(&cmd, &src);
            let err = String::from_utf8_lossy(&result.stderr);
            assert!(!result.status.success(), "{body}");
            assert!(err.contains(why), "{body}: {err}");
            assert!(result.stdout.is_empty(), "{body}");
        }
    }
}

#[test]
fn vector_bounds_and_owned_artifact_are_fail_closed() {
    let dir = Scratch::new();
    let source = dir.put(
        "bad-index.mika",
        "func main() { v: Vec<int> = [1]; println(v[-1]) }",
    );
    let result = astra(&["run", "--owned"], &source);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("vector index out of bounds"));
    ok(astra(&["build"], &source));
    let result = astra(&["run", "--owned"], &source.with_extension("ast"));
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("bytecode artifact"));
    let artifact = source.with_extension("ast");
    fs::copy(artifact, &source).unwrap();
    let result = astra(&["run", "--owned"], &source);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("bytecode artifact"));
}
