//! Real class programs through interpreted, checked, JIT and machine-code entry points.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mikasa-inheritance-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn write(&self, name: &str, source: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, source).unwrap();
        path
    }
    fn astra(&self, args: &[&str], file: &Path) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args(args)
            .arg(file)
            .output()
            .unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn expect_output(output: Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "42\n41\n2\n84\n41\n12\n9\n"
    );
}
#[test]
fn concrete_inheritance_runs_on_all_native_backends() {
    let scratch = Scratch::new();
    let file = scratch.write(
        "inheritance.mika",
        include_str!("../../../examples/mikasa/inheritance.mika"),
    );
    expect_output(scratch.astra(&["run"], &file));
    expect_output(scratch.astra(&["run", "--owned"], &file));
    #[cfg(feature = "jit")]
    expect_output(scratch.astra(&["jit"], &file));
    let exe = scratch.0.join(if cfg!(windows) {
        "program.exe"
    } else {
        "program"
    });
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .current_dir(&scratch.0)
        .args(["native"])
        .arg(&file)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    expect_output(Command::new(exe).env("PATH", "").output().unwrap());
}
#[test]
fn rejects_inheritance_violations_before_execution() {
    let scratch = Scratch::new();
    for (source, expected) in [
        ("class A { final int value() { return 1 } } class B extends A { override int value() { return 2 } } func main() {}","final method"),
        ("interface I { int value(); } class A implements I { x:int } func main() {}","does not implement"),
        ("class A extends B { x:int } class B extends A { y:int } func main() {}","cycle"),
        ("abstract class A { abstract int value(); } class B extends A { x:int } func main() {}","must implement abstract method"),
        ("abstract class A { x:int } func main() { a = A { x: 1 } }","cannot instantiate abstract"),
    ] {
        let file=scratch.write("bad.mika",source);
        for mode in [&["run"][..],&["run","--owned"][..],&["check","--native"][..]]{
            let result=scratch.astra(mode,&file);
            assert!(!result.status.success(),"{mode:?}: {source}");
            assert!(String::from_utf8_lossy(&result.stderr).contains(expected),"{mode:?}: {:?}",result);
        }
    }
}
