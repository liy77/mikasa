use std::{fs, process::Command};

#[test]
fn scalar_fs_facade_uses_same_source_in_rust() {
    let dir = std::env::temp_dir().join(format!("mikasa-fs-scalar-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let scratch = Scratch(dir);
    fs::write(
        scratch.0.join("properties.kson"),
        "name = 'mikasa_fs_scalar'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        scratch.0.join("main.mika"),
        include_str!("../examples/native/fs_classes.mika"),
    )
    .unwrap();
    let emitted = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&scratch.0)
        .args(["build", "--backend", "rust", "main.mika"])
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap();
    assert!(emitted.status.success(), "{emitted:?}");
    let result = Command::new("cargo")
        .current_dir(scratch.0.join("dist/rust"))
        .env("CARGO_TARGET_DIR", scratch.0.join("target"))
        .args(["run", "--offline", "--quiet"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        vec!["true"; 13]
    );
}
