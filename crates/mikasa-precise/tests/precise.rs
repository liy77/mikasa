use mikasa_precise::{from_rust, to_rust, verify};

fn same(mika: &str, rust: &str) {
    let out = to_rust(mika).unwrap_or_else(|e| panic!("{e}"));
    verify::same(rust, &out).unwrap_or_else(|e| panic!("{}\n--- translated ---\n{out}", e.message));
}

#[test]
fn functions_bindings_and_tails() {
    same(
        "func i32 add(a: i32, b: i32) {\n    sum = a + b\n    return sum\n}\n\nfunc void log(msg: &str) {\n    println!(\"{msg}\")\n}\n",
        "fn add(a: i32, b: i32) -> i32 { let sum = a + b; sum }\nfn log(msg: &str) { println!(\"{msg}\") }\n",
    );
}

#[test]
fn reassignment_is_not_a_binding() {
    same(
        "func i32 count() {\n    mut n = 0\n    for _ in 0..3 {\n        n = n + 1\n    }\n    n\n}\n",
        "fn count() -> i32 { let mut n = 0; for _ in 0..3 { n = n + 1; } n }\n",
    );
}

#[test]
fn path_segments_do_not_declare_names() {
    same(
        "func String f() {\n    shell = crate::ui::source()\n    source = shell.clone()\n    source\n}\n",
        "fn f() -> String { let shell = crate::ui::source(); let source = shell.clone(); source }\n",
    );
}

#[test]
fn multiline_conditions_and_closures() {
    same(
        "func bool f(a: bool, b: bool) {\n    ok = |x: i32| -> Result<i32, String> {\n        y = x * 2\n        Ok(y)\n    }\n    if a\n        && b\n    {\n        return ok(1).is_ok()\n    }\n    false\n}\n",
        "fn f(a: bool, b: bool) -> bool { let ok = |x: i32| -> Result<i32, String> { let y = x * 2; Ok(y) }; if a && b { return ok(1).is_ok(); } false }\n",
    );
}

#[test]
fn items_keep_rust_syntax() {
    same(
        "use std::sync::atomic::*\nconst N: f32 = 22.\nstatic HITS: AtomicU32 = AtomicU32::new(0)\n\n#[derive(Default)]\nstruct P {\n    x: i32,\n}\n\nimpl P {\n    pub func Self new() {\n        P { x: 1 }\n    }\n}\n",
        "use std::sync::atomic::*;\nconst N: f32 = 22.;\nstatic HITS: AtomicU32 = AtomicU32::new(0);\n#[derive(Default)]\nstruct P { x: i32, }\nimpl P { pub fn new() -> Self { P { x: 1 } } }\n",
    );
}

#[test]
fn imports_libraries_and_rust_paths() {
    same(
        "import { AtomicUsize, Ordering as Order } from @atomic\npub import { Arc, Mutex } from @sync\nimport { HashMap } from collections\nimport { Duration } from std::time\nimport { Sender } from @sync::mpsc;\n",
        "use ::std::sync::atomic::{AtomicUsize, Ordering as Order}; pub use ::std::sync::{Arc, Mutex}; use std::collections::{HashMap}; use std::time::{Duration}; use std::sync::mpsc::{Sender};",
    );
    same(
        "import\n{\n AtomicUsize, // preserved\n Ordering,\n}\nfrom\n@atomic\nfunc void f() {\n import { Arc } from @sync\n auto value = Arc::new(1)\n}\n",
        "use ::std::sync::atomic::{AtomicUsize, Ordering,}; fn f() { use ::std::sync::{Arc}; let value = Arc::new(1); }",
    );
    let output =
        to_rust("import { A /* list */ } /* before from */ from /* source */ @sync // end\n")
            .unwrap();
    for comment in ["/* list */", "/* before from */", "/* source */", "// end"] {
        assert!(output.contains(comment), "{output}");
    }
    syn::parse_file(&output).unwrap();
}

#[test]
fn imports_report_invalid_syntax() {
    for source in [
        "import { A } from @unknown\n",
        "import { A } from @\n",
        "import { A B } from @sync\n",
        "import { A } from std::\n",
        "import { A }\n",
    ] {
        assert!(to_rust(source).is_err(), "accepted {source}");
    }
}

#[test]
fn explicit_auto_bindings_shadow_and_terminate() {
    same(
        "func i32 f() {\n auto n = 1\n auto n = n + 1\n auto mut m = n\n m = 4\n auto result = { auto inner = m\n inner }\n result\n}\n",
        "fn f() -> i32 { let n = 1; let n = n + 1; let mut m = n; m = 4; let result = { let inner = m; inner }; result }",
    );
    same(
        "func i32 f(auto: i32) { auto }\n",
        "fn f(auto: i32) -> i32 { auto }",
    );
}

#[test]
fn rust_round_trips() {
    let rust = r#"
//! Module docs.
use std::collections::HashMap;

/// A counter.
pub fn tally(words: &[&str]) -> HashMap<String, usize> {
    let mut map = HashMap::new();
    for w in words {
        *map.entry(w.to_string()).or_insert(0) += 1;
    }
    let total: usize = map.values().sum();
    if total == 0 { return map; }
    match total {
        1 => println!("one"),
        n if n > 10 => {
            let big = n;
            println!("{big}");
        }
        _ => {}
    }
    map
}

unsafe extern "system" fn proc_(h: isize, msg: u32) -> isize {
    if msg == 2 { return 0; }
    let Some(x) = Some(h) else { return 1 };
    x
}
"#;
    let mika = verify::round_trip(rust).unwrap_or_else(|e| panic!("{}", e.message));
    assert!(mika.contains("func HashMap<String, usize> tally(words: &[&str]) {"));
    assert!(mika.contains("    mut map = HashMap::new()\n"));
    assert!(mika.contains("    total: usize = map.values().sum()\n"));
    assert!(from_rust("fn func() {}").is_err());
}

#[test]
fn scoped_builtin_imports_preserve_rust_types_and_aliases() {
    same(
        "import { c_void, c_char as Character, c_long, c_ulonglong, } from @c\nimport { Path, PathBuf } from @path\nimport { desktop_glass, SignalBridge } from @uikit\nfunc *mut c_void keep(p: *mut c_void) { return p }\n",
        "use ::std::ffi::{c_void,c_char as Character,c_long,c_ulonglong,}; use ::std::path::{Path,PathBuf}; use ::mui_runtime::native::{desktop_glass,SignalBridge}; fn keep(p: *mut c_void) -> *mut c_void { p }",
    );
    let multi = to_rust("import {\n c_void, // preserved\n c_int\n}\nfrom\n@c\n").unwrap();
    assert!(multi.contains("// preserved"));
    syn::parse_file(&multi).unwrap();
    for source in [
        "import { Window } from @uikit",
        "import { * } from @c",
        "import { c_void } from @unknown",
        "import { } from @c",
        "import { c_int c_long } from @c",
        "import { c_int as } from @c",
    ] {
        assert!(to_rust(source).is_err(), "{source}");
    }
}

#[test]
fn precise_c_abi_aliases_compile_and_call() {
    let source = r#"import { c_void, c_char, c_long, c_uint, CString } from @c
import { AtomicU64, Ordering, fence } from @atomic
import { File } from @fs
import { Mutex, Arc } from @sync
import { HashMap } from @collections
import { Duration } from @time
extern "C" func *mut c_void echo(p: *mut c_void) {
    return p
}
func void main() {
    let n: c_uint = 42;
    let p = &n as *const c_uint as *mut c_void;
    let callback: extern "C" fn(*mut c_void) -> *mut c_void = echo;
    assert_eq!(callback(p), p);
    let state = AtomicU64::new(0);
    state.store(7, Ordering::Release);
    fence(Ordering::SeqCst);
    assert_eq!(state.load(Ordering::Acquire), 7);
    let state = Arc::new(Mutex::new(HashMap::<u32, Duration>::new()));
    state.lock().unwrap().insert(1, Duration::from_secs(3));
    assert_eq!(state.lock().unwrap()[&1].as_secs(), 3);
    assert_eq!(File::open(file!()).unwrap().metadata().unwrap().is_file(), true);
    assert_eq!(std::mem::size_of::<c_long>(), std::mem::size_of::<std::ffi::c_long>());
    assert_eq!(std::mem::size_of::<c_char>(), 1);
    assert_eq!(CString::new("ok").unwrap().as_bytes(), b"ok");
}
"#;
    let rust = to_rust(source).unwrap();
    let dir = std::env::temp_dir().join(format!("mikasa-precise-c-abi-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    let input = dir.join("main.rs");
    let binary = dir.join(format!("main{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&input, &rust).unwrap();
    let out = std::process::Command::new("rustc")
        .args(["--edition=2021"])
        .arg(&input)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{rust}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(std::process::Command::new(&binary)
        .status()
        .unwrap()
        .success());
}

#[test]
fn precise_atomic_imports_match_rust() {
    same(
        "import { AtomicU64, Ordering, fence } from @atomic\nfunc u64 count(a: &AtomicU64) { return a.load(Ordering::Acquire) }\n",
        "use ::std::sync::atomic::{AtomicU64,Ordering,fence}; fn count(a: &AtomicU64) -> u64 { a.load(Ordering::Acquire) }",
    );
}
