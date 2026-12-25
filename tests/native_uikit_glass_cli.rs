//! Actual SDK routes must refuse desktop glass where the renderer is absent.
//! This is a portability/status test, not evidence of a real Windows capture.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn success(result: Output) -> String {
    assert!(
        result.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}
fn invoke(f: &Fixture, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&f.0)
        .env("MUI_GLASS_HOST_BIN", f.0.join("missing-glass-renderer.exe"))
        .args(args)
        .output()
        .unwrap()
}
#[test]
fn desktop_glass_absent_host_never_claims_success_across_backends() {
    let path = std::env::temp_dir().join(format!("mikasa-desktop-glass-{}", std::process::id()));
    fs::create_dir_all(&path).unwrap();
    let fixture = Fixture(path);
    fs::write(
        fixture.0.join("main.mika"),
        r#"
import { DesktopGlass, desktop_glass } from @uikit
func main() {
    println(DesktopGlass::available())
    glass = desktop_glass(0,0,200,100)
    println(glass.valid())
    println(glass.status())
    println(glass.show())
    println(glass.close())
    invalid = DesktopGlass::new(0,0,0,100)
    println(invalid.status())
}
"#,
    )
    .unwrap();
    fs::write(
        fixture.0.join("properties.kson"),
        "name='mikasa_uikit_glass_fixture'\nversion='0.1.0'\nedition=2021\n",
    )
    .unwrap();
    let expected = "false\nfalse\n-13\n-13\n-2\n-3\n";
    assert_eq!(
        success(invoke(&fixture, &["vm", "run", "main.mika"])),
        expected
    );
    assert_eq!(
        success(invoke(&fixture, &["vm", "run", "--owned", "main.mika"])),
        expected
    );
    if cfg!(all(
        target_arch = "x86_64",
        any(windows, target_os = "linux")
    )) {
        assert_eq!(
            success(invoke(&fixture, &["run", "--services", "main.mika"])),
            expected
        );
    }
    #[cfg(feature = "jit")]
    assert_eq!(
        success(invoke(&fixture, &["run", "--backend", "jit", "main.mika"])),
        expected
    );
    success(invoke(
        &fixture,
        &["build", "--backend", "rust", "main.mika"],
    ));
    let rust = Command::new("cargo")
        .current_dir(fixture.0.join("dist/rust"))
        .env(
            "MUI_GLASS_HOST_BIN",
            fixture.0.join("missing-glass-renderer.exe"),
        )
        .env("CARGO_TARGET_DIR", fixture.0.join("rust-target"))
        .env_remove("CARGO_BUILD_TARGET")
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert_eq!(success(rust), expected);
}
