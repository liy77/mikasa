//! End-to-end proof that scene parsing composes the new language facilities.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

const EXPECTED: &str = "42\n0\n-1\n-2\n137\n-2\n";

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mikasa-scene-header-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("main.mika"),
            include_str!("../examples/mikasa/scene-header.mika"),
        )
        .unwrap();
        fs::write(
            dir.join("properties.kson"),
            "name = \"scene_header_cli\"\nversion = \"0.1.0\"\nedition = 2021\n",
        )
        .unwrap();
        Self(dir)
    }

    fn run(&self, args: &[&str], standalone: bool) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
        cmd.current_dir(&self.0).args(args);
        if standalone {
            cmd.env("PATH", self.0.join("no-tools"));
        }
        cmd.output().unwrap()
    }

    fn file(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ok(result: Output) -> String {
    assert!(
        result.status.success(),
        "{}\n{}",
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

fn generated_rust(root: &Path) -> Output {
    Command::new("cargo")
        .args(["run", "--offline", "--quiet"])
        .current_dir(root.join("dist/rust"))
        .env("CARGO_TARGET_DIR", root.join("generated-target"))
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .unwrap()
}

#[test]
fn scene_header_produces_same_values_and_errors_on_each_backend() {
    let project = Project::new();
    assert_eq!(
        ok(project.run(&["vm", "run", "--owned", "main.mika"], true)),
        EXPECTED
    );
    #[cfg(feature = "jit")]
    assert_eq!(ok(project.run(&["jit", "main.mika"], true)), EXPECTED);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    {
        let exe = format!("scene{}", std::env::consts::EXE_SUFFIX);
        ok(project.run(&["vm", "build", "--native", "main.mika", "-o", &exe], true));
        assert_eq!(
            ok(Command::new(project.file(&exe))
                .current_dir(&project.0)
                .env("PATH", project.file("no-tools"))
                .output()
                .unwrap()),
            EXPECTED
        );
    }
    ok(project.run(
        &["build", "--backend", "rust", "main.mika", "--debug"],
        false,
    ));
    assert_eq!(ok(generated_rust(&project.0)), EXPECTED);
    ok(project.run(
        &["vm", "build", "--owned", "main.mika", "-o", "scene.ast"],
        true,
    ));
    fs::remove_file(project.file("main.mika")).unwrap();
    assert_eq!(
        ok(project.run(&["vm", "run", "--owned", "scene.ast"], true)),
        EXPECTED
    );
}
