//! Ordinary .rs and local Cargo directory imports use explicitly prepared native adapters.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn write(root: &Path, path: &str, text: &str) {
    let p = root.join(path);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}
fn ok(out: Output) -> String {
    assert!(out.status.success(), "{out:?}");
    String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
}
fn fail(out: Output, what: &str) {
    assert!(!out.status.success(), "unexpected success {out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(what),
        "missing {what:?}: {out:?}"
    );
}
#[test]
fn prepared_rust_file_and_locked_internal_crate_use_native_aot_and_refuse_stale_sources() {
    let scratch =
        Scratch(std::env::temp_dir().join(format!("mikasa-natural-rust-{}", std::process::id())));
    fs::create_dir(&scratch.0).unwrap();
    let root = &scratch.0;
    let helper="pub fn add(a:i64,b:i64)->i64{a+b}\npub fn square(a:f64)->f64{a*a}\npub fn complex(a:String)->String{a}\npub unsafe fn unsafe_fn(a:i64)->i64{a}\n";
    write(root, "helper.rs", helper);
    write(
        root,
        "core/Cargo.toml",
        "[package]\nname='score-core'\nversion='0.1.0'\nedition='2021'\n[workspace]\n",
    );
    write(root, "core/src/lib.rs", "pub fn scale(x:i64)->i64{x*2}\n");
    write(
        root,
        "dev/Cargo.toml",
        "[package]\nname='dev-helper'\nversion='0.1.0'\nedition='2021'\n[workspace]\n",
    );
    write(root, "dev/src/lib.rs", "pub fn unused(){}\n");
    write(root,"internal-crate/Cargo.toml","[package]\nname='local-score'\nversion='0.1.0'\nedition='2021'\n[dependencies]\nscore-core={path='../core'}\n[dev-dependencies]\ndev-helper={path='../dev'}\n[workspace]\n");
    write(
        root,
        "internal-crate/src/lib.rs",
        "pub fn score(a:i64,b:i64)->i64{score_core::scale(a)+b}\n",
    );
    let app="import { add, square } from \"./helper.rs\"\nimport { score } from \"./internal-crate\"\nfunc main(){\n println(add(20,22)==42)\n println(square(6.0)==36.0)\n println(score(20,2)==42)\n}\n";
    write(root, "main.mika", app);
    let home = root.join("cargo-home");
    fs::create_dir(&home).unwrap();
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(root)
            .env("CARGO_HOME", &home)
            .env_remove("CARGO_TARGET_DIR")
            .args(args)
            .output()
            .unwrap()
    };
    let run = ["run", "--backend", "native", "--services", "main.mika"];
    #[cfg(feature = "jit")]
    let jit = || {
        // Adapter preparation must be explicit; the JIT only consumes the
        // checked wrapper and cached shared library. Neither Cargo nor rustc
        // is available on PATH for these invocations.
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(root)
            .env("PATH", "")
            .env("CARGO_HOME", &home)
            .args(["run", "--backend", "jit", "main.mika"])
            .output()
            .unwrap()
    };
    fail(cli(&run), "not prepared");
    #[cfg(feature = "jit")]
    {
        let out = jit();
        assert!(out.stdout.is_empty());
        fail(out, "not prepared");
    }
    fail(cli(&["rust", "bind", "helper.rs"]), "--trust");
    assert!(!root.join(".mikasa/cargo").exists());
    ok(Command::new("cargo")
        .current_dir(root)
        .env("CARGO_HOME", &home)
        .args([
            "generate-lockfile",
            "--offline",
            "--manifest-path",
            "internal-crate/Cargo.toml",
        ])
        .output()
        .unwrap());
    let original_lock = fs::read(root.join("internal-crate/Cargo.lock")).unwrap();
    ok(cli(&["rust", "bind", "helper.rs", "--trust"]));
    fail(cli(&run), "not prepared");
    ok(cli(&["rust", "bind", "internal-crate", "--trust"]));
    assert_eq!(
        fs::read(root.join("internal-crate/Cargo.lock")).unwrap(),
        original_lock
    );
    assert_eq!(ok(cli(&run)).trim(), "true\ntrue\ntrue");
    #[cfg(feature = "jit")]
    assert_eq!(ok(jit()).trim(), "true\ntrue\ntrue");
    let image = if cfg!(windows) {
        "guest.exe"
    } else {
        "guest.elf"
    };
    ok(cli(&[
        "build",
        "--backend",
        "native",
        "main.mika",
        "-o",
        image,
    ]));
    let bytes = fs::read(root.join(image)).unwrap();
    assert!(if cfg!(windows) {
        bytes.starts_with(b"MZ")
    } else {
        bytes.starts_with(b"\x7fELF")
    });
    // Editing the Mikasa app or emitting a machine-code guest is not a Rust change.
    write(root, "main.mika", &format!("// changed application\n{app}"));
    assert_eq!(ok(cli(&run)).trim(), "true\ntrue\ntrue");
    // Non-scalar and unsafe Rust exports are never synthesized.
    write(
        root,
        "bad.mika",
        "import { complex } from \"./helper.rs\"\nfunc main(){println(1)}\n",
    );
    fail(
        cli(&["run", "--backend", "native", "--services", "bad.mika"]),
        "does not export",
    );
    write(
        root,
        "helper.rs",
        &format!("{helper}\n// changed Rust source"),
    );
    fail(cli(&run), "stale");
    #[cfg(feature = "jit")]
    {
        let out = jit();
        assert!(out.stdout.is_empty());
        fail(out, "stale");
    }
    ok(cli(&["rust", "bind", "helper.rs", "--trust"]));
    assert_eq!(ok(cli(&run)).trim(), "true\ntrue\ntrue");
    write(root, "core/src/lib.rs", "pub fn scale(x:i64)->i64{x*3}\n");
    fail(cli(&run), "stale");
    #[cfg(feature = "jit")]
    {
        let out = jit();
        assert!(out.stdout.is_empty());
        fail(out, "stale");
    }
    ok(cli(&["rust", "bind", "internal-crate", "--trust"]));
    assert_eq!(ok(cli(&run)).trim(), "true\ntrue\nfalse");
    #[cfg(feature = "jit")]
    assert_eq!(ok(jit()).trim(), "true\ntrue\nfalse");
    write(root, "external.rs", "mod other; pub fn f(x:i64)->i64{x}\n");
    fail(
        cli(&["rust", "bind", "external.rs", "--trust"]),
        "external modules/includes",
    );
}
