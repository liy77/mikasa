//! Run the same source-only standard-library examples on the actual backends.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Project(PathBuf);
impl Project {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mikasa-native-stdlib-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("properties.kson"),
            "name = 'native_stdlib_test'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        fs::write(path.join("main.mika"), source).unwrap();
        Self(path)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("CFORGE_TARGET")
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
fn stdout(out: Output) -> String {
    assert!(
        out.status.success(),
        "status={} stdout={} stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}
fn routes(source: &str, expected: &str) {
    let project = Project::new(source);
    assert_eq!(stdout(project.run(&["vm", "run", "main.mika"])), expected);
    stdout(project.run(&["vm", "build", "main.mika"]));
    assert_eq!(stdout(project.run(&["vm", "run", "main.ast"])), expected);
    stdout(project.run(&["build", "--backend", "rust", "main.mika"]));
    let output = Command::new("cargo")
        .current_dir(project.0.join("dist/rust"))
        .env("CARGO_TARGET_DIR", project.0.join("rust-target"))
        .env_remove("CARGO_BUILD_TARGET")
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert_eq!(stdout(output), expected);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    ))]
    {
        let target = if cfg!(windows) {
            "windows-x86_64"
        } else {
            "linux-x86_64"
        };
        let exe = if cfg!(windows) {
            "standalone.exe"
        } else {
            "standalone"
        };
        stdout(project.run(&[
            "vm",
            "build",
            "main.mika",
            "--native",
            "--target",
            target,
            "-o",
            exe,
        ]));
        let output = Command::new(project.0.join(exe))
            .current_dir(&project.0)
            .output()
            .unwrap();
        assert_eq!(stdout(output), expected);
    }
    #[cfg(feature = "jit")]
    {
        assert_eq!(stdout(project.run(&["jit", "main.mika"])), expected);
    }
}
#[test]
fn memory_alloc_pointer_free_operations_are_standalone() {
    routes(
        include_str!("../examples/mikasa/native-memory.mika"),
        &"true\n".repeat(45),
    );
}

#[test]
fn bits_iter_collections_are_native_not_host_imports() {
    routes(include_str!("../examples/mikasa/native-collections-bits.mika"),
        "64\n64\n1\n3\ntrue\nfalse\n1\n-1\n-9223372036854775808\n9223372036854775807\n4\n2\n2\n-1\ntrue\nfalse\n-4\n8\n-4 0 2 8 8\n3\ntrue\n2\nfalse\n4\n8 2 0 -4\ntrue\n-1\n0\n");
}
#[test]
fn conversion_and_slice_bounds_are_native_not_host_imports() {
    routes(include_str!("../examples/mikasa/native-convert-slice.mika"),
        "127\n-1\n-32768\n-1\n2147483647\n-1\n255\n-1\n65535\n-1\n4294967295\n-1\n0\n1\n-1\ntrue\ntrue\nfalse\ntrue\n20\n0\n-1\n-1\n");
}

#[test]
fn memory_extended_layout_and_endian_operations() {
    routes(
        include_str!("../examples/mikasa/native-memory-extended.mika"),
        &"true\n".repeat(33),
    );
}
