//! Portable standard library conformance through the public toolchain.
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
            "mikasa-collections-expanded-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("properties.kson"),
            "name = 'portable_std_test'\nversion = '0.1.0'\nedition = 2021\n",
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

#[test]
fn expanded_collections_match_vm_and_standalone() {
    for (source, assertions) in [
        (
            include_str!("../examples/native/collections_expanded.mika"),
            34,
        ),
        (
            include_str!("../examples/native/collections_deque_expanded.mika"),
            2,
        ),
    ] {
        let p = Project::new(source);
        let expected = "true\n".repeat(assertions);
        assert_eq!(stdout(p.run(&["vm", "run", "main.mika"])), expected);
        assert_eq!(
            stdout(p.run(&["vm", "run", "--owned", "main.mika"])),
            expected,
        );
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
            stdout(p.run(&[
                "vm",
                "build",
                "main.mika",
                "--native",
                "--target",
                target,
                "-o",
                exe,
            ]));
            assert_eq!(
                stdout(
                    Command::new(p.0.join(exe))
                        .current_dir(&p.0)
                        .output()
                        .unwrap()
                ),
                expected,
            );
        }
    }
}
