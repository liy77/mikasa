#![cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]

use std::{fs, path::PathBuf, process::Command};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn mikasa_vm_and_native_services_share_the_program() {
    let dir = Scratch(
        std::env::temp_dir().join(format!("mikasa-shared-service-cli-{}", std::process::id())),
    );
    fs::create_dir(&dir.0).unwrap();
    fs::write(
        dir.0.join("main.mika"),
        r#"
import { buffer_write_text, buffer_get } from native_buffer
import { sha256, hex_encode } from native_data
func main() {
    size = buffer_write_text(0,"abc")
    n = sha256(0,size,64,32)
    println(hex_encode(64,n,128,64))
    println(buffer_get(128))
}
"#,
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
            "64\n98\n",
            "{mode}"
        );
    }
}
