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
