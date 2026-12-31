use std::fs;

#[test]
fn missing_file_import_is_refused() {
    let dir = std::env::temp_dir().join(format!("mika-missing-import-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.mika");
    for spec in ["./gone.mika", "gone.mika", "./gone", "../gone.rs"] {
        fs::write(
            &main,
            format!("import gone from \"{spec}\"\nfunc main() {{}}\n"),
        )
        .unwrap();
        let error = match astra_vm::loader::load_runnable(&main) {
            Ok(_) => panic!("{spec} was accepted"),
            Err(error) => error,
        };
        assert!(error.contains("file not found"), "{spec}: {error}");
    }
    fs::remove_dir_all(&dir).unwrap();
}
