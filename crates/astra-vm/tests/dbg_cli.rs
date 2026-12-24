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

fn assert_output(output: Output) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"),
        "tick\n42\n"
    );
    assert!(stderr.contains("dbg int = 41"), "{stderr}");
    assert!(stderr.contains("dbg str = \"x=41\""), "{stderr}");
    assert!(stderr.contains("dbg int = 9"), "{stderr}");
    assert!(stderr.contains("[line "), "{stderr}");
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
    assert_output(dir.call(&["run", "main.mika"]));
    let build = dir.call(&["build", "main.mika", "-o", "debug.ast"]);
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    fs::remove_file(dir.0.join("main.mika")).unwrap();
    assert_output(dir.call(&["run", "debug.ast"]));
}

#[test]
fn debug_is_rejected_without_io_or_on_compiled_backend() {
    let dir = Scratch::new();
    dir.write("pure.mika", "#[needs()]\nfunc main() { dbg!(7) }");
    let bad = dir.call(&["run", "pure.mika"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("capability io"));
    dir.write("native.mika", "func main() { dbg(7) }");
    let bad = dir.call(&[
        "check",
        "--native",
        "--target",
        "windows-x86_64",
        "native.mika",
    ]);
    assert!(!bad.status.success());
    assert!(
        String::from_utf8_lossy(&bad.stderr).contains("dbg is supported"),
        "{}",
        String::from_utf8_lossy(&bad.stderr)
    );
}
