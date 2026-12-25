//! Portable standard library conformance through the public toolchain.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const EXPECTED: &str = concat!(
    "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n",
    "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n",
    "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n",
    "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n",
    "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n", "true\n"
);

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mikasa-portable-std-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(
            path.join("properties.kson"),
            "name = 'portable_std_test'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        fs::write(
            path.join("main.mika"),
            include_str!("../examples/mikasa/portable-std.mika"),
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
fn portable_std_matches_boundaries_in_vm_bytecode_and_rust() {
    let p = Project::new();
    assert_eq!(stdout(p.run(&["vm", "run", "main.mika"])), EXPECTED);
    assert_eq!(
        stdout(p.run(&["vm", "run", "--owned", "main.mika"])),
        EXPECTED
    );
    stdout(p.run(&["vm", "build", "main.mika"]));
    assert_eq!(stdout(p.run(&["vm", "run", "main.ast"])), EXPECTED);
    stdout(p.run(&["build", "--backend", "rust", "main.mika"]));
    assert!(p
        .0
        .join("dist/rust/__mikasa__/std/array/src/lib.rs")
        .is_file());
    assert!(p
        .0
        .join("dist/rust/__mikasa__/std/option/src/lib.rs")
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
}

#[test]
fn unknown_exports_and_flat_namespace_collisions_fail_closed() {
    let p = Project::new();
    for source in [
        "import { not_a_function } from @array\nfunc main() {}",
        "import { default_int } from @default\nfunc int default_int() { return 99 }\nfunc main() { println(default_int()) }",
    ] {
        fs::write(p.0.join("main.mika"),source).unwrap();
        let out=p.run(&["vm","run","main.mika"]);
        assert!(!out.status.success(),"unexpected success: {:?}",out);
    }
}

#[test]
fn invalid_bool_array_shape_never_produces_a_value() {
    let p = Project::new();
    fs::write(p.0.join("main.mika"), "import { array_repeat_bool } from @array\nfunc main() { values = array_repeat_bool(false,-1)\n println(values.len()) }").unwrap();
    for args in [
        &["vm", "run", "main.mika"][..],
        &["vm", "run", "--owned", "main.mika"][..],
    ] {
        let out = p.run(args);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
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
            "negative.exe"
        } else {
            "negative"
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
        let out = Command::new(p.0.join(exe))
            .current_dir(&p.0)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
}

#[test]
fn portable_scalar_helpers_and_fatal_assertion() {
    let p = Project::new();
    fs::write(
        p.0.join("main.mika"),
        include_str!("../examples/mikasa/portable-scalar.mika"),
    )
    .unwrap();
    assert_eq!(
        stdout(p.run(&["vm", "run", "main.mika"])),
        "true\n".repeat(19)
    );
    assert_eq!(
        stdout(p.run(&["vm", "run", "--owned", "main.mika"])),
        "true\n".repeat(19)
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
            "scalar.exe"
        } else {
            "scalar"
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
            stdout(Command::new(p.0.join(exe)).output().unwrap()),
            "true\n".repeat(19)
        );
    }
    fs::write(
        p.0.join("main.mika"),
        "import { panic_now } from @panic\nfunc main() { println(1)\n panic_now()\n println(2) }",
    )
    .unwrap();
    let out = p.run(&["vm", "run", "main.mika"]);
    assert!(!out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "1\n"
    );
}

#[test]
fn ergonomic_array_and_vec_classes_match_on_vm_owned_rust_and_native() {
    let p = Project::new();
    fs::write(
        p.0.join("main.mika"),
        include_str!("../examples/mikasa/portable-ergonomic.mika"),
    )
    .unwrap();
    let expected = "true\n".repeat(14);
    assert_eq!(stdout(p.run(&["vm", "run", "main.mika"])), expected);
    assert_eq!(
        stdout(p.run(&["vm", "run", "--owned", "main.mika"])),
        expected
    );
    stdout(p.run(&["build", "--backend", "rust", "main.mika"]));
    let out = Command::new("cargo")
        .current_dir(p.0.join("dist/rust"))
        .env("CARGO_TARGET_DIR", p.0.join("target"))
        .env_remove("CARGO_BUILD_TARGET")
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert_eq!(stdout(out), expected);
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
            "ergonomic.exe"
        } else {
            "ergonomic"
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
            stdout(Command::new(p.0.join(exe)).output().unwrap()),
            expected
        );
    }
    // The checked convenience must fail, never quietly return an empty array.
    fs::write(p.0.join("main.mika"), "import { Array } from @array\nfunc main() { values = Array::repeat(1,-1)\n println(values.len()) }").unwrap();
    let out = p.run(&["vm", "run", "--owned", "main.mika"]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
}
