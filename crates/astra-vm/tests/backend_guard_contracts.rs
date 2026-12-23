//! Alternate Astra backends must not compile away interpreter-only contracts.
#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-contract-backends-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("main.mika"),
            "import(\"helper.mika\")\nrefuse()\n",
        )
        .unwrap();
        fs::write(
            path.join("helper.mika"),
            r#"func int refuse() requires { false } {
    println("body ran")
    return 1
}"#,
        )
        .unwrap();
        Self(path)
    }

    fn refuses(&self, args: &[&str], diagnostic: &str) {
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap();
        assert!(!out.status.success(), "{args:?}: {out:?}");
        assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains(diagnostic), "{args:?}: {error}");
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for file in ["main.mika", "helper.mika", "owned.ast", "native.exe"] {
            let _ = fs::remove_file(self.0.join(file));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn host_native_target() -> Option<&'static str> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x86_64")
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("windows-x86_64")
    } else {
        None
    }
}

fn succeeds(fixture: &Fixture, args: &[&str]) {
    let out = Command::new(env!("CARGO_BIN_EXE_astra"))
        .current_dir(&fixture.0)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
}

fn stops_without_body(fixture: &Fixture, args: &[&str]) {
    let out = Command::new(env!("CARGO_BIN_EXE_astra"))
        .current_dir(&fixture.0)
        .args(args)
        .output()
        .unwrap();
    assert!(!out.status.success(), "{args:?}: {out:?}");
    assert!(out.stdout.is_empty(), "{args:?}: {out:?}");
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        !error.contains("body ran"),
        "{args:?}: contract body ran: {error}"
    );
}

#[test]
fn imported_contract_is_checked_in_vm_but_not_erased_by_other_backends() {
    let fixture = Fixture::new();
    fixture.refuses(&["run", "main.mika"], "contract requires failed");
    stops_without_body(&fixture, &["run", "--owned", "main.mika"]);
    succeeds(&fixture, &["check", "--owned", "main.mika"]);
    succeeds(
        &fixture,
        &["build", "--owned", "main.mika", "-o", "owned.ast"],
    );
    assert!(fixture.0.join("owned.ast").exists());
    stops_without_body(&fixture, &["run", "--owned", "owned.ast"]);
    succeeds(
        &fixture,
        &[
            "check",
            "--native",
            "--target",
            "windows-x86_64",
            "main.mika",
        ],
    );
    succeeds(
        &fixture,
        &[
            "build",
            "--native",
            "--target",
            "windows-x86_64",
            "main.mika",
            "-o",
            "native.exe",
        ],
    );
    assert!(fixture.0.join("native.exe").exists());
    if let Some(target) = host_native_target() {
        let image = if cfg!(windows) { "host.exe" } else { "host" };
        succeeds(
            &fixture,
            &[
                "build",
                "--native",
                "--target",
                target,
                "main.mika",
                "-o",
                image,
            ],
        );
        let out = Command::new(fixture.0.join(image)).output().unwrap();
        assert!(!out.status.success(), "{out:?}");
        assert!(out.stdout.is_empty(), "{out:?}");
    }
}

#[cfg(all(
    feature = "jit",
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
#[test]
fn enabled_jit_refuses_imported_contract_before_execution() {
    stops_without_body(&Fixture::new(), &["jit", "main.mika"]);
}
