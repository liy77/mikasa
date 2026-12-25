use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mikasa-fmt-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("properties.kson"),
            "name = 'fmt_test'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        fs::write(
            path.join("checks.mika"),
            include_str!("../examples/mikasa/fmt-extended.mika"),
        )
        .unwrap();
        fs::write(
            path.join("main.mika"),
            include_str!("../examples/mikasa/fmt-showcase.mika"),
        )
        .unwrap();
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
fn ok(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}
#[test]
fn format_bytes_match_vm_owned_and_native_machine_code() {
    let p = Project::new();
    let expected = "true\n".repeat(25);
    assert_eq!(
        ok(p.run(&["run", "--backend", "vm", "checks.mika"])),
        expected
    );
    assert_eq!(
        ok(p.run(&["vm", "run", "--owned", "checks.mika"])),
        expected
    );
    #[cfg(feature = "jit")]
    assert_eq!(ok(p.run(&["jit", "checks.mika"])), expected);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    ))]
    {
        let name = if cfg!(windows) {
            "format.exe"
        } else {
            "format"
        };
        ok(p.run(&["build", "checks.mika", "-o", name]));
        assert_eq!(ok(Command::new(p.0.join(name)).output().unwrap()), expected);
        let hosted = format!(
            "import {{ process_id }} from @system\n{}",
            include_str!("../examples/mikasa/fmt-extended.mika").replace(
                "func main() {",
                "func main() {\n    println(process_id() > 0)"
            )
        );
        fs::write(p.0.join("hosted.mika"), hosted).unwrap();
        assert_eq!(
            ok(p.run(&["run", "--services", "hosted.mika"])),
            format!("true\n{expected}")
        );
    }
}
#[test]
fn format_showcase_is_readable_utf8_and_rust_compatible() {
    let p = Project::new();
    let expected = "1,234,567\n19.88\n--Mikasa--\na😀…\n1.25e-03\n";
    assert_eq!(
        ok(p.run(&["run", "--backend", "vm", "main.mika"])),
        expected
    );
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    ))]
    assert_eq!(ok(p.run(&["run", "main.mika"])), expected);
    #[cfg(feature = "jit")]
    assert_eq!(ok(p.run(&["jit", "main.mika"])), expected);
    ok(p.run(&["build", "--backend", "rust", "main.mika"]));
    assert_eq!(
        ok(Command::new("cargo")
            .current_dir(p.0.join("dist/rust"))
            .env("CARGO_TARGET_DIR", p.0.join("target"))
            .env_remove("CARGO_BUILD_TARGET")
            .args(["run", "--offline", "--quiet"])
            .output()
            .unwrap()),
        expected
    );
}
