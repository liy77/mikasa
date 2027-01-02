use std::io::Write;

#[test]
fn minimal_main_is_lean_with_no_builtins() {
    let dir = std::env::temp_dir().join(format!("mikasa-lean-empty-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("minimal.mika");
    let mut file = std::fs::File::create(&source).unwrap();
    writeln!(file, "func int main() {{ return 0 }}").unwrap();
    let (_, meta, lean) = mikasa_managed::cc::compile_llvm(&source, false).unwrap();
    assert!(lean, "expected lean classification");
    assert!(meta.builtins.is_empty(), "builtins: {:?}", meta.builtins);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lean_link_emits_builtins_table_even_when_empty() {
    let dir = std::env::temp_dir().join(format!("mikasa-lean-ir-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("minimal.mika");
    std::fs::write(&source, "func int main() { return 0 }\n").unwrap();
    let out = dir.join("prog");
    let runtime = dir.join("libmikasa_managed_lean.a");
    std::fs::File::create(&runtime).unwrap();
    let err = mikasa_managed::build_llvm(&source, &out, &runtime);
    assert!(err.is_err(), "clang missing is fine; IR must still be written");
    let module = out.with_extension("ll");
    let ir = std::fs::read_to_string(&module).unwrap_or_else(|e| panic!("{module:?}: {e}"));
    assert!(ir.contains("@mikasa_builtins = constant [0 x ptr] []"));
    assert!(ir.contains("ptr @mikasa_builtins"));
    let _ = std::fs::remove_dir_all(&dir);
}