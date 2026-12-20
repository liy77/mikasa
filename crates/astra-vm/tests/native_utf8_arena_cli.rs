#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-native-decoder-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn image(&self, source: &str) -> Output {
        let path = self.0.join("program.mika");
        let exe = self.0.join("program.exe");
        fs::write(&path, source).unwrap();
        let built = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .args(["native", "program.mika", "-o", "program.exe"])
            .output()
            .unwrap();
        assert!(built.status.success(), "{built:?}");
        let image = fs::read(&exe).unwrap();
        assert!(image.starts_with(if cfg!(windows) { b"MZ" } else { b"\x7fELF" }));
        fs::remove_file(path).unwrap();
        Command::new(exe)
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .output()
            .unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("program.mika"));
        let _ = fs::remove_file(self.0.join("program.exe"));
        let _ = fs::remove_dir(&self.0);
    }
}

#[test]
fn an_aot_decoder_keeps_owned_text_after_reusing_vector_storage() {
    let output = Scratch::new().image(
        r#"
import { utf8_from_bytes } from text_data
func main() {
    first: Vec<int> = [195, 169, 0, 231, 140, 171]
    second: Vec<int> = [65, 66, 67, 68, 69, 70]
    text = utf8_from_bytes(first).unwrap()
    other = utf8_from_bytes(second).unwrap()
    println(text)
    println(other)
    println("{} {}", text == "é\0猫", text.byte_len())
}
"#,
    );
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, "é\0猫\nABCDEF\ntrue 6\n".as_bytes());
}

#[test]
fn an_aot_decoder_cannot_exceed_the_native_text_arena() {
    let output = Scratch::new().image(
        r#"
import { utf8_from_bytes } from text_data
func main() {
    for i in 0..18 {
        mut bytes: Vec<int> = []
        for j in 0..65536 { bytes.push(65) }
        text = utf8_from_bytes(bytes).unwrap()
        if text.byte_len() != 65536 { println("invalid") }
    }
    println("not reached")
}
"#,
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!(output.stderr, b"astra: native UTF-8 arena exceeds 1 MiB\n");
}
