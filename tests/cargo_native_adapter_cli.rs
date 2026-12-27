//! Real independent Cargo library + trusted scalar cdylib + Mikasa native app.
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
fn ok(out: Output) -> String {
    assert!(
        out.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
}
fn failed(out: Output, message: &str) {
    assert!(!out.status.success(), "unexpected success: {out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(message),
        "expected {message:?}: {out:?}"
    );
}
fn write(root: &Path, name: &str, contents: &str) {
    let p = root.join(name);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, contents).unwrap();
}
#[test]
fn native_cargo_bind_is_explicit_cached_typed_verified_and_not_rust_app_backend() {
    let dir =
        Scratch(std::env::temp_dir().join(format!("mikasa-native-cargo-{}", std::process::id())));
    fs::create_dir(&dir.0).unwrap();
    let root = &dir.0;
    write(
        root,
        "lib/Cargo.toml",
        "[package]\nname='score-core'\nversion='0.1.0'\nedition='2021'\n[workspace]\n",
    );
    write(
        root,
        "lib/src/lib.rs",
        "pub fn score(x:i64,y:i64)->i64{x.wrapping_mul(2).wrapping_add(y)}\n",
    );
    write(root,"adapter/Cargo.toml","[package]\nname='score-adapter'\nversion='0.1.0'\nedition='2021'\n[lib]\ncrate-type=['cdylib']\n[dependencies]\nscore-core={path='../lib'}\n[workspace]\n");
    write(
        root,
        "adapter/src/lib.rs",
        "#[no_mangle]\npub extern \"C\" fn score(x:i64,y:i64)->i64{score_core::score(x,y)}\n",
    );
    write(
        root,
        "exports.json",
        r#"[{"name":"score","symbol":"score","lane":"i64","arity":2}]"#,
    );
    write(root,"main.mika","import { score } from @cargo/score-core\nfunc main(){\nfor i in 0..512 { if score(20,2)!=42 { println(false); return } }\nprintln(true)\n}\n");
    let cache = root.join("cargo-home");
    fs::create_dir(&cache).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(root)
            .env("CARGO_HOME", &cache)
            .env_remove("CARGO_TARGET_DIR")
            .args(args)
            .output()
            .unwrap()
    };
    let run_native = ["run", "--backend", "native", "--services", "main.mika"];
    failed(run(&run_native), "not installed");
    let bind = [
        "cargo",
        "bind",
        "@cargo/score-core",
        "--manifest",
        "adapter/Cargo.toml",
        "--exports",
        "exports.json",
    ];
    failed(run(&bind), "--trust");
    assert!(!root.join(".mikasa/cargo").exists());
    ok(Command::new("cargo")
        .current_dir(root)
        .env("CARGO_HOME", &cache)
        .args([
            "generate-lockfile",
            "--offline",
            "--manifest-path",
            "adapter/Cargo.toml",
        ])
        .output()
        .unwrap());
    let mut trusted = bind.to_vec();
    trusted.push("--trust");
    ok(run(&trusted));
    let module = root.join(format!(
        ".mikasa/cargo/score-core/adapter-{}-{}.mika",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    let original = fs::read_to_string(&module).unwrap();
    assert!(original.contains("open_verified_linked"));
    assert!(!root.join(".mikasa/cargo/target").exists());
    failed(run(&trusted), "refusing to overwrite");
    assert_eq!(fs::read_to_string(&module).unwrap(), original);
    let native = ok(run(&run_native));
    assert_eq!(native.trim(), "true");
    let exe = if cfg!(windows) {
        "guest.exe"
    } else {
        "guest.elf"
    };
    ok(run(&[
        "build",
        "--backend",
        "native",
        "main.mika",
        "-o",
        exe,
    ]));
    let image = fs::read(root.join(exe)).unwrap();
    assert!(if cfg!(windows) {
        image.starts_with(b"MZ")
    } else {
        image.starts_with(b"\x7fELF")
    });
    write(
        root,
        "bad.mika",
        "import { missing } from @cargo/score-core\nfunc main(){println(1)}\n",
    );
    failed(
        run(&["run", "--backend", "native", "--services", "bad.mika"]),
        "does not export",
    );
    // Native load must reject a changed snapshot before attempting a call.
    let library = original
        .split('"')
        .find(|s| s.ends_with(std::env::consts::DLL_SUFFIX))
        .unwrap();
    let mut binary = fs::read(library).unwrap();
    binary.push(0);
    fs::write(library, binary).unwrap();
    failed(run(&run_native), "digest mismatch");
    ok(run(&["cargo", "unbind", "@cargo/score-core"]));
    assert!(!module.exists());
    assert!(Path::new(library).exists(), "shared cache must remain");
    failed(run(&run_native), "not installed");
}
