use std::path::Path;

#[test]
fn kernel_example_compiles() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native/managed_kernel.mika");
    mikasa_managed::cc::compile_llvm(&source, true).unwrap();
}

/// A kernel entry keeps its arguments below the frame pointer: the LLVM frame must hold them.
#[test]
fn llvm_frames_hold_the_arguments_of_a_kernel() {
    let source = std::env::temp_dir().join(format!("mikasa_kernel_{}.mika", std::process::id()));
    std::fs::write(
        &source,
        "#[kernel]\nfunc int sum(a: int, b: int, c: int, d: float, e: float, f: bool) { return a + b + c }\n\
         println(sum(1, 2, 3, 4.0, 5.0, true))\n",
    )
    .unwrap();
    let built = mikasa_managed::cc::compile_llvm(&source, false);
    std::fs::remove_file(&source).unwrap();
    let (ir, _, _) = built.unwrap();
    assert!(
        !ir.contains("ptr %frame, i64 -"),
        "an access below the frame"
    );
}
