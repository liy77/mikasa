//! Programs written with the camelCase names of the library still run, and say what to change.
use std::{fs, process::Command};

const SOURCE: &str = r#"
import { Buffer } from @buffer
class Mine {
    value: int
    int toBytes() { return self.value }
}
func main() {
    text = Buffer::from("abc")
    println(text.toString())
    println(text.toString() == "abc")
    mine = Mine { value: 7 }
    println(mine.toBytes())
    text.free()
}
"#;

#[test]
fn old_library_names_run_with_one_warning_each() {
    let dir = std::env::temp_dir().join(format!("astra-old-names-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("main.mika"), SOURCE).unwrap();
    let mut modes = vec!["run"];
    if cfg!(all(
        target_arch = "x86_64",
        any(target_os = "linux", windows)
    )) {
        modes.push("native-services");
    }
    for mode in modes {
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&dir)
            .args([mode, "main.mika"])
            .output()
            .unwrap();
        let (text, notes) = (
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        );
        assert!(out.status.success(), "{mode}: {notes}");
        assert_eq!(text, "abc\ntrue\n7\n", "{mode}");
        assert!(
            notes.contains("main.mika:9:18: `toString` is now `to_string` (2 uses)"),
            "{mode}: {notes}"
        );
        assert_eq!(notes.matches("is now").count(), 1, "{mode}: {notes}");
    }
    fs::remove_dir_all(dir).unwrap();
}
