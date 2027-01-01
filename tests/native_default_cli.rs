//! Test the public Mikasa entry point without Cargo, rustc, Astra, jq or awk
//! on PATH. Only the checked native compiler and built-in host tools run.
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mikasa-native-default-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::create_dir(path.join("empty-path")).unwrap();
        Self(path)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn put(&self, name: &str, contents: &str) {
        fs::write(self.path(name), contents).unwrap();
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
        cmd.args(args)
            .current_dir(&self.0)
            .env("PATH", self.path("empty-path"))
            .env_remove("CFORGE_TARGET");
        cmd
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn pipe(&self, args: &[&str], input: &[u8]) -> Output {
        let mut child = self
            .command(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ok(out: Output) -> Vec<u8> {
    assert!(
        out.status.success(),
        "{out:?}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

#[test]
fn tools_stream_stdin_without_other_programs() {
    let f = Fixture::new();
    let docs = b"{\"name\":\"sun\",\"level\":\"info\"}\n{\"name\":\"moon\",\"level\":\"WARN\"}\n";
    assert_eq!(
        ok(f.pipe(&["jq", "-r", r#"select(.level == "WARN") | .name"#], docs)),
        b"moon\n"
    );
    assert_eq!(
        f.pipe(&["jq", "-e", ".missing"], docs).status.code(),
        Some(1)
    );
    let invalid = f.pipe(&["jq", ".broken["], b"");
    assert_eq!(invalid.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&invalid.stderr).starts_with("jq: invalid filter:"));
    let text = b"stay alpha\r\nskip BETA\nstay beta";
    assert_eq!(
        ok(f.pipe(&["grep", "-Fin", "beta"], text)),
        b"2:skip BETA\n3:stay beta\n"
    );
    assert_eq!(
        ok(f.pipe(&["rg", "-E", "^stay.*"], text)),
        b"stay alpha\nstay beta\n"
    );
    assert_eq!(f.pipe(&["grep", "missing"], text).status.code(), Some(1));
    assert_eq!(
        f.pipe(&["grep", "stay", "missing"], text).status.code(),
        Some(2)
    );
    assert_eq!(
        ok(f.pipe(&["awk", "-F", ",", "{print $2}"], b"a,b,c\nx,,z\n")),
        b"b\n\n"
    );
    assert_eq!(
        ok(f.pipe(&["awk", "{print NR, NF, $2}"], b" a \tb c\none\n")),
        b"1 3 b\n2 1 \n"
    );
    assert_eq!(
        f.pipe(&["awk", "{system(\"not-available\")}"], text)
            .status
            .code(),
        Some(2)
    );
}

#[test]
fn filesystem_tools_and_native_target_compile() {
    let f = Fixture::new();
    f.put("one.txt", "hello");
    let found = ok(f.run(&["fd", "one", "."]));
    assert!(String::from_utf8_lossy(&found).contains("one.txt"));
    assert!(String::from_utf8_lossy(&ok(f.run(&["du", "one.txt"]))).contains("5"));
    f.put("main.mika", "func main() { println(42) }");
    ok(f.run(&["build", "--target", "windows-x86_64"]));
    assert!(fs::read(f.path("dist/main.exe"))
        .unwrap()
        .starts_with(b"MZ"));
    ok(f.run(&["build", "--target", "linux-x86_64"]));
    assert!(fs::read(f.path("dist/main.native"))
        .unwrap()
        .starts_with(b"\x7fELF"));
    ok(f.run(&["check", "--backend", "native", "--target", "windows-x86_64"]));
    // The old artifact must never be interpreted as a standalone executable.
    ok(f.run(&["build", "--backend", "vm"]));
    assert!(fs::read(f.path("dist/main.ast"))
        .unwrap()
        .starts_with(b"ASTRABC"));
    assert_eq!(ok(f.run(&["run", "dist/main.ast"])), b"42\n");
    assert_eq!(ok(f.run(&["run", "--backend", "vm"])), b"42\n");
}

#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
#[test]
fn default_native_run_build_and_exit_status_without_rust_tools() {
    let f = Fixture::new();
    f.put("main.mika", "func main() { println(42) }");
    assert_eq!(ok(f.run(&["run"])), b"42\n");
    assert!(!f.path("dist").exists());
    ok(f.run(&["build"]));
    let exe = if cfg!(windows) {
        "dist/main.exe"
    } else {
        "dist/main.native"
    };
    assert!(f.path(exe).is_file());
    assert_eq!(ok(Command::new(f.path(exe)).output().unwrap()), b"42\n");
    assert!(!f.path("dist/rust").exists());
    // A second build must not silently overwrite an existing file.
    assert!(!f.run(&["build"]).status.success());
    let file = f.path("custom.mika");
    f.put(
        "custom.mika",
        "#[needs(process)]\nfunc main() { native_exit(17) }",
    );
    let out = f.run(&["run", file.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(17), "{out:?}");
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[test]
fn apple_silicon_runs_and_builds_natively() {
    let f = Fixture::new();
    f.put(
        "main.mika",
        "class A { n: int }\nfunc main() { a = A { n: 41 }\n println(a.n + 1) }",
    );
    assert_eq!(ok(f.run(&["run"])), b"42\n");
    ok(f.run(&["check"]));
    ok(f.run(&["build"]));
    let built = Command::new(f.path("dist/main.native")).output().unwrap();
    assert_eq!(ok(built), b"42\n");
}

#[cfg(not(any(
    all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ),
    all(target_os = "macos", target_arch = "aarch64")
)))]
#[test]
fn unsupported_host_has_a_clear_error_and_explicit_vm_option() {
    let f = Fixture::new();
    f.put("main.mika", "func main() { println(42) }");
    let result = f.run(&["run"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("no native backend"));
    assert_eq!(ok(f.run(&["run", "--backend", "vm"])), b"42\n");
}

#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
#[test]
fn explicit_services_and_owned_routes() {
    let f = Fixture::new();
    f.put(
        "main.mika",
        r#"
import { buffer_write_text, buffer_get } from @buffer
import { sha256, hex_encode } from @data
func main() {
    size = buffer_write_text(0,"abc")
    n = sha256(0,size,64,32)
    println(hex_encode(64,n,128,64))
    println(buffer_get(128))
}
"#,
    );
    assert_eq!(ok(f.run(&["run"])), b"64\n98\n");
    let refused = f.run(&["run", "--no-services"]);
    assert!(!refused.status.success(), "{refused:?}");
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("--services"),
        "{refused:?}"
    );
    assert_eq!(ok(f.run(&["run", "--services"])), b"64\n98\n");
    assert_eq!(
        ok(f.run(&["run", "--services", "--timeout-seconds", "0"])),
        b"64\n98\n"
    );
    let denied = f.run(&["run", "--timeout-seconds", "0"]);
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("--services"));
    f.put(
        "main.mika",
        r#"
import { Buffer } from @buffer
import { stdin_pending, stdin_read_into } from @io
func main() {
    b = Buffer::alloc(2)
    println(stdin_pending())
    println(stdin_read_into(b))
    println(stdin_pending())
    println(stdin_read_into(b))
    println(stdin_pending())
    println(stdin_read_into(b))
    b.free()
}
"#,
    );
    assert_eq!(
        ok(f.pipe(&["run", "--services", "--timeout-seconds", "0"], b"abc")),
        b"3\n2\n1\n1\n1\n0\n"
    );
    f.put("main.mika", "func main() { println(42) }");
    ok(f.run(&["lock"]));
    ok(f.run(&["build", "--locked"]));
    ok(f.run(&["build", "--backend", "vm", "--owned"]));
    assert_eq!(
        ok(f.run(&["run", "--backend", "vm", "--owned", "dist/main.ast"])),
        b"42\n"
    );
}

#[test]
fn direct_tool_parser_matches_full_command_tree_for_help_and_errors() {
    let f = Fixture::new();
    for tool in ["jq", "grep", "rg", "awk", "fd", "du"] {
        let direct = f.run(&[tool, "--help"]);
        let full = f.run(&["--verbose", tool, "--help"]);
        assert!(direct.status.success(), "{tool}: {direct:?}");
        assert_eq!(direct.status.code(), full.status.code(), "{tool}");
        assert_eq!(direct.stdout, full.stdout, "{tool}: help");
        assert_eq!(direct.stderr, full.stderr, "{tool}: help stderr");
    }
    for args in [
        &["grep", "--not-a-real-option"][..],
        &["jq", "--"][..],
        &["awk", "--"][..],
    ] {
        let direct = f.run(args);
        let mut full_args = vec!["--verbose"];
        full_args.extend_from_slice(args);
        let full = f.run(&full_args);
        assert_eq!(direct.status.code(), Some(2), "{args:?}");
        assert_eq!(direct.status.code(), full.status.code(), "{args:?}");
        assert_eq!(direct.stderr, full.stderr, "{args:?}: diagnostic");
    }
    let input = b"prefix WARN\nignore\n";
    assert_eq!(
        ok(f.pipe(&["grep", "-F", "WARN"], input)),
        ok(f.pipe(&["--verbose", "grep", "-F", "WARN"], input))
    );
}
