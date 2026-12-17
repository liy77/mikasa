//! The presentation layer must never ornament program data or redirected streams.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-terminal-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, file: &str, text: &str) {
        fs::write(self.0.join(file), text).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(args)
            .current_dir(&self.0)
            .env("TERM", "xterm-256color")
            .env("CLICOLOR_FORCE", "1")
            .env_remove("NO_COLOR")
            .output()
            .unwrap()
    }

    #[cfg(target_os = "linux")]
    fn pty(&self, extra: &str, term: &str, no_color: bool) -> Output {
        let name = env!("CARGO_BIN_EXE_astra").replace('\'', "'\\''");
        let mut command = Command::new("script");
        command
            .args(["-q", "-e", "-c"])
            .arg(format!("'{name}' {extra}"))
            .arg("/dev/null")
            .current_dir(&self.0)
            .env("TERM", term)
            .env("CLICOLOR_FORCE", "1")
            .env_remove("CLICOLOR")
            .env_remove("NO_COLOR");
        if no_color {
            command.env("NO_COLOR", "");
        }
        command.output().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec())
        .unwrap()
        .replace("\r\n", "\n")
}

fn ansi(bytes: &[u8]) -> bool {
    bytes.windows(2).any(|window| window == b"\x1b[")
}

#[test]
fn redirected_help_check_build_and_errors_keep_stdout_and_stderr_separate() {
    let f = Fixture::new();
    f.write("good.mika", "func main() { println(42) }");
    let help = f.run(&["--help"]);
    assert!(help.status.success());
    assert!(help.stderr.is_empty());
    assert!(!ansi(&help.stdout));
    let help = text(&help.stdout);
    assert!(help.contains("\nExamples:\n"));
    assert!(help.contains("astra check --owned main.mika"));

    let version = f.run(&["--version"]);
    assert_eq!(
        text(&version.stdout),
        format!("astra {}\n", env!("CARGO_PKG_VERSION"))
    );

    let build = f.run(&["build", "good.mika", "-o", "good.ast"]);
    assert!(build.status.success(), "{build:?}");
    assert_eq!(text(&build.stdout), "compiled: good.ast\n");
    assert!(build.stderr.is_empty());
    assert!(fs::read(f.0.join("good.ast"))
        .unwrap()
        .starts_with(b"ASTRABC\0"));
    let native = f.run(&["check", "--native", "--target", "linux-x86_64", "good.mika"]);
    assert!(native.status.success(), "{native:?}");
    assert!(native.stdout.is_empty());
    assert!(native.stderr.is_empty());
    let checked = f.run(&["check", "--owned", "good.mika"]);
    assert!(checked.status.success(), "{checked:?}");
    assert_eq!(text(&checked.stdout), "checked ownership: good.mika\n");
    assert!(checked.stderr.is_empty());

    let invalid_arg = f.run(&["check", "--owned", "--native", "good.mika"]);
    assert_eq!(invalid_arg.status.code(), Some(2));
    assert!(invalid_arg.stdout.is_empty());
    assert!(!ansi(&invalid_arg.stderr));
    assert!(text(&invalid_arg.stderr).contains("cannot be used with"));
    let missing = f.run(&["build", "missing.mika"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(missing.stdout.is_empty());
    assert!(!ansi(&missing.stderr));
    assert!(text(&missing.stderr).contains("missing.mika"));
}

#[test]
fn program_and_data_stdout_and_statuses_stay_unchanged() {
    let f = Fixture::new();
    f.write(
        "program.mika",
        "func main() { println(\"out\"); eprintln(\"err\") }",
    );
    let program = f.run(&["run", "program.mika"]);
    assert!(program.status.success(), "{program:?}");
    assert_eq!(text(&program.stdout), "out\n");
    assert_eq!(text(&program.stderr), "err\n");

    f.write(
        "failure.mika",
        "func main() {\n    println(\"before\")\n    panic(\"boom\")\n}\n",
    );
    let failure = f.run(&["run", "failure.mika"]);
    assert_eq!(failure.status.code(), Some(1));
    assert_eq!(text(&failure.stdout), "before\n");
    assert!(text(&failure.stderr).contains("runtime error: boom"));
    assert!(!ansi(&failure.stderr));

    f.write("payload.json", "{\"data\":false}");
    let jq = f.run(&["jq", "-e", ".data", "payload.json"]);
    assert_eq!(jq.status.code(), Some(1));
    assert_eq!(text(&jq.stdout), "false\n");
    assert!(jq.stderr.is_empty());

    f.write("needle.txt", "abc");
    let fd = f.run(&["fd", "-0", "needle", "needle.txt"]);
    assert!(fd.status.success(), "{fd:?}");
    assert_eq!(fd.stdout, b"needle.txt\0");
    assert!(fd.stderr.is_empty());
    let du = f.run(&["du", "-0", "needle.txt"]);
    assert!(du.status.success(), "{du:?}");
    assert_eq!(du.stdout, b"3\tneedle.txt\0");
    assert!(du.stderr.is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn tty_styles_honor_empty_no_color_and_independent_stream_routing() {
    // Use the real terminal line discipline instead of forcing color in a pipe.
    // No extra test dependency: util-linux's script is standard on Linux CI.
    if !Command::new("script")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success() && text(&o.stdout).contains("util-linux"))
    {
        eprintln!("skipping PTY checks because util-linux script is unavailable");
        return;
    }
    let f = Fixture::new();
    f.write("good.mika", "func main() { println(42) }");
    f.write(
        "failure.mika",
        "func main() {\n    println(\"before\")\n    panic(\"boom\")\n}\n",
    );
    let help = f.pty("--help", "xterm-256color", false);
    assert!(help.status.success(), "{help:?}");
    assert!(ansi(&help.stdout));
    for (term, no_color) in [("xterm-256color", true), ("dumb", false)] {
        let plain = f.pty("--help", term, no_color);
        assert!(plain.status.success());
        assert!(
            !ansi(&plain.stdout),
            "help with TERM={term} NO_COLOR={no_color}: {plain:?}"
        );
        assert!(text(&plain.stdout).contains("Examples:"));
    }
    let help = f.pty("--help > help.out", "xterm-256color", false);
    assert!(help.status.success());
    assert!(!ansi(&fs::read(f.0.join("help.out")).unwrap()));

    let build = f.pty("build good.mika -o good.ast", "xterm-256color", false);
    assert!(build.status.success(), "{build:?}");
    assert!(ansi(&build.stdout));
    assert!(text(&build.stdout).contains("good.ast"));
    let plain = f.pty("build good.mika -o good.ast", "xterm-256color", true);
    assert!(plain.status.success());
    assert!(!ansi(&plain.stdout));
    assert_eq!(text(&plain.stdout), "compiled: good.ast\n");

    let native = f.pty(
        "check --native --target linux-x86_64 good.mika",
        "xterm-256color",
        false,
    );
    assert!(native.status.success(), "{native:?}");
    assert!(text(&native.stdout).contains("checked native:"));
    let native = f.pty(
        "check --native --target linux-x86_64 good.mika > checked.out",
        "xterm-256color",
        false,
    );
    assert!(native.status.success(), "{native:?}");
    assert!(fs::read(f.0.join("checked.out")).unwrap().is_empty());

    let error = f.pty("run failure.mika > data.out", "xterm-256color", false);
    assert_eq!(error.status.code(), Some(1), "{error:?}");
    assert!(ansi(&error.stdout));
    let diagnostic = text(&error.stdout);
    assert!(diagnostic.contains("--> failure.mika"));
    assert!(diagnostic.contains("Call stack:"));
    assert_eq!(fs::read(f.0.join("data.out")).unwrap(), b"before\n");
    let error = f.pty(
        "run failure.mika 2> diagnostic.out",
        "xterm-256color",
        false,
    );
    assert_eq!(error.status.code(), Some(1), "{error:?}");
    assert_eq!(text(&error.stdout), "before\n");
    let error = fs::read(f.0.join("diagnostic.out")).unwrap();
    assert!(!ansi(&error));
    assert!(text(&error).contains("runtime error: boom"));

    f.write(
        "location.mika",
        "func int inner() { return 1 / 0 }\nfunc int outer() { return inner() }\nouter()",
    );
    let location = f.pty("run location.mika", "xterm-256color", false);
    assert_eq!(location.status.code(), Some(1), "{location:?}");
    let diagnostic = text(&location.stdout);
    assert!(diagnostic.contains("--> location.mika:1"), "{diagnostic}");
    assert!(diagnostic.contains("1 | func int inner() { return 1 / 0 }"));
    assert!(diagnostic.contains("in inner"));

    let syntax = f.pty(
        "check --owned --native good.mika 2> args.out",
        "xterm-256color",
        false,
    );
    assert_eq!(syntax.status.code(), Some(2), "{syntax:?}");
    let error = fs::read(f.0.join("args.out")).unwrap();
    assert!(!ansi(&error));
    assert!(text(&error).contains("cannot be used with"));
}
