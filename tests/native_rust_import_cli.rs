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
    // MSVC repeats the Rust library stem in codegen object names. Confirm
    // the generated adapter uses the compact name, while its receipt and
    // shared target remain in the original cache. The actual CI bind above
    // is the Windows linker regression, not a mocked linker test.
    let generated = home.join("mikasa-native-adapters/rust-sources");
    let source_dir = fs::read_dir(&generated)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let generated_manifest = fs::read_to_string(source_dir.join("Cargo.toml")).unwrap();
    assert!(generated_manifest.contains("[lib]\nname=\"mika_abi\""));
    assert!(home.join("mikasa-native-adapters/target").is_dir());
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
    #[cfg(feature = "jit")]
    {
        // This fixture owns its temporary Cargo home. Change only a copied
        // test adapter after binding and verify JIT fails before native code
        // is called, even when the receipt's source fingerprint is unchanged.
        let module_name = format!(
            "adapter-{}-{}.mika",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let wrapper = fs::read_dir(root.join(".mikasa/cargo"))
            .unwrap()
            .filter_map(|d| d.ok())
            .filter_map(|d| fs::read_to_string(d.path().join(&module_name)).ok())
            .find(|s| s.contains("mikasa_native_add"))
            .unwrap();
        let snapshot = wrapper
            .split('"')
            .find(|s| s.ends_with(std::env::consts::DLL_SUFFIX))
            .unwrap();
        let mut bytes = fs::read(snapshot).unwrap();
        bytes.push(0);
        fs::write(snapshot, bytes).unwrap();
        fail(jit(), "digest mismatch");
    }
}

#[test]
fn declarative_runtime_and_prepare_require_explicit_trust_and_respect_cli_overrides() {
    let scratch = Scratch(std::env::temp_dir().join(format!(
        "mikasa project with spaces - prepare-{}",
        std::process::id()
    )));
    fs::create_dir(&scratch.0).unwrap();
    let root = &scratch.0;
    let config = r#"name = "configured"
version = "0.1.0"
$rust_adapters
    helper = "./helper.rs"
    internal = "./local-crate"
$runtime
    entry = "main.mika"
    backend = "native"
    services = true
    timeout_seconds = 30
"#;
    write(root, "properties.kson", config);
    write(root, "mikasa.toml", "[project]\nentry = 'wrong.mika'\n");
    write(root, "helper.rs", "pub fn twice(a:i64)->i64{a*2}\n");
    write(
        root,
        "local-crate/Cargo.toml",
        "[package]\nname='configured-local'\nversion='0.1.0'\nedition='2021'\n[workspace]\n",
    );
    write(root, "local-crate/src/lib.rs", "pub fn answer()->i64{42}\n");
    write(root,"local-crate/build.rs","fn main(){std::fs::write(std::env::var(\"MIKASA_PREPARE_TEST_MARKER\").unwrap(),b\"trusted\").unwrap();}\n");
    write(root,"main.mika","import { twice } from \"./helper.rs\"\nimport { answer } from \"./local-crate\"\nfunc main(){println(twice(21));println(answer())}\n");
    write(root, "simple.mika", "func main(){println(7)}\n");
    fs::create_dir(root.join("sub")).unwrap();
    // The adapter manager already uses its dedicated shared Cargo cache.
    // This fixture has no registry packages, so a local isolated home is
    // enough for the locked Rust build path.
    let home = root.join("cargo-home");
    fs::create_dir(&home).unwrap();
    let marker = root.join("trusted-build-marker");
    let cli = |cwd: &Path, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(cwd)
            .env("CARGO_HOME", &home)
            .env("MIKASA_PREPARE_TEST_MARKER", &marker)
            .env_remove("CARGO_TARGET_DIR")
            .args(args)
            .output()
            .unwrap()
    };
    fail(cli(root, &["run"]), "not prepared");
    let _ = cli(root, &["check"]);
    let _ = cli(root, &["build"]);
    fail(cli(root, &["prepare", "--offline"]), "--trust");
    assert!(!marker.exists());
    assert!(!root.join(".mikasa/cargo").exists());
    ok(Command::new("cargo")
        .current_dir(root)
        .env("CARGO_HOME", &home)
        .args([
            "generate-lockfile",
            "--offline",
            "--manifest-path",
            "local-crate/Cargo.toml",
        ])
        .output()
        .unwrap());
    let lock = fs::read(root.join("local-crate/Cargo.lock")).unwrap();
    ok(cli(root, &["prepare", "--offline", "--trust"]));
    assert!(marker.is_file(), "trusted build script did not execute");
    assert_eq!(
        fs::read_to_string(root.join("properties.kson")).unwrap(),
        config
    );
    assert_eq!(fs::read(root.join("local-crate/Cargo.lock")).unwrap(), lock);
    assert_eq!(ok(cli(&root.join("sub"), &["run"])).trim(), "42\n42");
    // The two-command workflow continues to run with no Rust tools on PATH.
    // The build marker proves that no trusted build script ran implicitly.
    fs::remove_file(&marker).unwrap();
    let offline_run = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(root)
        .env("PATH", "")
        .env("CARGO_HOME", &home)
        .env("MIKASA_PREPARE_TEST_MARKER", &marker)
        .args(["run"])
        .output()
        .unwrap();
    assert_eq!(ok(offline_run).trim(), "42\n42");
    assert!(!marker.exists());
    assert_eq!(
        ok(cli(root, &["run", "--backend", "vm", "simple.mika"])).trim(),
        "7"
    );
    assert!(
        !cli(root, &["run", "--no-services"]).status.success(),
        "adapter should require explicit effective services"
    );
    write(root, "helper.rs", "pub fn twice(a:i64)->i64{a*3}\n");
    fail(cli(root, &["run"]), "stale");
    ok(cli(root, &["prepare", "--offline", "--trust"]));
    assert_eq!(ok(cli(root, &["run"])).trim(), "63\n42");
}
