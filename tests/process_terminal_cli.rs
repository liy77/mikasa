use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn setup() -> Fixture {
    let dir = env::temp_dir().join(format!("mikasa-process-qa-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    fs::create_dir(dir.join("work")).unwrap();
    let fixture = Fixture(dir);
    let child = fixture
        .0
        .join(if cfg!(windows) { "child.exe" } else { "child" });
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/process_child.rs");
    let status = Command::new("rustc")
        .args(["--edition=2021"])
        .arg(source)
        .arg("-o")
        .arg(&child)
        .status()
        .unwrap();
    assert!(status.success());
    let text = include_str!("fixtures/process_terminal.mika.in")
        .replace("PROGRAM", &format!("{:?}", child.to_str().unwrap()))
        .replace(
            "CWD",
            &format!("{:?}", fixture.0.join("work").to_str().unwrap()),
        );
    fs::write(fixture.0.join("main.mika"), text).unwrap();
    fs::write(
        fixture.0.join("properties.kson"),
        "name = 'mika_process_test'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fixture
}
fn run(dir: &Path, args: &[&str]) {
    let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .args(args)
        .current_dir(dir)
        .env("CARGO_NET_OFFLINE", "true")
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
    let stderr = String::from_utf8(out.stderr).unwrap().replace("\r\n", "\n");
    assert!(
        !stdout.contains('\x1b') && !stderr.contains('\x1b'),
        "{stdout}\n{stderr}"
    );
    assert_eq!(stdout, "true\n".repeat(17) + "plain line\nrgb\n");
    assert_eq!(stderr, "terminal-stderr\n");
}
#[test]
fn process_terminal_vm_native_and_rust() {
    let f = setup();
    run(&f.0, &["run", "--backend", "vm", "main.mika"]);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    run(&f.0, &["run", "--services", "main.mika"]);
    // Explicit Rust generation and Cargo execution; no silent backend fallback.
    let output = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&f.0)
        .env("CARGO_NET_OFFLINE", "true")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let rust = f.0.join("dist/rust");
    let out = Command::new("cargo")
        .current_dir(rust)
        .args(["run", "--offline", "--quiet"])
        .env("CARGO_TARGET_DIR", f.0.join("cargo-target"))
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
        "true\n".repeat(17) + "plain line\nrgb\n"
    );
    assert_eq!(
        String::from_utf8(out.stderr).unwrap().replace("\r\n", "\n"),
        "terminal-stderr\n"
    );
}

#[test]
fn bounded_binary_capture_and_style_helpers() {
    let dir = env::temp_dir().join(format!("mikasa-capture-qa-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let f = Fixture(dir);
    let child = f.0.join(if cfg!(windows) { "probe.exe" } else { "probe" });
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/process_capture_child.rs");
    let status = Command::new("rustc")
        .args(["--edition=2021"])
        .arg(source)
        .arg("-o")
        .arg(&child)
        .status()
        .unwrap();
    assert!(status.success());
    fs::write(
        f.0.join("main.mika"),
        include_str!("fixtures/process_capture.mika.in")
            .replace("PROGRAM", &format!("{:?}", child.to_str().unwrap())),
    )
    .unwrap();
    fs::write(
        f.0.join("properties.kson"),
        "name = 'capture_qa'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    let expected = "true\n".repeat(14) + "line\ntrue\n-----\ntrue\n";
    let cli = env!("CARGO_BIN_EXE_mikasa");
    let mut routes: Vec<&[&str]> = vec![&["vm", "run"], &["vm", "run", "--owned"]];
    if cfg!(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    )) {
        routes.push(&["vm", "native-services"]);
        if cfg!(feature = "jit") {
            routes.push(&["jit"]);
        }
    }
    for route in routes {
        let result = Command::new(cli)
            .current_dir(&f.0)
            .env("NO_COLOR", "1")
            .args(route)
            .arg("main.mika")
            .output()
            .unwrap();
        assert!(result.status.success(), "{route:?}: {result:?}");
        assert_eq!(
            String::from_utf8_lossy(&result.stdout).replace("\r\n", "\n"),
            expected
        );
    }
    let built = Command::new(cli)
        .current_dir(&f.0)
        .env("CARGO_NET_OFFLINE", "true")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(built.status.success(), "{built:?}");
    let result = Command::new("cargo")
        .current_dir(f.0.join("dist/rust"))
        .env("CARGO_TARGET_DIR", f.0.join("cargo-target"))
        .env("NO_COLOR", "1")
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8_lossy(&result.stdout).replace("\r\n", "\n"),
        expected
    );
}
