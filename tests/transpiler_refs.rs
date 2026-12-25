//! Borrowed Mikasa primitive aliases must become real Rust reference types.
use std::{env, fs, path::PathBuf, process::Command};

struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn scalar_borrow_helpers_transpile_and_run_as_rust() {
    let root = env::temp_dir().join(format!("mikasa-scalar-refs-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let project = Project(root);
    fs::write(
        project.0.join("properties.kson"),
        "name = 'mikasa_scalar_refs'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        project.0.join("main.mika"),
        r#"func int sum(a: &int, b: &int) { return *a + *b }
func add(a: &mut int, step: int) { *a += step }
func toggle(a: &mut bool) { *a = true }
func main() {
    mut int = 18
    add(&mut int, 3)
    println(sum(&int, &int))
    mut enabled = false
    toggle(&mut enabled)
    println(enabled)
}
"#,
    )
    .unwrap();

    let transpile = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .args(["build", "--backend", "rust", "main.mika"])
        .current_dir(&project.0)
        .env_remove("CARGO_BUILD_TARGET")
        .env_remove("CFORGE_TARGET")
        .env("CARGO_NET_OFFLINE", "true")
        .output()
        .unwrap();
    assert!(
        transpile.status.success(),
        "{}",
        String::from_utf8_lossy(&transpile.stderr)
    );
    let output = Command::new("cargo")
        .args(["run", "--offline", "--quiet"])
        .current_dir(project.0.join("dist/rust"))
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", project.0.join("artifacts"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        "42\ntrue\n"
    );
}
