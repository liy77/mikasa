#![cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "astra-reflect-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn run(&self, source: &str, args: &[&str]) -> Output {
        fs::write(self.0.join("main.mika"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args(args)
            .arg("main.mika")
            .output()
            .unwrap()
    }
    fn native(&self, source: &str) -> Output {
        let out = self.run(source, &["native", "-o", "test.exe"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        Command::new(self.0.join("test.exe"))
            .current_dir(&self.0)
            .output()
            .unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn ok(out: Output, expected: &str) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        expected
    );
}
#[test]
fn reflection_snapshot_dynamic_keys_and_scalar_values_are_real() {
    let p = Temp::new();
    let source = include_str!("../../../examples/native/reflect_records.mika");
    let expected = "true\n".repeat(17);
    ok(p.run(source, &["run"]), &expected);
    ok(p.run(source, &["run", "--owned"]), &expected);
    ok(p.native(source), &expected);
    #[cfg(feature = "jit")]
    ok(p.run(source, &["jit"]), &expected);
}
#[test]
fn resolved_nominal_methods_do_not_hijack_vector_text_or_reflection() {
    let p = Temp::new();
    let source = r#"
import { of } from @reflect
class Buffer {
    value: i32
    Buffer(initial: i32) { self.value = initial }
    i32 get() { return self.value }
    void set(mut self, amount: i32) { self.value = amount }
    i32 len() { return self.value }
    i32 byte_len() { return self.value }
}
class Other {
    value: i32
    Other(initial: i32) { self.value = initial }
    i32 get() { return self.value }
    i32 len() { return self.value }
}
func int read_other(o: Other) { return o.get() }
func main() {
    mut b = Buffer::new(4)
    b.set(8)
    o = Other::new(20)
    println(b.get() == 8 && o.get() == 20 && read_other(o) == 20)
    arr: Vec<int> = [1,2,3]
    println(arr.len() == 3 && arr[1] == 2)
    text = "hello"
    println(text.byte_len() == 5)
    reflected = of(b)
    println(reflected.len() == 1 && reflected.get_int("value",0) == 8)
    println(b.len() == 8 && o.len() == 20)
}
"#;
    ok(p.native(source), "true\ntrue\ntrue\ntrue\ntrue\n");
    #[cfg(feature = "jit")]
    ok(p.run(source, &["jit"]), "true\ntrue\ntrue\ntrue\ntrue\n");
}
#[test]
fn checked_reflection_rejects_snapshot_escape_and_untyped_dynamic_get() {
    let p = Temp::new();
    for (body, needle) in [
        ("other = view; println(1)", "cannot escape"),
        ("view = of(p)", "fresh immutable"),
        ("println(view.get_int(\"n\",false))", "requires Int"),
        ("key=\"n\"; println(view.get(key).unwrap())", "typed getter"),
        (
            "println(view.get(\"missing\").unwrap())",
            "missing reflected field",
        ),
        ("println(view.keys())", "heterogeneous"),
    ] {
        let src=format!("import {{ of }} from @reflect\nstruct P {{ n: int }}\nfunc main() {{ p=P {{ n: 1 }}; view=of(p); {body} }}");
        let out = p.run(&src, &["native", "-o", "invalid.exe"]);
        assert!(!out.status.success(), "{body}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(needle),
            "{body}: {:?}",
            out
        );
    }
}

#[test]
fn reflect_lookup_evaluates_key_and_fallback_once_in_order() {
    let p = Temp::new();
    let source = r#"
import { of } from @reflect
struct P { age: int, name: string }
func string key() { println("key"); return "age" }
func int fallback() { println("fallback"); return -1 }
func main() { person=P { age:4, name:"Ana" }; snap=of(person); println(snap.get_int(key(),fallback())) }
"#;
    let expected = "key\nfallback\n4\n";
    ok(p.run(source, &["run"]), expected);
    ok(p.run(source, &["run", "--owned"]), expected);
    ok(p.native(source), expected);
    #[cfg(feature = "jit")]
    ok(p.run(source, &["jit"]), expected);
}

#[test]
fn float_lanes_cross_packed_returns_and_enums() {
    let p = Temp::new();
    ok(
        p.native("struct P { x:f64 }\nfunc P make(){ return P {x:-2.5} }\nfunc main(){ p=make(); println(p.x) }"),
        "-2.5\n",
    );
    ok(
        Temp::new().native("struct P { x:f64 }\nenum E { A(P), B }\nfunc E make(n: int){ if n > 0 { return E::A(P {x:1.25}) }\n return E::B }\nfunc f64 read(e: E){ match e { E::A(p) => { return p.x }, E::B => { return 0.5 } } }\nfunc main(){ println(read(make(1))); println(read(make(0))) }"),
        "1.25\n0.5\n",
    );
    let source = "struct P { x:f32 }\nfunc main(){ p=P {x:1.0 as f32}; println(p.x) }";
    let out = p.run(source, &["native", "-o", "invalid.exe"]);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("checked record fields"),
        "{source}: {:?}",
        out
    );
}
