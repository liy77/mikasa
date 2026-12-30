//! Scripting compatibility and status stream checks through the real CLI.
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
        loop {
            let path = std::env::temp_dir().join(format!(
                "mikasa-cli-diagnostics-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .env("TERM", "xterm-256color")
            .env("CLICOLOR_FORCE", "1")
            .env_remove("NO_COLOR")
            .args(args)
            .output()
            .unwrap();
        assert!(
            !out.stdout.contains(&0x1b),
            "unexpected ANSI in stdout: {out:?}"
        );
        assert!(
            !out.stderr.contains(&0x1b),
            "unexpected ANSI in stderr: {out:?}"
        );
        out
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn redirected_check_preserves_location_rows_and_output_streams() {
    let f = Fixture::new();
    fs::write(f.0.join("broken.mika"), "func main() {\n    println(1)\n").unwrap();
    let rejected = f.run(&["check", "broken.mika"]);
    assert_eq!(rejected.status.code(), Some(1));
    assert!(rejected.stdout.is_empty());
    let err = String::from_utf8(rejected.stderr).unwrap();
    assert!(
        err.contains("error:") && err.contains("--> broken.mika:"),
        "{err}"
    );
    assert!(
        !err.contains(" | "),
        "redirected diagnostics should not have a source preview: {err}"
    );

    fs::write(f.0.join("ok.mika"), "func main() { println(1) }\n").unwrap();
    let checked = f.run(&["check", "ok.mika"]);
    assert!(checked.status.success());
    assert!(checked.stderr.is_empty());
    let plain = String::from_utf8(checked.stdout).unwrap();
    assert!(
        plain.contains("+ check passed") && plain.contains("no issues"),
        "{plain}"
    );
}

#[test]
fn check_refuses_declarations_in_rust_order() {
    let f = Fixture::new();
    fs::write(
        f.0.join("rust.mika"),
        "func bits(a: int, b: int) -> int {\n    let sum: int = a & b\n    return sum\n}\nfunc main() { println(bits(6, 3)) }\n",
    )
    .unwrap();
    let refused = f.run(&["check", "rust.mika"]);
    assert_eq!(refused.status.code(), Some(1));
    let err = String::from_utf8(refused.stderr).unwrap();
    for part in [
        "func int bits(...)",
        "--> rust.mika:1:",
        "`sum: TYPE = value`",
        "--> rust.mika:2:5",
    ] {
        assert!(err.contains(part), "{part}: {err}");
    }

    fs::write(
        f.0.join("mikasa.mika"),
        "func int bits(a: int, b: int) {\n    sum: int = a & b\n    return sum\n}\nfunc main() { println(bits(6, 3)) }\n",
    )
    .unwrap();
    let passed = f.run(&["check", "mikasa.mika"]);
    assert!(passed.status.success(), "{passed:?}");
}

#[test]
fn redirected_help_doctor_config_and_build_failure_are_plain() {
    let f = Fixture::new();
    let help = f.run(&["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("doctor"));

    let init = f.run(&["config", "init"]);
    assert!(init.status.success());
    let cfg = f.run(&["config"]);
    assert!(cfg.status.success());
    assert!(String::from_utf8_lossy(&cfg.stdout).contains("Config:"));

    let doctor = f.run(&["doctor"]);
    assert!(doctor.status.success());
    let plain = String::from_utf8(doctor.stdout).unwrap();
    assert!(plain.contains("cargo: not available") && plain.contains("Astra VM: built in"));

    fs::write(f.0.join("main.mika"), "func main() {}\n").unwrap();
    let missing = f.run(&["build", "--backend", "rust"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(missing.stdout.is_empty());
    assert!(String::from_utf8_lossy(&missing.stderr).starts_with("mikasa: Cargo is required"));
    assert!(!f.0.join("dist").exists());
}

#[test]
fn bundled_native_library_imports_are_recognized_by_check() {
    let f = Fixture::new();
    fs::write(
        f.0.join("stdlib.mika"),
        r#"
import { min } from @cmp
import { checked_add } from @num
import { count_ones } from @bits
import { reverse_ints } from @collections
import { count } from @iter
import { try_u8 } from @convert
import { equal_ints } from @slice
import { atomic_load } from @atomic
import { Mutex } from @sync
func main() {}
"#,
    )
    .unwrap();
    let checked = f.run(&["check", "stdlib.mika"]);
    assert!(checked.status.success(), "{checked:?}");
    let stderr = String::from_utf8_lossy(&checked.stderr);
    assert!(!stderr.contains("not found"), "{stderr}");
}

#[test]
fn version_is_one_line() {
    let f = Fixture::new();
    let out = f.run(&["--version"]);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(text.starts_with("mikasa v"), "{text}");
}

#[cfg(feature = "db")]
#[test]
fn vm_runs_blocking_services_outside_the_cli_runtime() {
    let f = Fixture::new();
    fs::write(
        f.0.join("main.mika"),
        "import { Db } from @db\nfunc main() { println(Db::open_postgres(\"postgres://u@127.0.0.1:1/x?connect_timeout=2\")) }\n",
    )
    .unwrap();
    let out = f.run(&["run", "--backend", "vm", "main.mika"]);
    assert!(out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stdout).starts_with('-'),
        "{out:?}"
    );
}
