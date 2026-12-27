//! Transpile checks for Mikasa language features (wrappers, keypaths, actors, …).

use mikasa_syntax::tokenizer::tokenizer::Tokenizer;

fn transpile(src: &str) -> String {
    let tokens = Tokenizer::new(src.to_string()).tokenize();
    mikasa_parser::parser::parse(tokens)
}

#[test]
fn codable_struct_emits_serde_derive() {
    let rust = transpile("codable struct User { name: string  age: int }\n");
    assert!(
        rust.contains("Serialize") && rust.contains("Deserialize"),
        "missing serde derive: {rust}"
    );
    assert!(rust.contains("struct User"), "got: {rust}");
}

#[test]
fn codable_emits_encoder_and_to_json() {
    let rust = transpile(
        "codable struct User { name: string  age: int }\n\
         u = User { name: \"a\".to_string(), age: 1 }\n\
         js = u.to_json()\n\
         back = decode(User, js)\n",
    );
    assert!(
        rust.contains("struct JSONEncoder"),
        "encoder missing: {rust}"
    );
    assert!(
        rust.contains("struct JSONDecoder"),
        "decoder missing: {rust}"
    );
    assert!(
        rust.contains("fn to_json(&self)"),
        "to_json missing: {rust}"
    );
    assert!(
        rust.contains("fn from_json(s: &str)"),
        "from_json missing: {rust}"
    );
    assert!(
        rust.contains("JSONDecoder::new().decode::<User>"),
        "decode sugar missing: {rust}"
    );
}

#[test]
fn keypath_emits_helper() {
    let rust = transpile(
        "struct Person { name: string }\n\
         kp = \\Person.name\n",
    );
    assert!(
        rust.contains("__MikaKeyPath"),
        "missing keypath helper: {rust}"
    );
    assert!(rust.contains("&__r.name"), "got: {rust}");
}

#[test]
fn actor_emits_mutex_wrapper() {
    let rust = transpile(
        "actor Counter {\n\
           count: int\n\
           func void inc(self) { self.count += 1 }\n\
           func int get(self) { return self.count }\n\
         }\n",
    );
    assert!(rust.contains("Mutex"), "got: {rust}");
    assert!(rust.contains("CounterInner"), "got: {rust}");
    assert!(rust.contains("fn inc(&self"), "got: {rust}");
}

#[test]
fn result_builder_rewrites_body() {
    let rust = transpile(
        "@resultBuilder\n\
         struct IntList {}\n\
         impl IntList {\n\
           func Vec<int> build_block(parts: Vec<int>) { return parts }\n\
         }\n\
         @IntList\n\
         func Vec<int> demo() {\n\
           1\n\
           2\n\
         }\n",
    );
    assert!(
        rust.contains("IntList::build_block"),
        "builder call missing: {rust}"
    );
}

#[test]
fn property_wrapper_lowers_checked_writes_instead_of_changing_field_type() {
    let rust = mikasa_parser::transpile_source("struct Form { @Clamped(0,120) age: int }\nfunc main() {\n mut f = Form { age: 150 }\n f.age = 25\n println(f.age)\n}\n");
    assert!(!rust.contains("compile_error"), "{rust}");
    assert!(rust.contains("__mika_wrapped_Form_age"), "{rust}");
    assert!(rust.contains("__mika_wrapped_clamp"), "{rust}");
    assert!(
        transpile("@propertyWrapper\nstruct Old { wrapped_value:int }\n").contains("compile_error")
    );
}
/// Programs written before the names were snake_case still build.
#[test]
fn old_spellings_of_markers_and_observers_still_work() {
    let rust = transpile(
        "@resultBuilder\nstruct IntList {}\nimpl IntList { func Vec<int> buildBlock(parts: Vec<int>) { return parts } }\n@IntList\nfunc Vec<int> demo() {\n 1\n 2\n}\nclass T {\n temp: String {\n willSet { println!(\"{}\", newValue) }\n didSet { println!(\"{}\", oldValue) }\n }\n}\n",
    );
    assert!(rust.contains("IntList::buildBlock"), "{rust}");
    assert!(rust.contains("newValue: String"), "{rust}");
    assert!(rust.contains("let oldValue ="), "{rust}");
    let source = "@propertyWrapper(field)\nfunc int Twice(value: int) { return value+value }\nstruct R { @Twice n: int }\nfunc main() { r = R { n: 2 }\n println(r.n) }\n";
    let rust = mikasa_parser::transpile_source(source);
    assert!(!rust.contains("compile_error"), "{rust}");
}

#[test]
fn observers_emit_getter_setter() {
    let rust = transpile(
        "class Thermometer {\n\
           temp: f64 {\n\
             will_set {\n println!(\"{}\", new_value)\n }\n\
             did_set { println!(\"{}\", old_value) }\n\
           }\n\
         }\n",
    );
    let tight = rust.replace(' ', "");
    assert!(!tight.contains("),}") && !tight.contains("),\n"), "{rust}");
    assert!(rust.contains("__temp"), "storage missing: {rust}");
    assert!(rust.contains("fn temp(&self)"), "getter missing: {rust}");
    assert!(
        rust.contains("fn set_temp(&mut self"),
        "setter missing: {rust}"
    );
}

#[test]
fn rust_style_use_keeps_space_before_path() {
    // Regression: `use` was not in the spaced-keyword list, so
    // `use mocida::Color` fused to `usemocida::Color` and broke hoist.
    let rust = transpile(
        "use mocida::Color;\n\
         use mui_runtime::play3d::{self, CamPose};\n\
         pub func i32 f() { 1 }\n",
    );
    assert!(
        !rust.contains("usemocida") && !rust.contains("usemui_runtime"),
        "use fused onto path: {rust}"
    );
    assert!(
        rust.contains("use mocida::Color") || rust.contains("use  mocida::Color"),
        "missing spaced use: {rust}"
    );
}

#[test]
fn hash_in_format_and_string_literals_survives() {
    // Hex `#` in format strings / plain strings must not scramble the module.
    let rust = transpile(
        "use mocida::Color;\n\
         pub func String color_hex(r: u8) { format!(\"#{:02x}\", r) }\n\
         pub func String light() { return \"PointLight(color: #ffffff)\\n\"; }\n",
    );
    assert!(
        rust.contains("#{") || rust.contains("\"#"),
        "hash stripped from literals: {rust}"
    );
    assert!(
        !rust.contains("usemocida"),
        "use fused when hash present: {rust}"
    );
}
