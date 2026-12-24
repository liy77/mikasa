//! Compile and execute the real generated Rust reflect crate, retaining the
//! legacy heterogeneous API while checking the common typed access methods.
use mikasa_parser::parser::Parser;
use mikasa_syntax::tokenizer::tokenizer::Tokenizer;
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Output},
};
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn ok(output: Output) -> String {
    assert!(
        output.status.success(),
        "stdout={}\nstderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}
#[test]
fn rust_reflect_legacy_and_typed_accessors_compile_and_execute() {
    let temp = Temp(
        (0..100)
            .find_map(|i| {
                let p =
                    env::temp_dir().join(format!("mikasa-reflect-rust-{}-{i}", std::process::id()));
                match fs::create_dir(&p) {
                    Ok(()) => Some(p),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(e) => panic!("{e}"),
                }
            })
            .unwrap(),
    );
    let source = r#"
import { of } from @reflect
struct Person { name: string, age: int, rating: f64, visible: bool }
func main() {
    person = Person { name: "Ana", age: 37, rating: 2.5, visible: true }
    snap = of(&person)
    println(snap.type_name() == "Person")
    println(snap.field_name(0) == "age")
    println(snap.field_type("name") == "str")
    println(snap.get_int("age",-1) == 37)
    println(snap.get_int("name",99) == 99)
    println(snap.get_str("name","fallback") == "Ana")
    println(snap.get_float("rating",0.0) == 2.5)
    println(snap.get_bool("visible",false))
    println(snap.get("age").unwrap().show() == "37")
}
"#;
    let tokens = Tokenizer::new(source.to_owned()).tokenize();
    let mut parser = Parser::new(tokens);
    let main = parser.parse();
    let (_, lib) = parser
        .std_lib_crates()
        .iter()
        .find(|(name, _)| name == "reflect")
        .expect("reflect library");
    fs::write(temp.0.join("reflect.rs"), lib).unwrap();
    fs::write(temp.0.join("main.rs"), main).unwrap();
    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    ok(Command::new(&rustc)
        .current_dir(&temp.0)
        .args([
            "--edition=2021",
            "--crate-name",
            "mikasa_reflect",
            "--crate-type=rlib",
            "reflect.rs",
            "-o",
            "libmikasa_reflect.rlib",
        ])
        .output()
        .unwrap());
    ok(Command::new(&rustc)
        .current_dir(&temp.0)
        .args([
            "--edition=2021",
            "main.rs",
            "--extern",
            "mikasa_reflect=libmikasa_reflect.rlib",
            "-o",
            "main.exe",
        ])
        .output()
        .unwrap());
    assert_eq!(
        ok(Command::new(temp.0.join("main.exe")).output().unwrap()).replace("\r\n", "\n"),
        "true\n".repeat(9)
    );
}
