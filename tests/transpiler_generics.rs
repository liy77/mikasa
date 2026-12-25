//! The same portable scalar generic example compiles as real Rust.
#![forbid(unsafe_code)]
use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn explicit_mikasa_type_arguments_transpile_and_execute() {
    let root = std::env::temp_dir().join(format!("mikasa-generics-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let project = Project(root);
    fs::write(
        project.0.join("properties.kson"),
        "name = 'mikasa_generic_example'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        project.0.join("main.mika"),
        include_str!("../examples/mikasa/generics.mika"),
    )
    .unwrap();
    let emit = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .args(["build", "--backend", "rust", "main.mika"])
        .current_dir(&project.0)
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CFORGE_TARGET")
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap();
    assert!(emit.status.success(), "{emit:?}");
    let generated = fs::read_to_string(project.0.join("dist/rust/src/main.rs")).unwrap();
    assert!(generated.contains("identity::<i64>"), "{generated}");
    let result = Command::new("cargo")
        .args(["run", "--offline", "--quiet"])
        .current_dir(project.0.join("dist/rust"))
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", project.0.join("artifacts"))
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "42\ntrue\nMikasa\n"
    );
}

#[test]
fn aliases_are_real_module_items_and_lower_nested_types() {
    let root = std::env::temp_dir().join(format!("mikasa-generic-aliases-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let project = Project(root);
    fs::write(
        project.0.join("properties.kson"),
        "name = 'mikasa_generic_aliases'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        project.0.join("main.mika"),
        include_str!("../examples/mikasa/generic_aliases.mika"),
    )
    .unwrap();
    let emit = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .args(["build", "--backend", "rust", "main.mika"])
        .current_dir(&project.0)
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CFORGE_TARGET")
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap();
    assert!(emit.status.success(), "{emit:?}");
    let generated = fs::read_to_string(project.0.join("dist/rust/src/main.rs")).unwrap();
    assert!(
        generated.contains("type Buffer<T> = Vec<T>;"),
        "{generated}"
    );
    assert!(generated.contains("id::<Word<i64>>"), "{generated}");
    let result = Command::new("cargo")
        .args(["run", "--offline", "--quiet"])
        .current_dir(project.0.join("dist/rust"))
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", project.0.join("artifacts"))
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "42\n1\n"
    );
}
