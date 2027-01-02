use std::io::Write;
use std::path::Path;

#[test]
fn prelude_sync_builtins_are_not_lean() {
    assert!(!mikasa_managed::rt::linked_for_lean("sync::yield_now"));
    assert!(mikasa_managed::rt::linked_for_lean("println"));

    let dir = std::env::temp_dir().join(format!("mikasa-llvm-lean-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("sync.mika");
    let mut file = std::fs::File::create(&source).unwrap();
    writeln!(file, "func main() {{ sync::yield_now(); println(\"ok\") }}").unwrap();
    let (_, _, lean) = mikasa_managed::cc::compile_llvm(&source, false).unwrap();
    assert!(!lean, "prelude sync builtins need the full runtime");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn println_only_program_is_lean() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../skills/mikasa-programming/examples/answer.mika");
    let (_, _, lean) = mikasa_managed::cc::compile_llvm(&source, false).unwrap();
    assert!(lean);
}
