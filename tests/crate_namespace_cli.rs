//! Native root-relative named imports reuse checked module/adapter resolution.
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
fn crate_namespace_resolves_root_nested_sources_and_prepared_rust_without_fallback() {
    let scratch = Scratch(
        std::env::temp_dir().join(format!("mikasa-crate-namespace-{}", std::process::id())),
    );
    fs::create_dir(&scratch.0).unwrap();
    let root = scratch.0.join("project");
    fs::create_dir(&root).unwrap();
    write(
        &root,
        "properties.kson",
        "name = 'namespace_test'\nversion = '0.1.0'\n",
    );
    write(
        &root,
        "shared/values.mika",
        "pub(crate) func int base(){return 20}\nprivate func int secret(){return 99}\n",
    );
    write(
        &root,
        "math/ops.mika",
        "import { base } from crate::shared::values\npub func int total(){return base()+22}\n",
    );
    write(
        &root,
        "math/nested/mod.mika",
        "pub func int nested(){return 7}\n",
    );
    // An importer-relative shadow isn't considered by crate::.
    write(
        &root,
        "src/math/ops.mika",
        "pub func int total(){return 0}\n",
    );
    write(&root,"src/main.mika","import { total } from crate::math::ops\nimport { nested } from crate::math::nested\nfunc main(){println(total());println(nested())}\n");
    let home = scratch.0.join("cargo-home");
    fs::create_dir(&home).unwrap();
    let cli = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&root)
            .env("CARGO_HOME", &home)
            .env_remove("CARGO_TARGET_DIR")
            .args(args)
            .output()
            .unwrap()
    };
    let native = ["run", "--backend", "native", "src/main.mika"];
    let vm = ["run", "--backend", "vm", "src/main.mika"];
    assert_eq!(ok(cli(&native)).trim(), "42\n7");
    assert_eq!(ok(cli(&vm)).trim(), "42\n7");
    write(
        &root,
        "src/private.mika",
        "import { secret } from crate::shared::values\nfunc main(){println(secret())}\n",
    );
    fail(
        cli(&["run", "--backend", "native", "src/private.mika"]),
        "private",
    );
    write(
        &root,
        "src/invalid.mika",
        "import { base } from crate::shared::..::values\nfunc main(){println(base())}\n",
    );
    fail(
        cli(&["run", "--backend", "native", "src/invalid.mika"]),
        "invalid crate:: namespace",
    );
    write(
        &root,
        "src/missing.mika",
        "import { nothing } from crate::math::missing\nfunc main(){println(1)}\n",
    );
    fail(
        cli(&["run", "--backend", "native", "src/missing.mika"]),
        "not found",
    );
    write(&root, "math/ops.rs", "pub fn total()->i64{0}\n");
    fail(cli(&native), "ambiguous crate:: namespace");
    fs::remove_file(root.join("math/ops.rs")).unwrap();
    write(
        &root,
        "external/properties.kson",
        "name='outside'\nversion='0.1.0'\n",
    );
    write(&root, "external/lib.mika", "pub func int ext(){return 1}\n");
    write(
        &root,
        "src/external.mika",
        "import { ext } from crate::external::lib\nfunc main(){println(ext())}\n",
    );
    fail(
        cli(&["run", "--backend", "native", "src/external.mika"]),
        "nested Mikasa crate boundary",
    );
    #[cfg(unix)]
    {
        write(
            &scratch.0,
            "outside.mika",
            "pub func int escaped(){return 1}\n",
        );
        std::os::unix::fs::symlink(scratch.0.join("outside.mika"), root.join("escape.mika"))
            .unwrap();
        write(
            &root,
            "src/escape.mika",
            "import { escaped } from crate::escape\nfunc main(){println(escaped())}\n",
        );
        fail(
            cli(&["run", "--backend", "native", "src/escape.mika"]),
            "escapes project root",
        );
    }
    write(
        &root,
        "native/ops.rs",
        "pub fn add_rust(a:i64,b:i64)->i64{a+b}\n",
    );
    write(
        &root,
        "native/score/Cargo.toml",
        "[package]\nname='namespace-score'\nversion='0.1.0'\nedition='2021'\n[workspace]\n",
    );
    write(
        &root,
        "native/score/src/lib.rs",
        "pub fn times(a:i64,b:i64)->i64{a*b}\n",
    );
    let rust_app="import { total } from crate::math::ops\nimport { add_rust } from crate::native::ops\nimport { times } from crate::native::score\nfunc main(){println(total());println(add_rust(20,22));println(times(6,7))}\n";
    write(&root, "src/rust.mika", rust_app);
    let run_rust = ["run", "--backend", "native", "--services", "src/rust.mika"];
    fail(cli(&run_rust), "not prepared");
    ok(cli(&["rust", "bind", "native/ops.rs", "--trust"]));
    fail(cli(&run_rust), "not prepared");
    ok(Command::new("cargo")
        .current_dir(&root)
        .env("CARGO_HOME", &home)
        .args([
            "generate-lockfile",
            "--offline",
            "--manifest-path",
            "native/score/Cargo.toml",
        ])
        .output()
        .unwrap());
    ok(cli(&["rust", "bind", "native/score", "--trust"]));
    assert_eq!(ok(cli(&run_rust)).trim(), "42\n42\n42");
    // Direct path syntax is still equivalent to the namespaced Rust imports.
    write(
        &root,
        "src/direct.mika",
        &rust_app
            .replace("crate::native::ops", "\"../native/ops.rs\"")
            .replace("crate::native::score", "\"../native/score\""),
    );
    assert_eq!(
        ok(cli(&[
            "run",
            "--backend",
            "native",
            "--services",
            "src/direct.mika"
        ]))
        .trim(),
        "42\n42\n42"
    );
}
