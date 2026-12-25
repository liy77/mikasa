//! The same nested collection fixture must compile and execute via Rust.
#![forbid(unsafe_code)]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

struct Project(PathBuf);

impl Project {
    fn new(case: &str, source: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("mikasa-nested-rust-{}-{case}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let project = Self(path);
        fs::write(
            project.0.join("properties.kson"),
            "name = 'mikasa_nested_vec'\nversion = '0.1.0'\nedition = 2021\n",
        )
        .unwrap();
        fs::write(project.0.join("main.mika"), source).unwrap();
        project
    }

    fn mikasa(&self, command: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .args([command, "--backend", "rust", "main.mika"])
            .current_dir(&self.0)
            .env_remove("CARGO_BUILD_TARGET")
            .env_remove("CFORGE_TARGET")
            .env_remove("CFORGE_RELEASE")
            .env("CARGO_NET_OFFLINE", "true")
            .env("CARGO_TARGET_DIR", self.0.join("target"))
            .output()
            .unwrap()
    }

    fn rust(&self) -> String {
        fs::read_to_string(self.0.join("dist/rust/src/main.rs")).unwrap_or_default()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn nested_owned_vector_fixture_transpiles_and_runs_with_cargo_offline() {
    let project = Project::new(
        "round-trip",
        include_str!("fixtures/nested_owned_vectors.mika"),
    );
    let output = project.mikasa("run");
    let rust = project.rust();
    assert!(output.status.success(), "{output:?}\n{rust}");
    assert!(
        rust.contains("Vec<Vec<i64>>") && rust.contains("Vec<Vec<bool>>"),
        "{rust}"
    );
    assert!(!rust.contains(".clone("), "{rust}");
    let stdout = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
    assert!(
        stdout.ends_with("2\n3\n8\n6\ntrue\n9\n0\ntrue\n"),
        "{stdout}"
    );
}

#[test]
fn nested_push_consumes_the_child_in_generated_rust() {
    let project = Project::new(
        "negative",
        r#"
func main() {
    mut outer: Vec<Vec<int>> = Vec::new()
    child: Vec<int> = [42]
    outer.push(child)
    println(child[0])
}
"#,
    );
    let output = project.mikasa("build");
    assert!(output.status.success(), "{output:?}");
    let rust = project.rust();
    assert!(
        rust.contains("outer.push(child)") && !rust.contains(".clone("),
        "{rust}"
    );
    let rustc = Command::new("cargo")
        .args(["check", "--offline", "--quiet"])
        .current_dir(project.0.join("dist/rust"))
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_TARGET_DIR", project.0.join("target"))
        .output()
        .unwrap();
    let diagnostic = String::from_utf8_lossy(&rustc.stderr);
    assert!(
        !rustc.status.success() && diagnostic.contains("E0382"),
        "{diagnostic}\n{rust}"
    );
}
