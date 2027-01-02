//! Objects with exported functions from the static native compiler.
use astra_vm::native::{compile_object, Target};
use mikasa_syntax::program::parse_program;

#[test]
fn functions_become_symbols_on_both_systems() {
    let program = parse_program("func int add(a: int, b: int) {\n    return a + b\n}\n");
    assert!(program.errors.is_empty(), "{:?}", program.errors);
    let coff = compile_object(&program, Target::WindowsX64).unwrap();
    let elf = compile_object(&program, Target::LinuxX64).unwrap();
    assert!(coff.starts_with(&[0x64, 0x86]) && elf.starts_with(b"\x7fELF"));
    assert!(coff.windows(4).any(|at| at == b"add\0"));
}

#[test]
fn a_function_that_needs_the_runtime_is_refused() {
    let program = parse_program("func hello() {\n    println(\"hi\")\n}\n");
    assert!(compile_object(&program, Target::LinuxX64).is_err());
}
