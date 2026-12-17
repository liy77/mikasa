//! Exercise the same checked vector source in the real CLI backends.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Project(PathBuf);
impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-vector-mutation-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }

    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("not-installed"))
            .args(args)
            .output()
            .unwrap()
    }

    fn run_binary(&self, path: &Path) -> Output {
        Command::new(self.0.join(path))
            .env("PATH", self.0.join("not-installed"))
            .output()
            .unwrap()
    }

    fn source(&self, source: &str) {
        fs::write(self.0.join("main.mika"), source).unwrap();
    }

    fn native(&self) -> Output {
        let exe = if cfg!(windows) {
            "main.exe"
        } else {
            "main-aot"
        };
        let link = self.cli(&["native", "main.mika", "-o", exe]);
        assert!(
            link.status.success(),
            "{}",
            String::from_utf8_lossy(&link.stderr)
        );
        self.run_binary(Path::new(exe))
    }

    fn pe(&self) {
        let link = self.cli(&[
            "native",
            "--target",
            "windows-x86_64",
            "main.mika",
            "-o",
            "cross.exe",
        ]);
        assert!(
            link.status.success(),
            "{}",
            String::from_utf8_lossy(&link.stderr)
        );
        let bytes = fs::read(self.0.join("cross.exe")).unwrap();
        let header = u32::from_le_bytes(bytes[60..64].try_into().unwrap()) as usize;
        assert_eq!(&bytes[header..header + 6], b"PE\0\0\x64\x86");
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ok(out: Output, expected: &[u8]) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout, expected);
}

fn failed(out: Output, reason: &str) {
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains(reason), "expected {reason:?}, got {stderr}");
}

#[test]
fn vector_methods_preserve_expected_order_and_scalar_types() {
    let dir = Project::new();
    dir.source(
        r#"
func main() {
    mut values: Vec<int> = []
    values.clear()
    values.truncate(9223372036854775807)
    println(values.is_empty())
    for i in 0..520 { values.push(i) }
    mut index = 1
    println(values.swap_remove(index), values[index], values.len())
    mut end = values.len() - 1
    println(values.swap_remove(end), values.len())
    values.truncate(2)
    values.truncate(10)
    println(values[0], values[1], values.len())
    values.clear()
    values.push(99)
    println(values[0], values.len())
    mut flags: Vec<bool> = [true, false, true, false]
    println(flags.swap_remove(0), flags[0], flags.len())
    flags.truncate(0)
    flags.push(false)
    println(flags.pop().unwrap(), flags.is_empty())
}
"#,
    );
    let expected = b"true\n1 519 519\n518 518\n0 519 2\n99 1\ntrue false 3\nfalse true\n";
    ok(dir.cli(&["run", "--owned", "main.mika"]), expected);
    dir.pe();
    ok(dir.native(), expected);
    #[cfg(feature = "jit")]
    ok(
        dir.cli(&["jit", "main.mika", "--repeat", "2"]),
        &expected.repeat(2),
    );
}

#[test]
fn signed_lengths_and_invalid_swap_indices_trap_before_access() {
    for (body, reason) in [
        (
            "mut x: Vec<int> = []; x.truncate(-1);",
            "vector length must be nonnegative",
        ),
        (
            "mut x: Vec<int> = [1]; x.truncate(-1);",
            "vector length must be nonnegative",
        ),
        (
            "mut x: Vec<int> = []; println(x.swap_remove(0));",
            "vector index out of bounds",
        ),
        (
            "mut x: Vec<int> = [1]; println(x.swap_remove(-1));",
            "vector index out of bounds",
        ),
        (
            "mut x: Vec<bool> = [true]; println(x.swap_remove(1));",
            "vector index out of bounds",
        ),
        (
            "mut x: Vec<int> = [1,2]; x.truncate(1); println(x.swap_remove(1));",
            "vector index out of bounds",
        ),
    ] {
        let dir = Project::new();
        dir.source(&format!("func main() {{ {body} }}"));
        failed(dir.cli(&["run", "--owned", "main.mika"]), reason);
        failed(dir.native(), reason);
        #[cfg(feature = "jit")]
        failed(dir.cli(&["jit", "main.mika"]), reason);
    }
}

#[test]
fn vector_mutations_cannot_write_through_shared_borrows() {
    for method in ["clear()", "truncate(0)", "swap_remove(0)"] {
        let dir = Project::new();
        dir.source(&format!(
            r#"
func main() {{
    mut values: Vec<int> = [4, 5, 6]
    view = &values;
    view.{method};
}}
"#
        ));
        let result = dir.cli(&["check", "--native", "main.mika"]);
        failed(result, "shared");
    }
}
