//! Class lowering: struct + constructor + instance methods, emitted at
//! module level so sibling functions can reference the type.

use mikasa_syntax::tokenizer::tokenizer::Tokenizer;

fn transpile(src: &str) -> String {
    let tokens = Tokenizer::new(src.to_string()).tokenize();
    mikasa_parser::parser::parse(tokens)
}

const COUNTER: &str = "class Counter {\n\
  value: i32\n\
  Counter(value: i32) {\n\
    self.value = value\n\
  }\n\
  i32 get() {\n\
    return self.value\n\
  }\n\
  i32 plus(n: i32) {\n\
    return self.value + n\n\
  }\n\
}\n";

#[test]
fn constructor_keeps_primitive_param() {
    let rust = transpile(COUNTER);
    assert!(
        rust.contains("pub fn new(value: i32) -> Self"),
        "ctor param dropped: {rust}"
    );
}

#[test]
fn methods_emit_with_self_and_params() {
    let rust = transpile(COUNTER);
    assert!(
        rust.contains("pub fn get(&self) -> i32"),
        "get missing: {rust}"
    );
    assert!(
        rust.contains("pub fn plus(&self, n: i32) -> i32"),
        "plus missing/params dropped: {rust}"
    );
}

#[test]
fn selfless_method_gets_implicit_self() {
    // A method that uses `self.x` in the body but doesn't declare `self`.
    let rust = transpile(
        "class G {\n  name: String\n  G(name: String) {\n    self.name = name\n  }\n  String hi() {\n    return \"x\"\n  }\n}\n",
    );
    assert!(
        rust.contains("pub fn hi(&self) -> String"),
        "selfless method dropped: {rust}"
    );
}

#[test]
fn class_emitted_at_module_level() {
    let rust = transpile(COUNTER);
    // struct/impl come before any `fn main`, not nested inside it.
    let struct_pos = rust.find("struct Counter").expect("struct");
    let main_pos = rust.find("fn main").unwrap_or(usize::MAX);
    assert!(struct_pos < main_pos, "class not at module level: {rust}");
    // No stray `;` terminating the impl block.
    assert!(
        !rust.contains("}\n};") && !rust.contains("    };"),
        "stray ; after impl: {rust}"
    );
}

#[test]
fn static_method_has_no_self() {
    let rust = transpile(
        "class Vec2 {\n  x: f64\n  y: f64\n  Vec2(x: f64, y: f64) {\n    self.x = x\n    self.y = y\n  }\n  static Vec2 zero() {\n    return Vec2 { x: 0.0, y: 0.0 }\n  }\n}\n",
    );
    assert!(
        rust.contains("pub fn zero() -> Vec2") || rust.contains("pub fn zero() -> Self"),
        "static zero should have no &self: {rust}"
    );
    assert!(
        !rust.contains("fn zero(&self)"),
        "static zero must not take &self: {rust}"
    );
}

#[test]
fn mut_self_emits_mut_ref() {
    let rust = transpile(
        "class Bag {\n  n: i32\n  Bag(n: i32) {\n    self.n = n\n  }\n  void bump(mut self) {\n    self.n = self.n + 1\n  }\n}\n",
    );
    assert!(
        rust.contains("pub fn bump(&mut self)"),
        "mut self → &mut self: {rust}"
    );
}

#[test]
fn reassignment_inside_method_no_shadow() {
    let rust = transpile(
        "class C {\n  v: i32\n  C(v: i32) {\n    self.v = v\n  }\n  i32 step() {\n    mut x = 0\n    x = self.v\n    return x\n  }\n}\n",
    );
    assert!(
        rust.contains("let mut x") && rust.contains("x = self.v"),
        "reassignment must not inject a second let: {rust}"
    );
    assert!(
        !rust.contains("let x = self.v"),
        "shadowed let on reassignment: {rust}"
    );
}

const PAIR: &str = "class Pair<A, B> {
  first: A
  second: B
  Pair(first: A, second: B) {
    self.first = first
    self.second = second
  }
  void replace(mut self, value: B) {
    self.second = value
  }
}
";

#[test]
fn generic_pair_executes_with_owned_noncopy_fields() {
    let main = r#"func main() {
    mut p = Pair::new(7, "before".to_string())
    p.replace("after".to_string())
    println(p.second)
}
"#;
    let generated = transpile(&format!("{PAIR}{main}"));
    let dir = std::env::temp_dir().join(format!("mikasa-pair-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("pair.rs");
    let exe = dir
        .join("pair-test")
        .with_extension(std::env::consts::EXE_EXTENSION);
    let test = r#"#[test] fn exercise() {
        struct NeitherCloneNorCopy(String);
        let mut p = Pair::new(NeitherCloneNorCopy(String::from("a")), String::from("b"));
        p.replace(String::from("c"));
        assert_eq!((&p.first.0, p.second.as_str()), (&String::from("a"), "c"));
    }"#;
    std::fs::write(&src, format!("{generated}\n{test}")).unwrap();
    let compile = std::process::Command::new("rustc")
        .arg("--test")
        .arg(&src)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{generated}\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    assert!(std::process::Command::new(&exe).status().unwrap().success());
    let compile = std::process::Command::new("rustc")
        .arg(&src)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{generated}\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let out = std::process::Command::new(&exe).output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "after");
    let wrong = transpile(&format!(
        "{PAIR}{}",
        main.replace("p.replace(\"after\".to_string())", "p.replace(false)")
    ));
    std::fs::write(&src, wrong).unwrap();
    let rejected = std::process::Command::new("rustc")
        .arg(&src)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("mismatched types"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn bounded_member_class_has_specific_diagnostic() {
    let rust = transpile(&PAIR.replace("Pair<A, B>", "Pair<A: Clone, B>"));
    assert!(
        rust.contains("inline class members require plain type parameters"),
        "{rust}"
    );
}

#[test]
fn generic_class_accepts_multiline_parameters_and_trailing_comma() {
    let rust = transpile(&PAIR.replace("Pair<A, B> {", "Pair<\n A,\n B,\n>\n{"));
    assert!(rust.contains("impl<A, B> Pair<A, B>"), "{rust}");
    assert!(
        rust.contains("pub fn replace(&mut self, value: B)"),
        "{rust}"
    );
}
