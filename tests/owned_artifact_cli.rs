#[test]
fn mikasa_packages_and_replays_owned_heap_without_original_source() {
    use std::{fs, process::Command};
    let root = std::env::temp_dir().join(format!("mikasa-owned-cli-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    // Keep the directory confined to this test even on assertion failure.
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let root = Temp(root);
    let source = root.0.join("main.mika");
    fs::write(
        &source,
        "func main() { mut v: Vec<int> = [20]; v.push(22); println(v[0] + v[1]); drop(v) }",
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&root.0)
            .args(args)
            .env("PATH", root.0.join("empty-tools"))
            .env_remove("CARGO")
            .env_remove("RUSTC")
            .output()
            .unwrap()
    };
    let checked = run(&["vm", "check", "--owned", "main.mika"]);
    assert!(checked.status.success(), "{checked:?}");
    assert!(!String::from_utf8_lossy(&checked.stdout)
        .lines()
        .any(|line| line.trim() == "42"));
    let build = run(&["vm", "build", "--owned", "main.mika"]);
    assert!(build.status.success(), "{build:?}");
    fs::remove_file(&source).unwrap();
    let checked = run(&["vm", "check", "--owned", "main.ast"]);
    assert!(checked.status.success(), "{checked:?}");
    assert!(!String::from_utf8_lossy(&checked.stdout)
        .lines()
        .any(|line| line.trim() == "42"));
    let missing_flag = run(&["vm", "check", "main.ast"]);
    assert!(!missing_flag.status.success());
    assert!(String::from_utf8_lossy(&missing_flag.stderr).contains("--owned"));
    let output = run(&["vm", "run", "--owned", "main.ast"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "42");
    let ordinary = run(&["vm", "run", "main.ast"]);
    assert!(!ordinary.status.success());
    assert!(String::from_utf8_lossy(&ordinary.stderr).contains("requires 'run --owned'"));
    fs::write(source, "func main() {}").unwrap();
    let dynamic = run(&["vm", "build", "main.mika"]);
    assert!(dynamic.status.success(), "{dynamic:?}");
    let rejected = run(&["vm", "check", "--owned", "main.ast"]);
    assert!(!rejected.status.success());
    assert!(
        String::from_utf8_lossy(&rejected.stderr).contains("checked ownership bytecode artifact")
    );
}
