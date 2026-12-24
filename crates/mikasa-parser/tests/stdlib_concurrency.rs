//! Compile and run the actual Mikasa-generated library crates and example.
use mikasa_parser::parser::Parser;
use mikasa_syntax::tokenizer::tokenizer::Tokenizer;
use std::{
    env, fs,
    path::PathBuf,
    process::{Command, Output},
};

struct Fixture(PathBuf);
impl Drop for Fixture {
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
fn mikasa_atomic_and_sync_compile_and_execute_real_threads() {
    let f = Fixture(
        (0..100)
            .find_map(|i| {
                let dir =
                    env::temp_dir().join(format!("mikasa-concurrency-{}-{i}", std::process::id()));
                match fs::create_dir(&dir) {
                    Ok(()) => Some(dir),
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(e) => panic!("{e}"),
                }
            })
            .expect("fixture directory"),
    );
    let tokens =
        Tokenizer::new(include_str!("../../../examples/mikasa/atomic-sync.mika").to_string())
            .tokenize();
    let mut parser = Parser::new(tokens);
    let main = parser.parse();
    assert!(main.contains("use mikasa_atomic as atomic;"), "{main}");
    assert!(main.contains("use mikasa_sync as sync;"), "{main}");
    fs::write(f.0.join("main.rs"), &main).unwrap();
    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let mut link = Command::new(&rustc);
    link.current_dir(&f.0).args(["--edition=2021", "main.rs"]);
    for lib in ["atomic", "sync"] {
        assert!(Parser::std_module_crate_dependencies(lib).is_empty());
        let (_, source) = parser
            .std_lib_crates()
            .iter()
            .find(|(name, _)| name == lib)
            .expect("generated library");
        let crate_name = format!("mikasa_{lib}");
        let source_path = format!("{lib}.rs");
        let rlib = format!("lib{crate_name}.rlib");
        fs::write(f.0.join(&source_path), source).unwrap();
        ok(Command::new(&rustc)
            .current_dir(&f.0)
            .args([
                "--edition=2021",
                "--crate-type=rlib",
                "--crate-name",
                &crate_name,
                &source_path,
                "-o",
                &rlib,
            ])
            .output()
            .unwrap());
        link.args(["--extern", &format!("{crate_name}={rlib}")]);
    }
    let exe = f.0.join(format!("program{}", env::consts::EXE_SUFFIX));
    let output = link.arg("-o").arg(&exe).output().unwrap();
    assert!(
        output.status.success(),
        "generated main:\n{main}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    for _ in 0..4 {
        assert_eq!(
            ok(Command::new(&exe).output().unwrap()),
            "2000\ntrue\n5\n7\ntrue\n12\n21\ntrue\ntrue\n30\n2000\n42\n"
        );
    }
}
