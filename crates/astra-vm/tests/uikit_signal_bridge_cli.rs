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
import { Buffer } from @buffer
func main() {
    w=Window::new("Signal transport",400,300)
    println(w.signal_slider(1,-8,8,4))
    println(w.signal_int(2,-2147483648))
    println(w.signal_int(2,99))
    println(w.signal_bool(3,false))
    println(w.signal_string(4,"é"))
    println(w.signal_int(4,1))
    a=SignalBridge::bind(w,1)
    b=SignalBridge::bind(w,2)
    c=SignalBridge::bind(w,3)
    d=SignalBridge::bind(w,4)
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
    println(c.get_bool())
    println(c.set_bool(true))
    println(c.get_bool())
    println(c.set_bool(false))
    println(c.get_bool())
    short=Buffer::alloc(1)
    println(d.get_string_into(short))
    short.free()
    first=Buffer::alloc(32)
    n=d.get_string_into(first)
    println(n)
    first.truncate(n)
    println(first.to_string())
    first.free()
    println(d.set_string("Olá!"))
    second=Buffer::alloc(32)
    n2=d.get_string_into(second)
    println(n2)
    second.truncate(n2)
    println(second.to_string())
    second.free()
    println(d.set_string(""))
    empty=Buffer::alloc(32)
    println(d.get_string_into(empty))
    empty.free()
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
            "0\n0\n-3\n0\n0\n-3\n-7\n0\n0\n4\n0\n0\n-8\n-3\n0\n2147483647\nfalse\n0\ntrue\n0\nfalse\n-11\n2\né\n0\n5\nOlá!\n0\n0\n0\n-2\n"
        );
    }
    let invalid = r#"import { Window, SignalBridge, SignalRead } from @uikit
func main() {
    w=Window::new("Signal transport",400,300)
    w.signal_slider(1,-8,8,4)
    w.signal_int(2,-2147483648)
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
    // Named IPC has distinct opcodes from @terminal paint/box/table/progress.
    // Exercise every operation, invalid names, pre-show/closed handles and
    // the maximum string frame using the same real VM and hosted broker.
    fs::write(
        tmp.0.join("named.mui"),
        "mut count = signal(4)\nmut caption = signal(\"hello\")\n",
    )
    .unwrap();
    let named = r#"import { Window, SignalRead } from @uikit
import { Buffer } from @buffer
func main() {
    missing=Window::open_mui("absent.mui")
    println(!missing.valid())
    w=Window::open_mui("named.mui")
    println(w.valid())
    before=w.get_named_i32("count")
    println(before.status() == -7)
    println(w.show() == 0)
    start=w.get_named_i32("count")
    println(start.ok() && start.value() == 4)
    println(w.set_named_i32("count",-2147483648) == 0)
    next=w.get_named_i32("count")
    println(next.ok() && next.value() == -2147483648)
    println(w.set_named_i32("count",2147483648) == -3)
    bad=w.get_named_i32("count\nGETN")
    println(bad.status() == -3)
    println(w.set_named_string("caption","hello") == 0)
    out=Buffer::alloc(4096)
    println(w.get_named_string_into("caption",out) == 5)
    out.truncate(5)
    println(out.length() == 5)
    println(out.to_string() == "hello")
    out.free()
    println(w.set_named_string("caption","LONG_PAYLOAD") == 0)
    full=Buffer::alloc(4096)
    println(w.get_named_string_into("caption",full) == 4096)
    println(full.to_string() == "LONG_PAYLOAD")
    full.free()
    println(w.set_named_string("caption","") == 0)
    empty=Buffer::alloc(1)
    println(w.get_named_string_into("caption",empty) == 0)
    empty.free()
    println(w.close() == 0)
    closed=w.get_named_i32("count")
    println(closed.status() == -2)
}
"#
    .replace("LONG_PAYLOAD", &"a".repeat(4096));
    fs::write(&main, named).unwrap();
    for mode in [
        vec!["run"],
        vec!["native-services", "--timeout-seconds", "20"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&tmp.0)
            .args(&mode)
            .arg(&main)
            .env("MUI_SIGNAL_HOST_BIN", &binary)
            .env("MIKASA_SIGNAL_TEST_PROTOCOL", "named")
            .output()
            .unwrap();
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(20),
            "{mode:?}"
        );
    }
}
