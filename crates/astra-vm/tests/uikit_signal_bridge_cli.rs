#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
// Real CLI and host IPC transport with a protocol test double;
// actual Mocida renderer/UI validation is a separate acceptance step.
use std::{env, fs, path::PathBuf, process::Command};
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn acknowledged_signal_transport_on_vm_and_hosted_aot() {
    let tmp = Temp(env::temp_dir().join(format!("mikasa-signal-protocol-{}", std::process::id())));
    fs::create_dir(&tmp.0).unwrap();
    let source = tmp.0.join("fixture.rs");
    let binary = tmp.0.join(format!("fixture{}", env::consts::EXE_SUFFIX));
    fs::write(&source, include_str!("fixtures/uikit_signal_fixture.rs")).unwrap();
    let out = Command::new("rustc")
        .args(["--edition=2021"])
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let main = tmp.0.join("main.mika");
    let mika = r#"import { Window, SignalBridge, SignalRead } from @uikit
func main() {
    w=Window::new("Signal transport",400,300)
    println(w.signalSlider(1,-8,8,4))
    println(w.signalInt(2,-2147483648))
    println(w.signalInt(2,99))
    a=SignalBridge::bind(w,1)
    b=SignalBridge::bind(w,2)
    r=a.get_i32()
    println(r.status())
    println(w.show())
    start=a.get_i32()
    println(start.status())
    println(start.value())
    println(a.set_i32(-8))
    after=a.get_i32()
    println(after.status())
    println(after.value())
    println(a.set_i32(9))
    println(b.set_i32(2147483647))
    last=b.get_i32()
    println(last.value())
    println(w.close())
    closed=a.get_i32()
    println(closed.status())
}
"#;
    fs::write(&main, mika).unwrap();
    for mode in [
        vec!["run"],
        vec!["native-services", "--timeout-seconds", "20"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&tmp.0)
            .args(&mode)
            .arg(&main)
            .env("MUI_SIGNAL_HOST_BIN", &binary)
            .env_remove("MIKASA_SIGNAL_TEST_PROTOCOL")
            .output()
            .unwrap();
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "0\n0\n-3\n-7\n0\n0\n4\n0\n0\n-8\n-3\n0\n2147483647\n0\n-2\n"
        );
    }
    let invalid = r#"import { Window, SignalBridge, SignalRead } from @uikit
func main() {
    w=Window::new("Signal transport",400,300)
    w.signalSlider(1,-8,8,4)
    w.signalInt(2,-2147483648)
    a=SignalBridge::bind(w,1)
    shown=w.show()
    println(shown)
    if shown == 0 {
        r=a.get_i32()
        println(r.status())
    }
    w.close()
}
"#;
    fs::write(&main, invalid).unwrap();
    for (mode, expected) in [("incompatible", "-1\n"), ("badseq", "0\n-1\n")] {
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&tmp.0)
            .arg("run")
            .arg(&main)
            .env("MUI_SIGNAL_HOST_BIN", &binary)
            .env("MIKASA_SIGNAL_TEST_PROTOCOL", mode)
            .output()
            .unwrap();
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            expected
        );
    }
}
