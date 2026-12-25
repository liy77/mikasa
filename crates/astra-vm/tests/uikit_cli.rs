//! No GUI dependency in CI. A separate hidden-render fixture exercises real
//! Mocida when MUI_DEV_BIN is configured; the API state test always runs.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("uikit-preview.png"));
        let _ = fs::remove_dir(&self.0);
    }
}
fn unique() -> Fixture {
    for i in 0..100 {
        let p = env::temp_dir().join(format!("mika-uikit-test-{}-{i}", std::process::id()));
        match fs::create_dir(&p) {
            Ok(()) => return Fixture(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("{e}"),
        }
    }
    panic!("fixture collision")
}
fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/native")
        .join(name)
}
fn run(args: &[&str], source: &Path, fixture: &Fixture, checks: usize) {
    let out = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(args)
        .arg(source)
        .current_dir(&fixture.0)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
        "true\n".repeat(checks)
    );
}
#[test]
fn uikit_class_state_on_vm_and_hosted() {
    let fixture = unique();
    let source = example("uikit_state.mika");
    run(&["run"], &source, &fixture, 10);
    run(&["run", "--owned"], &source, &fixture, 10);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    run(&["native-services"], &source, &fixture, 10);
    #[cfg(all(
        feature = "jit",
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    run(&["jit"], &source, &fixture, 10);
}
#[test]
fn uikit_captures_actual_mocida_when_installed() {
    if env::var_os("MUI_DEV_BIN").is_none() {
        eprintln!("MUI_DEV_BIN missing; skipping optional real renderer test");
        return;
    }
    let fixture = unique();
    let source = example("uikit_window.mika");
    let file = fixture.0.join("uikit-preview.png");
    run(&["run"], &source, &fixture, 15);
    let bytes = fs::read(&file).unwrap();
    assert!(bytes.len() > 1000 && bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(&bytes[16..20], &580u32.to_be_bytes());
    assert_eq!(&bytes[20..24], &440u32.to_be_bytes());
    fs::remove_file(&file).unwrap();
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    {
        run(&["native-services"], &source, &fixture, 15);
        let bytes = fs::read(&file).unwrap();
        assert!(bytes.len() > 1000 && bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}

#[test]
fn uikit_layout_state_on_vm_and_hosted() {
    let fixture = unique();
    let source = example("uikit_layout_state.mika");
    run(&["run"], &source, &fixture, 28);
    run(&["run", "--owned"], &source, &fixture, 28);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    run(&["native-services"], &source, &fixture, 28);
    #[cfg(all(
        feature = "jit",
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    run(&["jit"], &source, &fixture, 28);
}
