//! Check actual Rust output and diagnostics, not only macro spelling.
use mikasa_syntax::tokenizer::tokenizer::Tokenizer;
use std::{fs, process::Command};

fn transpile(src: &str) -> String {
    mikasa_parser::parser::parse(Tokenizer::new(src.to_owned()).tokenize())
}

#[test]
fn dbg_is_not_a_format_macro() {
    let rust = transpile(
        r#"
func main() {
    n = 7
    dbg(n)
    dbg!(n)
    dbg("value $n")
    dbg!("value $n")
    dbg()
    dbg(1, 2)
}
"#,
    );
    assert_eq!(rust.matches("dbg!(n)").count(), 2, "{rust}");
    assert_eq!(rust.matches("dbg!(format!").count(), 2, "{rust}");
    assert!(rust.contains("dbg!()"), "{rust}");
    assert!(rust.contains("dbg!(1, 2)"), "{rust}");
}

#[test]
fn generated_rust_returns_the_value_and_evaluates_operands_once() {
    let rust = transpile(
        r#"
func int tick(n: int) {
    println("tick")
    return n + 1
}
func main() {
    x = dbg(tick(40))
    println(x + 1)
    dbg("x=$x")
    dbg!(x, 9)
    dbg()
}
"#,
    );
    let tmp = std::env::temp_dir().join(format!("mikasa-dbg-rust-{}", std::process::id()));
    fs::create_dir(&tmp).unwrap();
    let source = tmp.join("debug.rs");
    let binary = tmp.join(format!("debug{}", std::env::consts::EXE_SUFFIX));
    fs::write(&source, &rust).unwrap();
    let compile = Command::new("rustc")
        .args(["--edition", "2021", "-o"])
        .arg(&binary)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}\n{rust}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&binary).output().unwrap();
    assert!(run.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).replace("\r\n", "\n"),
        "tick\n42\n"
    );
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("tick(40) = 41"), "{stderr}");
    assert!(stderr.contains("\"x=41\""), "{stderr}");
    assert!(
        stderr.contains("x = 41") && stderr.contains("9 = 9"),
        "{stderr}"
    );
    fs::remove_file(source).unwrap();
    fs::remove_file(&binary).unwrap();
    let pdb = binary.with_extension("pdb");
    if pdb.is_file() {
        fs::remove_file(pdb).unwrap();
    }
    fs::remove_dir(tmp).unwrap();
}
