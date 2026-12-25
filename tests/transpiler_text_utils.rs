//! The same pure text helpers agree in generated Rust, Astra, and .ast files.
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static ID: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mikasa-text-utils-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("properties.kson"),
            "name = \"text_utils_test\"\nversion = \"0.1.0\"\nedition = 2021\n",
        )
        .unwrap();
        Self(dir)
    }

    fn mikasa(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env("CARGO_NET_OFFLINE", "true")
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("CFORGE_TARGET")
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}\n{}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

#[test]
fn pure_text_helpers_agree_in_source_artifact_and_rust() {
    let f = Fixture::new();
    fs::write(
        f.0.join("main.mika"),
        r#"
import { split_once, split_words, strip_prefix, strip_suffix } from mika

#[needs()]
func pure_calls() {
    _pair = split_once("a=b", "=");
    _words = split_words("a b");
    _prefix = strip_prefix("a:b", "a:");
    _suffix = strip_suffix("a:b", ":b");
}

func main() {
    pure_calls();
    fields = split_once("café::água::sol", "::").unwrap();
    println(fields.0);
    println(fields.1);
    empty_separator = split_once("π", "").unwrap();
    println(empty_separator.0.len());
    println(empty_separator.1);
    println(split_once("a", "=").is_none());
    println(split_words("  café chá água\t\n ").join("|"));
    println(split_words(" \n").len());
    println(strip_prefix("🦜olá", "🦜").unwrap());
    println(strip_suffix("fim🐦🐦", "🐦").unwrap());
    println(strip_prefix("x", "y").is_none());
    println(strip_suffix("x", "y").is_none());
    println(strip_prefix("original", "").unwrap());
}
"#,
    )
    .unwrap();
    let expected =
        "café\nágua::sol\n0\nπ\ntrue\ncafé|chá|água\n0\nolá\nfim🐦\ntrue\ntrue\noriginal\n";
    assert_eq!(stdout(f.mikasa(&["vm", "run", "main.mika"])), expected);
    stdout(f.mikasa(&["vm", "build", "main.mika"]));
    let artifact = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&f.0)
        .env("PATH", f.0.join("no-tools"))
        .env_remove("CARGO")
        .env_remove("RUSTC")
        .args(["vm", "run", "main.ast"])
        .output()
        .unwrap();
    assert_eq!(stdout(artifact), expected);
    stdout(f.mikasa(&["build", "--backend", "rust", "main.mika"]));
    let generated = Command::new("cargo")
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", f.0.join("artifacts"))
        .current_dir(f.0.join("dist/rust"))
        .output()
        .unwrap();
    assert_eq!(stdout(generated), expected);
}

#[test]
fn vm_does_not_coerce_wrong_argument_types_or_arity() {
    let f = Fixture::new();
    for (name, args) in [
        ("split_once", "7, \"=\""),
        ("split_words", "\"x\", \"y\""),
        ("strip_prefix", "\"x\""),
        ("strip_suffix", "\"abc\", true"),
    ] {
        fs::write(
            f.0.join("main.mika"),
            format!("import {{ {name} }} from mika\nfunc main() {{ {name}({args}); }}\n"),
        )
        .unwrap();
        let result = f.mikasa(&["vm", "run", "main.mika"]);
        let message = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success(), "{message}");
        assert!(message.contains(&format!("{name} expects")), "{message}");
    }
}
