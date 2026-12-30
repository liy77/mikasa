use std::path::Path;

#[test]
fn kernel_example_compiles_and_runs() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native/managed_kernel.mika");
    mikasa_managed::cc::compile(&source, true).unwrap();
    if mikasa_managed::supported() {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_mikasa-managed"))
            .arg("test")
            .arg(&source)
            .output()
            .unwrap();
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && log.contains("1 tests passed"),
            "{log}"
        );
    }
}
