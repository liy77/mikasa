//! Cross-backend tests for counted loops, including a real compiled Rust project.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "mikasa-repeat-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::write(
            root.join("properties.kson"),
            "name = 'mikasa_repeat_test'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        Self(root)
    }

    fn source(&self, src: &str) {
        fs::write(self.0.join("main.mika"), src).unwrap();
    }

    fn mikasa(&self, args: &[&str]) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
        cmd.args(args)
            .current_dir(&self.0)
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("CFORGE_TARGET")
            .env("CARGO_NET_OFFLINE", "true");
        if args[0] == "vm" {
            cmd.env("PATH", self.0.join("empty-path"))
                .env_remove("RUSTC")
                .env_remove("CARGO");
        }
        cmd.output().unwrap()
    }
    fn rust(&self) -> Output {
        success(self.mikasa(&["build", "--backend", "rust", "main.mika"]));
        Command::new("cargo")
            .args(["run", "--offline", "--quiet"])
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_TARGET_DIR", self.0.join("artifacts"))
            .current_dir(self.0.join("dist/rust"))
            .output()
            .unwrap()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn count_is_evaluated_once_and_loop_exits_agree_on_all_backends() {
    let p = Project::new();
    p.source(
        r#"
func int repeat(n: int) { return n + 1 }
func int count() { println("count"); return 2 }
func int early() {
    repeat 10 { return 42 }
    return 0
}
#[needs(io)]
func main() {
    mut total = 0
    repeat count() + 1 {
        repeat 2 { total += 1 }
    }
    println(total)
    repeat -3 { println("must not run") }
    repeat 0 { println("must not run") }
    mut n = 3
    repeat n {
        n -= 1
        if n == 2 { continue }
        println(n)
        if n == 1 { break }
    }
    println(early())
    println(repeat(4))
    repeat repeat(1) { println("again") }
}
"#,
    );
    let expected = "count\n6\n1\n42\n5\nagain\nagain\n";
    assert_eq!(success(p.mikasa(&["vm", "run", "main.mika"])), expected);
    success(p.mikasa(&["vm", "build", "main.mika"]));
    assert_eq!(success(p.mikasa(&["vm", "run", "main.ast"])), expected);
    assert_eq!(success(p.rust()), expected);
    for (target, out, magic) in [
        ("linux-x86_64", "application", &b"\x7fELF"[..]),
        ("windows-x86_64", "application.exe", &b"MZ"[..]),
    ] {
        success(p.mikasa(&[
            "vm",
            "build",
            "main.mika",
            "--native",
            "--target",
            target,
            "-o",
            out,
        ]));
        let executable = p.0.join(out);
        assert!(fs::read(&executable).unwrap().starts_with(magic));
        if (cfg!(all(target_os = "linux", target_arch = "x86_64")) && target == "linux-x86_64")
            || (cfg!(all(target_os = "windows", target_arch = "x86_64"))
                && target == "windows-x86_64")
        {
            assert_eq!(
                success(Command::new(executable).output().unwrap()),
                expected
            );
        }
    }
}

#[test]
fn repeat_preserves_effect_checks_in_the_count_and_body() {
    let p = Project::new();
    for body in ["repeat count() {}", "repeat 0 { println(1) }"] {
        p.source(&format!(
            "func int count() {{ println(1); return 0 }}\n#[needs()]\nfunc main() {{ {body} }}\n"
        ));
        for args in [
            &["vm", "run", "main.mika"][..],
            &[
                "vm",
                "build",
                "main.mika",
                "--native",
                "--target",
                "linux-x86_64",
            ][..],
            &["build", "--backend", "rust", "main.mika"][..],
        ] {
            let output = p.mikasa(args);
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{body} {args:?}");
            assert!(
                error.contains("requires capability io"),
                "{body} {args:?}: {error}"
            );
        }
    }
}

#[test]
fn boolean_is_not_an_integer_count() {
    let p = Project::new();
    p.source("func main() { repeat true { println(1) } }");

    let reject = |backend: &str, output: Output, diagnostic: &str| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success(),
            "{backend} accepted a boolean count: {output:?}"
        );
        assert!(
            stderr.contains(diagnostic),
            "{backend} should report {diagnostic:?}, got: {stderr}"
        );
    };

    reject(
        "VM",
        p.mikasa(&["vm", "run", "main.mika"]),
        "integer endpoints required in a for range",
    );

    for (target, output) in [
        ("linux-x86_64", "invalid-application"),
        ("windows-x86_64", "invalid-application.exe"),
    ] {
        reject(
            target,
            p.mikasa(&[
                "vm",
                "build",
                "main.mika",
                "--native",
                "--target",
                target,
                "-o",
                output,
            ]),
            "range end requires Int, got Bool",
        );
        assert!(
            !p.0.join(output).exists(),
            "{target} wrote an executable for an invalid repeat count"
        );
    }

    reject("Rust transpiler", p.rust(), "found `bool`");
}
