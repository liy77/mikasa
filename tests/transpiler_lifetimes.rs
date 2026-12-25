//! Compile the same named-lifetime fixture as actual Rust, not only an AST.
#![forbid(unsafe_code)]
use std::{fs, path::PathBuf, process::Command};

struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run_rust_case(tag: &str, source: &str, expected_types: &[&str], expected: &str) {
    let root = std::env::temp_dir().join(format!("mikasa-lifetimes-{tag}-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let project = Project(root);
    fs::write(
        project.0.join("properties.kson"),
        "name = 'mikasa_named_lifetimes'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(project.0.join("main.mika"), source).unwrap();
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
    for ty in expected_types {
        assert!(generated.contains(ty), "{generated}");
    }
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
        expected
    );
}

#[test]
fn named_lifetimes_generate_real_rust_references() {
    run_rust_case(
        "named",
        include_str!("../examples/mikasa/named_lifetimes.mika"),
        &["&'input i64", "&'slot mut i64"],
        "42\ntrue\n7\nfalse\n",
    );
}

#[test]
fn shared_slice_projection_generates_real_rust_slice() {
    run_rust_case(
        "slice",
        include_str!("../examples/mikasa/borrowed_slices.mika"),
        &["&'a [i64]"],
        "20\n30\n2\ntrue\ntrue\n",
    );
}

#[test]
fn elided_slice_uses_rust_lifetime_elision_without_copying() {
    let src = include_str!("../examples/mikasa/inferred-window.mika");
    run_rust_case("elided", src, &["&[i64]"], "20\n2\n5\n");
}

#[test]
fn inferred_slice_and_call_borrows_generate_real_rust() {
    run_rust_case(
        "automatic",
        include_str!("../examples/mikasa/automatic_borrowed_slice.mika"),
        &["&[i64]", "cut(&values", "bump(&mut n", "read(&n"],
        "5\n4\n42\n",
    );
}

#[test]
fn conditional_inferred_slice_generates_shared_rust_lifetime() {
    run_rust_case(
        "conditional",
        include_str!("../examples/mikasa/conditional_borrowed_slice.mika"),
        &["&'__mika_slice [i64]", "choose(&a, &b"],
        "11\n81\n4\n2\n",
    );
}
