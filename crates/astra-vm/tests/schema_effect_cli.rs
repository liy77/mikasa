use std::{path::Path, process::Command};
#[test]
fn native_schema_and_effect_api() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native/schema_effect.mika");
    let mut modes: Vec<&[&str]> = vec![&["run"], &["run", "--owned"]];
    if cfg!(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    )) {
        modes.push(&["native-services"]);
        if cfg!(feature = "jit") {
            modes.push(&["jit"]);
        }
    }
    for args in modes {
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(args)
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(17),
            "{args:?}"
        );
    }
}
