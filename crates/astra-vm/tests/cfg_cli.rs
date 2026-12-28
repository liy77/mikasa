//! Rust's `#[cfg]` on the VM and AOT: the same source, one system at a time.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
use std::process::Command;

const SOURCE: &str = r#"#[cfg(windows)]
const HOST: i32 = 1
#[cfg(not(windows))]
const HOST: i32 = 2

#[cfg(windows)]
func int only() { return 10 }
#[cfg(not(windows))]
func int only() { return 20 }

#[cfg(all(windows, not(windows)))]
#[link(name = "nowhere")]
extern "system" { fn Nothing(a: *const Missing) -> Missing; }

#[cfg(test)]
func int broken() { return absent() }

#[test]
func checks() { absent() }

func main() {
    #[cfg(windows)]
    println(HOST + only())
    #[cfg(not(windows))]
    println(HOST + only())
    #[cfg(feature = "never")]
    println(absent())
}
"#;

#[test]
fn each_backend_keeps_one_system() {
    let dir = std::env::temp_dir().join(format!("astra-cfg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.mika"), SOURCE).unwrap();
    let expected = if cfg!(windows) { "11" } else { "22" };
    let exe = format!("main{}", std::env::consts::EXE_SUFFIX);
    let astra = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        out.stdout
    };
    astra(&["native", "main.mika", "-o", &exe]);
    let native = Command::new(dir.join(&exe)).output().unwrap();
    assert!(native.status.success(), "{native:?}");
    for stdout in [
        astra(&["run", "main.mika"]),
        astra(&["jit", "main.mika"]),
        native.stdout,
    ] {
        assert_eq!(String::from_utf8_lossy(&stdout).trim(), expected);
    }
    let _ = std::fs::remove_dir_all(dir);
}
