//! Raw memory in `unsafe` blocks of the static native compiler.
use astra_vm::native::{compile, Target};
use mikasa_syntax::program::parse_program;

#[test]
fn raw_memory_needs_an_unsafe_block() {
    let program = parse_program("func main() {\n    p = mem_alloc(8)\n    println(p)\n}\n");
    assert!(program.errors.is_empty(), "{:?}", program.errors);
    let refused = compile(&program, Target::WindowsX64).unwrap_err();
    assert!(refused.contains("needs an `unsafe` block"), "{refused}");
}

#[test]
fn raw_memory_compiles_for_both_systems() {
    let source = include_str!("../../../examples/native/raw_memory.mika");
    let program = parse_program(source);
    assert!(program.errors.is_empty(), "{:?}", program.errors);
    for target in [Target::WindowsX64, Target::LinuxX64] {
        compile(&program, target).unwrap();
    }
}
