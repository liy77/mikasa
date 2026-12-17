//! End-to-end collection tests: checked source -> real CLI -> machine code.
#![cfg(all(target_arch = "x86_64", target_os = "linux"))]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-vec-cli-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("create directory: {error}"),
            }
        }
    }

    fn program(&self, filename: &str, source: &str) -> PathBuf {
        let file = self.0.join(filename);
        fs::write(&file, source).unwrap();
        file
    }

    fn native(&self, file: &Path) -> PathBuf {
        let exe = file.with_extension("native");
        success(&self.astra(&["native"], file, Some(&exe)));
        exe
    }

    fn astra(&self, args: &[&str], file: &Path, output: Option<&Path>) -> Output {
        let mut astra = Command::new(env!("CARGO_BIN_EXE_astra"));
        astra.args(args).arg(file).env_clear();
        if let Some(output) = output {
            astra.arg("-o").arg(output);
        }
        astra.output().unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(result: &Output) {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

const COLLECTIONS: &str = r#"
func nested(depth: int) -> int {
    mut values: Vec<int> = Vec::new()
    for i in 0..8500 { values.push(i * 3) }
    values[2] = -7
    mut result = values[2] + values.pop().unwrap()
    if depth == 0 { return result }
    return result + nested(depth - 1)
}
func main() {
    mut source: Vec<int> = [5, 3]
    mut values = source
    mut count = values.len()
    values.push(count)
    println(values[1], values.pop().unwrap(), values.len(), nested(2))
    drop(values)
    mut flags: Vec<bool> = [true, false]
    flags[0] = false
    println(flags[0], flags.pop().unwrap(), flags.is_empty())
    flags.pop()
    flags.pop()
    println(flags.is_empty())
}
"#;
const EXPECTED: &[u8] = b"3 2 2 76470\nfalse false false\ntrue\n";

#[test]
fn vectors_run_without_source_vm_or_toolchain_in_aot() {
    let dir = Scratch::new();
    let source = dir.program("collections.mika", COLLECTIONS);
    let exe = dir.native(&source);
    fs::remove_file(source).unwrap();
    let result = Command::new(exe).env_clear().output().unwrap();
    success(&result);
    assert_eq!(result.stdout, EXPECTED);
}

#[test]
fn vectors_fail_closed_on_oob_empty_pop_limit_and_unavailable_target() {
    let dir = Scratch::new();
    for (i, (source, error)) in [
        (
            "func main() { mut xs: Vec<int> = [1]; println(xs[-1]); }",
            "vector index out of bounds",
        ),
        (
            "func main() { mut xs: Vec<int> = []; println(xs.pop().unwrap()); }",
            "cannot unwrap pop from an empty vector",
        ),
        (
            "func main() { mut xs: Vec<int> = []; repeat 1048575 { xs.push(1); } }",
            "vector allocation limit exceeded",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let source = dir.program(&format!("reject{i}.mika"), source);
        let exe = dir.native(&source);
        let result = Command::new(exe).env_clear().output().unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(error),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        #[cfg(feature = "jit")]
        {
            let result = dir.astra(&["jit"], &source, None);
            assert!(!result.status.success());
            assert!(
                String::from_utf8_lossy(&result.stderr).contains(error),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
    }

    let source = dir.program("win.mika", COLLECTIONS);
    let result = dir.astra(
        &["check", "--native", "--target", "windows-x86_64"],
        &source,
        None,
    );
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr)
        .contains("native Vec currently requires Linux x86-64"));
}

#[cfg(feature = "jit")]
#[test]
fn jit_collections_are_fresh_when_reusing_the_same_machine_code() {
    let dir = Scratch::new();
    let source = dir.program("jit-collections.mika", COLLECTIONS);
    let jit = dir.astra(&["jit", "--repeat", "3"], &source, None);
    success(&jit);
    assert_eq!(jit.stdout, EXPECTED.repeat(3));
}
