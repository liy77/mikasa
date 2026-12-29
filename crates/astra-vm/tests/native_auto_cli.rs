//! `auto` bindings inferred from methods, fields and loop variables in native mode.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{env, fs, process::Command};

#[test]
fn auto_follows_methods_fields_and_loops() {
    let dir = env::temp_dir().join(format!("mikasa-auto-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir(&dir).unwrap();
    let main = dir.join("main.mika");
    let exe = dir.join(format!("main{}", env::consts::EXE_SUFFIX));
    fs::write(
        &main,
        "struct Pair { a: int, b: int }\n\
         func int size(t: str) { auto n = t.byte_len(); auto first = t.byte_at(0); return n + first }\n\
         func int left(p: Pair) { auto v = p.a; return v }\n\
         func main() {\n\
             println(size(\"abc\"))\n\
             println(left(Pair { a: 4, b: 5 }))\n\
             for i in 0..2 { auto twice = i * 2; println(twice) }\n\
         }\n",
    )
    .unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("native")
        .arg(&main)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(built.status.success(), "{built:?}");
    let out = Command::new(&exe).output().unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
        "100\n4\n0\n2\n"
    );
}
