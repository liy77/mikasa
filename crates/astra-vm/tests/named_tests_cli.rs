use std::process::Command;

#[test]
fn named_tests_borrows_slices_and_auto_run_on_the_vm() {
    let astra = env!("CARGO_BIN_EXE_astra");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tests = Command::new(astra)
        .current_dir(&root)
        .args(["test", "examples/mikasa/named_tests.mika"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&tests.stdout);
    assert!(
        tests.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&tests.stderr)
    );
    assert!(stdout.contains("3 passed; 0 failed"), "{stdout}");

    let auto = Command::new(astra)
        .current_dir(&root)
        .args(["run", "examples/mikasa/auto_bindings.mika"])
        .output()
        .unwrap();
    assert!(
        auto.status.success(),
        "{}",
        String::from_utf8_lossy(&auto.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&auto.stdout), "14\n");

    let window = Command::new(astra)
        .current_dir(&root)
        .args(["run", "examples/mikasa/inferred-window.mika"])
        .output()
        .unwrap();
    assert!(
        window.status.success(),
        "{}",
        String::from_utf8_lossy(&window.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&window.stdout), "20\n2\n5\n");
}
