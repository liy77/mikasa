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
            "mikasa-math-geometry-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("properties.kson"),
            "name = 'math_geometry_test'\nversion = '0.1.0'\nedition = 2021\n",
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
fn geometry_matches_vm_and_standalone() {
    let p = Project::new(include_str!("../examples/native/math_geometry.mika"));
    let expected = "true\n".repeat(23);
    assert_eq!(stdout(p.run(&["vm", "run", "main.mika"])), expected);
    assert_eq!(
        stdout(p.run(&["vm", "run", "--owned", "main.mika"])),
        expected,
    );
    stdout(p.run(&["build", "--backend", "rust", "main.mika"]));
    assert_eq!(
        stdout(
            Command::new("cargo")
                .current_dir(p.0.join("dist/rust"))
                .env("CARGO_TARGET_DIR", p.0.join("target"))
                .env_remove("CARGO_BUILD_TARGET")
                .args(["run", "--offline", "--quiet"])
                .output()
                .unwrap()
        ),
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
            "geometry.exe"
        } else {
            "geometry"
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

#[test]
fn geometry_can_share_a_named_import_with_hosted_math() {
    let p = Project::new(
        "import { Vec3F64, math_sqrt, VectorF64 } from @math\nfunc main() {\n    v=Vec3F64::new(3.0,4.0,0.0)\n    b=VectorF64::alloc(1)\n    b.set(0,16.0)\n    println(v.length()==5.0 && math_sqrt(b.get(0))==4.0)\n    b.free()\n}\n",
    );
    assert_eq!(stdout(p.run(&["vm", "run", "main.mika"])), "true\n");
}
