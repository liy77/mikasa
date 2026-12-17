//! Compile the same named-lifetime fixture as actual Rust, not only an AST.
#![forbid(unsafe_code)]
use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn named_lifetimes_generate_real_rust_references() {
    let root = std::env::temp_dir().join(format!("mikasa-named-lifetimes-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let project = Project(root);
    fs::write(
        project.0.join("properties.kson"),
        "name = 'mikasa_named_lifetimes'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        project.0.join("main.mika"),
        include_str!("../examples/mikasa/named_lifetimes.mika"),
    )
    .unwrap();
    let emit = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .args(["build", "main.mika"])
        .current_dir(&project.0)
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CFORGE_TARGET")
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap();
    assert!(emit.status.success(), "{emit:?}");
    let generated = fs::read_to_string(project.0.join("dist/rust/src/main.rs")).unwrap();
    assert!(generated.contains("&'input i64"), "{generated}");
    assert!(generated.contains("&'slot mut i64"), "{generated}");
    let result = Command::new("cargo")
        .args(["run", "--offline", "--quiet"])
        .current_dir(project.0.join("dist/rust"))
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", project.0.join("artifacts"))
        .output()
        .unwrap();
    assert!(result.status.success(), "{generated}\n{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "42\ntrue\n7\nfalse\n"
    );
}
