#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const SOURCE: &str = include_str!("../../../tests/fixtures/owned_vector_result.mika");
const EXPECTED: &str = include_str!("../../../tests/fixtures/owned_vector_result.expected");

struct Scratch(PathBuf);

impl Scratch {
    fn new(data: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "astra-own-result-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&dir) {
                Ok(()) => {
                    fs::write(dir.join("main.mika"), data).unwrap();
                    return Self(dir);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("scratch test directory: {e}"),
            }
        }
    }

    fn command(&self, exe: impl AsRef<Path>) -> Command {
        let mut command = Command::new(exe.as_ref());
        command
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .env_remove("RUSTC")
            .env_remove("CARGO");
        command
    }

    fn astra(&self, args: &[&str]) -> Output {
        self.command(env!("CARGO_BIN_EXE_astra"))
            .args(args)
            .output()
            .unwrap()
    }

    fn windows_or_linux(&self) -> Output {
        let (target, name) = if cfg!(windows) {
            ("windows-x86_64", "check.exe")
        } else {
            ("linux-x86_64", "check")
        };
        success(self.astra(&["native", "--target", target, "main.mika", "-o", name]));
        self.command(self.0.join(name)).output().unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn owned_result_moves_out_the_payload_and_reclaims_discarded_results() {
    let s = Scratch::new(SOURCE);
    let expected = EXPECTED.replace("\r\n", "\n");
    assert_eq!(success(s.astra(&["run", "--owned", "main.mika"])), expected);
    assert_eq!(success(s.windows_or_linux()), expected);
    #[cfg(feature = "jit")]
    assert_eq!(success(s.astra(&["jit", "main.mika"])), expected);
}

#[test]
fn checked_result_cannot_reuse_moved_results_or_forge_payload_kinds() {
    let reused = r#"
func Result<Vec<int>,int> make() { return Ok([1]) }
func main() {
    result = make()
    moved = result
    match moved { Ok(data) => println(data[0]), Err(_) => {} }
    match result { Ok(data) => println(data[0]), Err(_) => {} }
}
"#;
    for (source, diagnostic) in [
        (reused, "moved"),
        (
            "func Result<Vec<int>,int> make() { return Ok([true]) }\nfunc main() {}",
            "requires Int, got Bool",
        ),
        (
            "func Result<Vec<int>,Vec<int>> make() { return Err([false]) }\nfunc main() {}",
            "requires Int, got Bool",
        ),
    ] {
        let s = Scratch::new(source);
        let out = s.astra(&[
            "check",
            "--native",
            "--target",
            "windows-x86_64",
            "main.mika",
        ]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && stderr.contains(diagnostic),
            "{stderr}"
        );
    }
    let nested = Scratch::new(
        "func Result<Vec<Vec<int>>,int> make() { return Ok([[4, 5]]) }\nfunc main() { println(make().unwrap()[0][1]) }",
    );
    assert_eq!(success(nested.windows_or_linux()), "5\n");
}

#[test]
fn byte_vector_result_checks_the_bound_before_producing_output() {
    // Keep this a real immutable UTF-8 input, not a native-only test hook.
    let source = format!(
        r#"
import {{ portable_utf8_to_bytes, portable_scalar_slice_bytes }} from @portable_data
func main() {{
    match portable_utf8_to_bytes("{}") {{
        Ok(bytes) => println(bytes.len(), bytes[0], bytes[bytes.len() - 1]),
        Err(code) => println("unexpected {{}}", code),
    }}
    match portable_utf8_to_bytes("{}") {{
        Ok(_) => println("unexpected"),
        Err(code) => println("{{}}", code),
    }}
    match portable_scalar_slice_bytes("{}", 0, 0) {{
        Ok(_) => println("unexpected"),
        Err(code) => println("{{}}", code),
    }}
}}
"#,
        "x".repeat(65_536),
        "x".repeat(65_537),
        "x".repeat(65_537),
    );
    let s = Scratch::new(&source);
    let expected = "65536 120 120\n-1\n-1\n";
    assert_eq!(success(s.astra(&["run", "main.mika"])), expected);
    assert_eq!(success(s.windows_or_linux()), expected);
}

#[test]
fn result_preserves_the_active_payload_across_propagation() {
    for (src, expected) in [
        (
            r#"func Result<Vec<int>,Vec<int>> collect(ok: bool) {
    if ok { return Ok([5, 7]) }
    return Err([9, 11])
}
func Result<int,Vec<int>> head(ok: bool) {
    values = collect(ok)?
    return Ok(values[0])
}
func main() {
    match collect(true) { Ok(data) => println(data[1]), Err(_) => {} }
    match collect(false) { Ok(_) => {}, Err(err) => println(err[1]) }
    match head(true) { Ok(n) => println(n), Err(_) => {} }
    match head(false) { Ok(_) => {}, Err(err) => println(err[0]) }
}"#,
            "7\n11\n5\n9\n",
        ),
        (
            r#"struct Info {
    qty: int,
    good: bool,
}
struct Problem {
    retry: bool,
    info: Info,
}
func Result<Info,Problem> check(n: int) {
    if n > 8 { return Err(Problem { retry: true, info: Info { qty: n - 8, good: false } }) }
    return Ok(Info { qty: n, good: true })
}
func Result<int,Problem> read(n: int) {
    row = check(n)?
    return Ok(row.qty)
}
func main() {
    match read(3) { Ok(x) => println(x), Err(_) => {} }
    match read(10) { Ok(_) => {}, Err(problem) => println(problem.info.qty) }
}"#,
            "3\n2\n",
        ),
    ] {
        let s = Scratch::new(src);
        assert_eq!(success(s.astra(&["run", "--owned", "main.mika"])), expected);
        assert_eq!(success(s.windows_or_linux()), expected);
        #[cfg(feature = "jit")]
        assert_eq!(success(s.astra(&["jit", "main.mika"])), expected);
    }
}

#[test]
fn nested_results_move_only_the_selected_child() {
    let s = Scratch::new(
        r#"func Result<Result<Vec<int>,int>,bool> vec_nested(n: int) {
    if n < 0 { return Err(false) }
    if n == 0 { return Ok(Err(7)) }
    return Ok(Ok([n, n + 1]))
}
func Result<int,bool> take(n: int) {
    v = vec_nested(n)?
    return match v {
        Ok(data) => Ok(data[1]),
        Err(code) => Ok(code),
    }
}
func main() {
    match take(4) { Ok(x) => println(x), Err(_) => println(-1) }
    match take(0) { Ok(x) => println(x), Err(_) => println(-1) }
    match take(-1) { Ok(x) => println(x), Err(_) => println(-1) }
}"#,
    );
    let expected = "5\n7\n-1\n";
    assert_eq!(success(s.astra(&["run", "main.mika"])), expected);
    assert_eq!(success(s.astra(&["run", "--owned", "main.mika"])), expected);
    assert_eq!(success(s.windows_or_linux()), expected);
    #[cfg(feature = "jit")]
    assert_eq!(success(s.astra(&["jit", "main.mika"])), expected);
}
