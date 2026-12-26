#![cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
use std::{fs, path::PathBuf, process::Command};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn native_zip_builder_copies_inputs_and_validates_archive() {
    let dir =
        Scratch(std::env::temp_dir().join(format!("mikasa-zip-builder-{}", std::process::id())));
    fs::create_dir(&dir.0).unwrap();
    fs::write(
        dir.0.join("main.mika"),
        include_str!("../examples/native/zip_builder.mika"),
    )
    .unwrap();
    for mode in [
        &["vm", "run", "main.mika"][..],
        &["vm", "run", "--owned", "main.mika"][..],
        &["vm", "native-services", "main.mika"][..],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&dir.0)
            .args(mode)
            .output()
            .unwrap();
        assert!(result.status.success(), "{mode:?}: {result:?}");
        assert_eq!(
            String::from_utf8(result.stdout)
                .unwrap()
                .replace("\r\n", "\n"),
            "true\n".repeat(20),
            "{mode:?}"
        );
    }
}
