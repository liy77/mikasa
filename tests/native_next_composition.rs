#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_native(source: &str, name: &str) -> String {
    let dir = Scratch(std::env::temp_dir().join(format!(
        "mikasa-native-next-composition-{}-{name}",
        std::process::id()
    )));
    fs::create_dir(&dir.0).unwrap();
    fs::write(dir.0.join("main.mika"), source).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&dir.0)
        .env("PATH", "")
        .args(["vm", "build", "main.mika", "--native", "-o", "proof.exe"])
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&built.stdout),
        String::from_utf8_lossy(&built.stderr)
    );
    let mut process = Command::new(dir.0.join("proof.exe"))
        .env("PATH", "")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if process.try_wait().unwrap().is_some() {
            break;
        }
        if Instant::now() >= deadline {
            process.kill().unwrap();
            let out = process.wait_with_output().unwrap();
            panic!("native composition timed out: {:?}", out);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let output = process.wait_with_output().unwrap();
    assert!(output.status.success(), "{:?}", output);
    String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n")
}

#[test]
fn native_libraries_and_language_features_interoperate_through_mikasa_cli() {
    assert_eq!(
        run_native(
            include_str!("../examples/native/native_composition.mika"),
            "libraries"
        ),
        "9\n6\ntrue\ntrue\ntrue\ntrue true\ntrue\ntrue\n12\n"
    );
}

#[test]
fn os_io_and_time_import_masks_compose_through_mikasa_cli() {
    assert_eq!(
        run_native(
            r#"
import { mono_ms, sleep_ms } from @time
func main() {
    started = mono_ms()
    native_buffer_fill(0,3,65)
    native_write(0,3)
    println("")
    sleep_ms(4)
    println(mono_ms() - started >= 3)
}
"#,
            "os"
        ),
        "AAA\ntrue\n"
    );
}
