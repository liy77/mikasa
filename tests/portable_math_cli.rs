//! Numeric library conformance through the public toolchain.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const EXPECTED: &str = "5\n7\n1\n-1\n0\n4\n-1\n42\n-1\n-1\n-1\n-1\n42\n-1\n-1\n0\n-1\n-2\n-1\n-2\n-1\n42\n-1\n1024\n-1\n-9223372036854775808\n-3\n-1\n1\n9223372036854775807\n-9223372036854775808\n9223372036854775807\n-9223372036854775808\n9223372036854775807\n9223372036854775807\n";

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mikasa-portable-math-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("properties.kson"),
            "name = 'portable_math_test'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        fs::write(
            path.join("main.mika"),
            include_str!("../examples/mikasa/portable-math.mika"),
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
fn portable_math_matches_boundaries_in_vm_bytecode_and_rust() {
    let p = Project::new();
    assert_eq!(stdout(p.run(&["vm", "run", "main.mika"])), EXPECTED);
    stdout(p.run(&["vm", "build", "main.mika"]));
    assert_eq!(stdout(p.run(&["vm", "run", "main.ast"])), EXPECTED);
    stdout(p.run(&["build", "--backend", "rust", "main.mika"]));
    assert!(p
        .0
        .join("dist/rust/__mikasa__/std/num/src/lib.rs")
        .is_file());
    assert!(p
        .0
        .join("dist/rust/__mikasa__/std/cmp/src/lib.rs")
        .is_file());
    let out = Command::new("cargo")
        .current_dir(p.0.join("dist/rust"))
        .env("CARGO_TARGET_DIR", p.0.join("target"))
        .env_remove("CARGO_BUILD_TARGET")
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert_eq!(stdout(out), EXPECTED);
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
            EXPECTED
        );
    }
    #[cfg(feature = "jit")]
    assert_eq!(stdout(p.run(&["jit", "main.mika"])), EXPECTED);
}

#[test]
fn unknown_exports_and_flat_namespace_collisions_fail_closed() {
    let p = Project::new();
    for source in [
        "import { not_a_function } from @num\nfunc main() {}",
        "import { min } from @cmp\nfunc int min(a: int, b: int) { return 99 }\nfunc main() { println(min(1, 2)) }",
    ] {
        fs::write(p.0.join("main.mika"),source).unwrap();
        let out=p.run(&["vm","run","main.mika"]);
        assert!(!out.status.success(),"unexpected success: {:?}",out);
    }
}
