use mikasa_syntax::{comptime, macros, tokenizer::tokenizer::Tokenizer};
use std::{
    fs,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

#[test]
fn macro_expanded_fixture_emits_real_rust_and_executes() {
    let source = include_str!("../../../examples/native/declarative_macros.mika");
    let expanded = macros::expand_source(source).unwrap();
    let selected = comptime::lower_source(&expanded.source).unwrap();
    let rust = mikasa_parser::parser::parse(Tokenizer::new(selected.into_owned()).tokenize());
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "mikasa-macro-rust-emission-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("main.rs"), &rust).unwrap();
    let executable = dir.join(if cfg!(windows) { "macro.exe" } else { "macro" });
    let output = Command::new("rustc")
        .args(["--edition", "2021"])
        .arg(dir.join("main.rs"))
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{rust}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = Command::new(&executable).output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "true\ntrue\ntrue\ntrue\ntrue\n"
    );
    fs::remove_dir_all(dir).unwrap();
}
