#![cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
use std::{fs, process::Command};

#[test]
fn kv_service_real_vm_and_aot() {
    let dir = std::env::temp_dir().join(format!("mikasa-kv-service-cli-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let dir = Scratch(dir);
    fs::write(
        dir.0.join("main.mika"),
        include_str!("../examples/native/kv_service.mika"),
    )
    .unwrap();
    for mode in ["run", "native-services"] {
        let output = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&dir.0)
            .args(["vm", mode, "main.mika"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{mode}: {output:?}");
        assert_eq!(
            String::from_utf8(output.stdout)
                .unwrap()
                .replace("\r\n", "\n"),
            "true\n".repeat(15),
            "{mode}"
        );
    }
}
