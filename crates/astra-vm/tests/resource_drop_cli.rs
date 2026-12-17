//! Real checked CLI coverage for deterministic local scalar resources.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const RESOURCE: &str = r#"
struct Resource { id: i64, ready: bool }
impl Drop for Resource {
    func void drop(&mut self) {
        println("drop {} {}", self.id, self.ready)
    }
}
"#;
const FLOW: &str = include_str!("../../../examples/mikasa/resource-drop.mika");
const EXPECTED: &[u8] =
    b"drop 11 false\ndrop 10 true\n111\ndrop 20 true\ndrop 21 false\ndrop 0 true\ndrop 1 true\n31\ndrop 31 true\n30\ndrop 30 false\n";

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-resource-drop-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }

    fn put(&self, source: &str) {
        fs::write(self.0.join("main.mika"), source).unwrap();
    }

    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-external-tools"))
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

fn ok(out: Output, expected: &[u8]) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, expected);
}

fn fail(out: Output, expected: &str) {
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    let message = String::from_utf8_lossy(&out.stderr);
    assert!(message.contains(expected), "{message}");
}

#[test]
fn resources_drop_once_on_lexical_exit_early_return_and_loop_exit() {
    let dir = Project::new();
    dir.put(FLOW);
    fail(
        dir.cli(&["run", "main.mika"]),
        "custom Drop requires astra run --owned",
    );
    ok(dir.cli(&["run", "--owned", "main.mika"]), EXPECTED);
    #[cfg(feature = "jit")]
    ok(
        dir.cli(&["jit", "main.mika", "--repeat", "2"]),
        &EXPECTED.repeat(2),
    );
    let built = dir.cli(&[
        "native",
        "--target",
        "windows-x86_64",
        "main.mika",
        "-o",
        "checked.exe",
    ]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
}

#[test]
fn native_resource_executable_no_longer_needs_source_vm_or_toolchain() {
    let dir = Project::new();
    dir.put(FLOW);
    let name = if cfg!(windows) {
        "run.exe"
    } else {
        "run-native"
    };
    let built = dir.cli(&["native", "main.mika", "-o", name]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    fs::remove_file(dir.0.join("main.mika")).unwrap();
    let native = Command::new(dir.0.join(name))
        .env("PATH", dir.0.join("no-external-tools"))
        .output()
        .unwrap();
    ok(native, EXPECTED);
}

#[test]
fn moves_escapes_double_drop_and_implicit_capabilities_fail_closed() {
    let dir = Project::new();
    for (body, reason) in [
        ("b = a; println(b.id);", "cannot move"),
        ("println(a);", "cannot move"),
        ("drop(a); drop(a);", "already dropped"),
        ("drop(a); println(a.id);", "use of dropped resource"),
        ("if true { drop(a); }", "declaring statement scope"),
        ("a.id = 4;", "read-only"),
    ] {
        dir.put(&format!(
            "{RESOURCE}\nfunc main() {{ a = Resource {{ id: 1, ready: true }}; {body} }}"
        ));
        fail(dir.cli(&["run", "--owned", "main.mika"]), reason);
    }
    dir.put(&format!(
        "{RESOURCE}\n#[needs()]\nfunc main() {{ a = Resource {{ id: 1, ready: true }} }}"
    ));
    fail(
        dir.cli(&["check", "--native", "main.mika"]),
        "implicit Drop effects",
    );
    dir.put(&format!("{RESOURCE}\nfunc test() -> Pure<int> {{ a = Resource {{ id: 1, ready: true }}; return a.id; }}\nfunc main() {{ println(test()); }}"));
    fail(dir.cli(&["check", "--native", "main.mika"]), "Pure");
    dir.put(&format!(
        "{}\nfunc main() {{ }}",
        RESOURCE.replace("&mut self", "&self")
    ));
    fail(
        dir.cli(&["check", "--native", "main.mika"]),
        "func void drop(&mut self)",
    );
}

#[test]
fn result_propagation_exits_once_with_payload_and_lexical_cleanup() {
    let dir = Project::new();
    let source = include_str!("../../../examples/mikasa/result-propagation.mika");
    dir.put(source);
    let expected = b"after 42\ndrop 2\ndrop 1\n42\ndrop 2\ndrop 1\n-777\n";
    ok(dir.cli(&["run", "--owned", "main.mika"]), expected);
    #[cfg(feature = "jit")]
    ok(
        dir.cli(&["jit", "main.mika", "--repeat", "2"]),
        &expected.repeat(2),
    );
    let exe = if cfg!(windows) {
        "result.exe"
    } else {
        "result"
    };
    let built = dir.cli(&["native", "main.mika", "-o", exe]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    ok(Command::new(dir.0.join(exe)).output().unwrap(), expected);
    for (bad, msg) in [
        (source.replace("Err(n)", "Err(true)"), "requires Int"),
        (
            source.replace("Result<bool,int>", "Result<bool,bool>"),
            "same error type",
        ),
        (
            source.replace("Err(reason) => reason", "Ok(_) => 4"),
            "one unguarded arm",
        ),
        (source.replace("Err(n)", "[1,n]"), "expected Ok(payload)"),
        (
            source.replace("value = leaf(owned[0])?", "value = n?"),
            "? requires a typed Result",
        ),
    ] {
        dir.put(&bad);
        fail(dir.cli(&["run", "--owned", "main.mika"]), msg);
        fail(dir.cli(&["check", "--native", "main.mika"]), msg);
    }
}

#[test]
fn result_operands_preserve_order_errors_and_cleanup() {
    let dir = Project::new();
    let source = include_str!("../../../examples/mikasa/result-operands.mika");
    let expected = b"visit 1\ncheck 2\nvisit 2\ncheck 5\ncheck 15\ndrop 7\n1\nvisit 1\ncheck -9\ndrop 7\n-9\nvisit 1\ncheck 2\nvisit 2\ncheck -8\ndrop 7\n-8\n0\n1\ncheck -4\n-4\n";
    dir.put(source);
    ok(dir.cli(&["run", "--owned", "main.mika"]), expected);
    #[cfg(feature = "jit")]
    ok(dir.cli(&["jit", "main.mika"]), expected);
    let exe = if cfg!(windows) { "order.exe" } else { "order" };
    let built = dir.cli(&["native", "main.mika", "-o", exe]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    ok(Command::new(dir.0.join(exe)).output().unwrap(), expected);
    for (bad, diagnostic) in [
        (
            source.replace("checked(-4)? == 0", "checked(-4)?"),
            "requires Bool",
        ),
        (
            source.replace("Result<bool,int>", "Result<bool,bool>"),
            "same error type",
        ),
        (
            source.replace("checked(b)?", "b?"),
            "? requires a typed Result",
        ),
    ] {
        dir.put(&bad);
        fail(dir.cli(&["run", "--owned", "main.mika"]), diagnostic);
        fail(dir.cli(&["check", "--native", "main.mika"]), diagnostic);
    }
}
