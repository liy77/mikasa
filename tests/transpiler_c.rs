use std::{env, fs, path::PathBuf, process::Command};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn portable_scalar_c_fixture_runs_through_generated_rust() {
    let f = Fixture(env::temp_dir().join(format!("mikasa-c-rust-{}", std::process::id())));
    fs::create_dir(&f.0).unwrap();
    let source = f.0.join("fixture.rs");
    fs::write(
        &source,
        include_str!("../crates/astra-vm/tests/fixtures/c_ffi_fixture.rs"),
    )
    .unwrap();
    let library = f.0.join(format!(
        "{}fixture{}",
        env::consts::DLL_PREFIX,
        env::consts::DLL_SUFFIX
    ));
    let compiled = Command::new("rustc")
        .args(["--edition=2021", "--crate-type=cdylib", "-O"])
        .arg(&source)
        .arg("-o")
        .arg(&library)
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{compiled:?}");
    let path = library.to_str().unwrap().replace('\\', "/");
    fs::write(
        f.0.join("properties.kson"),
        "name = 'mikasa_c_rust'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    for (source, expected) in [
        (include_str!("../examples/native/c_ffi.mika"), 16),
        (include_str!("../examples/native/c_link.mika"), 7),
        (include_str!("../examples/native/c_link_repr.mika"), 2),
    ] {
        let source = source.replace("/absolute/path/to/libmikasa_c_fixture.so", &path);
        // Exercise Windows-style C declarations even on an LF checkout.
        let source = if source.contains("#[link(") {
            source.replace("\r\n", "\n").replace('\n', "\r\n")
        } else {
            source
        };
        fs::write(f.0.join("main.mika"), source).unwrap();
        let emitted = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&f.0)
            .args(["build", "--backend", "rust", "main.mika"])
            .env_remove("CFORGE_TARGET")
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_NET_OFFLINE", "true")
            .output()
            .unwrap();
        assert!(emitted.status.success(), "{emitted:?}");
        let out = Command::new("cargo")
            .current_dir(f.0.join("dist/rust"))
            .args(["run", "--offline", "--quiet"])
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_TARGET_DIR", f.0.join("cargo-target"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(expected)
        );
    }
}
