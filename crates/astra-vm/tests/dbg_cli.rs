//! Exercise source, capability gates, and serialized bytecode through Astra.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-dbg-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
    fn call(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
    fn write(&self, name: &str, source: &str) {
        fs::write(self.0.join(name), source).unwrap();
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn assert_output(output: Output, source: bool) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"),
        "tick\n42\n"
    );
    assert!(stderr.contains("dbg int = 41"), "{stderr}");
    assert!(stderr.contains("dbg str = \"x=41\""), "{stderr}");
    assert!(stderr.contains("dbg int = 9"), "{stderr}");
    if source {
        assert!(stderr.contains("[line 9] dbg int = 41"), "{stderr}");
    } else {
        // Bytecode does not retain source, so no fabricated line markers.
        assert!(!stderr.contains("[line "), "{stderr}");
    }
}

#[test]
fn debug_is_value_preserving_stderr_on_source_and_bytecode() {
    let dir = Scratch::new();
    dir.write(
        "main.mika",
        r#"
#[needs(io)]
func int tick(n: int) {
    println("tick")
    return n + 1
}
#[needs(io)]
func main() {
    x = dbg(tick(40))
    println(x + 1)
    dbg("x=$x")
    dbg!(x, 9)
    dbg()
}
"#,
    );
    assert_output(dir.call(&["run", "main.mika"]), true);
    let build = dir.call(&["build", "main.mika", "-o", "debug.ast"]);
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    fs::remove_file(dir.0.join("main.mika")).unwrap();
    assert_output(dir.call(&["run", "debug.ast"]), false);
}

const SCALAR_DEBUG: &str = r#"
#[needs(io)]
func int tick() {
    eprintln("tick")
    return 40
}
#[needs(io)]
func main() {
    x = dbg(dbg!(tick()) + 1)
    println(x + 1)
    flag = dbg(x == 41)
    println(flag)
    text = dbg("hello")
    println(text)
    dbg(dbg())
}
"#;

fn assert_compiled_output(output: Output) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"),
        "42\ntrue\nhello\n"
    );
    // The operand's side effect occurs only once and before either dbg.
    assert_eq!(stderr.matches("tick").count(), 1, "{stderr}");
    let tick = stderr.find("tick").unwrap();
    let inner = stderr.find("dbg int = 40").unwrap();
    let outer = stderr.find("dbg int = 41").unwrap();
    let flag = stderr.find("dbg bool = true").unwrap();
    let text = stderr.find("dbg str = hello").unwrap();
    assert!(
        tick < inner && inner < outer && outer < flag && flag < text,
        "{stderr}"
    );
    assert!(stderr.contains("dbg unit = ()"), "{stderr}");
    assert_eq!(stderr.lines().count(), 7, "{stderr}");
}

#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
#[test]
fn native_debug_runs_in_the_emitted_executable_without_a_toolchain() {
    let dir = Scratch::new();
    dir.write("native.mika", SCALAR_DEBUG);
    let target = if cfg!(windows) {
        "windows-x86_64"
    } else {
        "linux-x86_64"
    };
    let executable = if cfg!(windows) {
        "debug.exe"
    } else {
        "debug-program"
    };
    let result = dir.call(&[
        "build",
        "--native",
        "--target",
        target,
        "native.mika",
        "-o",
        executable,
    ]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let binary = dir.0.join(executable);
    assert!(fs::read(&binary).unwrap().starts_with(if cfg!(windows) {
        b"MZ".as_slice()
    } else {
        b"\x7fELF".as_slice()
    }));
    fs::remove_file(dir.0.join("native.mika")).unwrap();
    // The OS loads the PE/ELF directly; no VM, JIT, rustc or cargo.
    assert_compiled_output(
        Command::new(binary)
            .current_dir(&dir.0)
            .env("PATH", dir.0.join("no-tools"))
            .output()
            .unwrap(),
    );
}

#[cfg(feature = "jit")]
#[test]
fn jit_debug_uses_the_checked_scalar_output_path() {
    let dir = Scratch::new();
    dir.write("jit.mika", SCALAR_DEBUG);
    assert_compiled_output(dir.call(&["jit", "jit.mika"]));
}

#[test]
fn debug_requires_io_and_compiled_backend_rejects_tuples_and_handles() {
    let dir = Scratch::new();
    dir.write("pure.mika", "#[needs()]\nfunc main() { dbg!(7) }");
    let bad = dir.call(&["run", "pure.mika"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("capability io"));
    let native_check =
        |file: &str| dir.call(&["check", "--native", "--target", "windows-x86_64", file]);
    let bad = native_check("pure.mika");
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("capability io"));
    dir.write(
        "pure_type.mika",
        "func f() -> Pure<int> { return dbg(7) }\nfunc main() {}",
    );
    let bad = native_check("pure_type.mika");
    assert!(!bad.status.success());
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("Pure function"),
        "{}",
        String::from_utf8_lossy(&bad.stderr)
    );
    dir.write("tuple.mika", "func main() { dbg(7, 8) }");
    let bad = native_check("tuple.mika");
    assert!(!bad.status.success());
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("tuple results are not supported"),
        "{}",
        String::from_utf8_lossy(&bad.stderr)
    );
    dir.write("vec.mika", "func main() { xs = [1, 2]; dbg(xs) }");
    let bad = native_check("vec.mika");
    assert!(
        !bad.status.success(),
        "native must not print an opaque owner handle"
    );
}

#[test]
fn native_debug_preserves_integer_contract_bounds() {
    let dir = Scratch::new();
    dir.write(
        "bounds.mika",
        "func IntRange<0, 10> f() { return dbg(7) }\nfunc main() { println(f()) }",
    );
    let checked = dir.call(&[
        "check",
        "--native",
        "--target",
        "windows-x86_64",
        "bounds.mika",
    ]);
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
}
