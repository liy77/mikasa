use std::path::Path;
use std::process::Command;

#[test]
#[cfg(all(windows, target_arch = "x86_64"))]
fn invalid_shift_amount_stops_managed_runtime() {
    if !mikasa_managed::supported() {
        return;
    }
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/shift_invalid.mika");
    let output = Command::new(env!("CARGO_BIN_EXE_mikasa-managed"))
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "expected failure, stdout={}",
        String::from_utf8_lossy(&output.stdout)
    );
    let err = String::from_utf8_lossy(&output.stderr);
    assert!(
        err.contains("shift amount must be from 0 to 63"),
        "stderr={err}"
    );
}