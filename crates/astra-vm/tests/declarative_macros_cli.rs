//! Run the same real source through every Astra front end and emitted native image.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "mikasa-macros-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn source(&self, name: &str, text: &str) {
        fs::write(self.0.join(name), text).unwrap();
    }
    fn astra(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-rust-fallback"))
            .args(args)
            .output()
            .unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn stdout(out: Output) -> String {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}
const FIXTURE: &str = include_str!("../../../examples/native/declarative_macros.mika");
const EXPECTED: &str = "true\ntrue\ntrue\ntrue\ntrue\n";
#[test]
fn declarative_macros_execute_in_all_astra_modes() {
    let p = Scratch::new();
    p.source("main.mika", FIXTURE);
    assert_eq!(stdout(p.astra(&["run", "main.mika"])), EXPECTED);
    assert_eq!(stdout(p.astra(&["run", "--owned", "main.mika"])), EXPECTED);
    #[cfg(feature = "jit")]
    assert_eq!(stdout(p.astra(&["jit", "main.mika"])), EXPECTED);
    let binary = if cfg!(windows) { "macro.exe" } else { "macro" };
    stdout(p.astra(&["build", "--native", "main.mika", "-o", binary]));
    assert_eq!(
        stdout(Command::new(p.0.join(binary)).env_clear().output().unwrap()),
        EXPECTED
    );
}
#[test]
fn malformed_macro_and_expanded_capability_are_rejected() {
    let p = Scratch::new();
    p.source(
        "bad.mika",
        "macro only(x: ident) { $x }\nfunc main() { only!(1+2) }",
    );
    #[allow(unused_mut)]
    let mut modes = vec![
        vec!["run"],
        vec!["run", "--owned"],
        vec!["check", "--native"],
    ];
    #[cfg(feature = "jit")]
    modes.push(vec!["jit"]);
    for mode in &modes {
        let mut args = mode.clone();
        args.push("bad.mika");
        let out = p.astra(&args);
        assert!(!out.status.success(), "{mode:?}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            err.contains("no rule") && err.contains("macro @"),
            "{mode:?}: {err}"
        );
    }
    p.source(
        "effect.mika",
        "macro effect() { println(42) }\n#[needs()]\nfunc main() { effect!() }",
    );
    for mode in modes {
        let mut args = mode.clone();
        args.push("effect.mika");
        let out = p.astra(&args);
        assert!(!out.status.success(), "{mode:?}");
    }
}

#[test]
fn metaprogramming_is_erased_before_all_native_backends() {
    let p = Scratch::new();
    p.source(
        "main.mika",
        include_str!("../../../examples/native/metaprogramming.mika"),
    );
    let expected = "true\n".repeat(10);
    assert_eq!(stdout(p.astra(&["run", "main.mika"])), expected);
    assert_eq!(stdout(p.astra(&["run", "--owned", "main.mika"])), expected);
    #[cfg(feature = "jit")]
    assert_eq!(stdout(p.astra(&["jit", "main.mika"])), expected);
    let binary = if cfg!(windows) { "meta.exe" } else { "meta" };
    stdout(p.astra(&["build", "--native", "main.mika", "-o", binary]));
    assert_eq!(
        stdout(Command::new(p.0.join(binary)).env_clear().output().unwrap()),
        expected
    );
    p.source(
        "bad.mika",
        "comptime_assert(false, \"broken layout\")\nfunc main(){println(\"unreachable\")}",
    );
    for mode in [
        &["run"][..],
        &["run", "--owned"][..],
        &["check", "--native"][..],
    ] {
        let mut args = mode.to_vec();
        args.push("bad.mika");
        let out = p.astra(&args);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert!(String::from_utf8_lossy(&out.stderr).contains("broken layout"));
    }
}
