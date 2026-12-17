#![forbid(unsafe_code)]

use std::process::Command;

#[cfg(not(feature = "jit"))]
#[test]
fn optional_jit_reports_how_to_enable_it() {
    let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .arg("jit")
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--features jit"));
}

#[cfg(all(
    feature = "jit",
    not(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))
))]
#[test]
fn optional_jit_rejects_an_unsupported_host() {
    let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .args(["jit", "unused.mika"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no native backend for this host"));
}

#[cfg(all(
    feature = "jit",
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
#[test]
fn mikasa_jit_uses_project_defaults_without_another_program_on_path() {
    use std::{env, fs, path::PathBuf};

    struct Project(PathBuf);
    impl Drop for Project {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let dir = env::temp_dir().join(format!("mikasa-jit-cli-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let project = Project(dir);
    fs::write(
        project.0.join("mikasa.toml"),
        "[project]\nentry = \"hello.mika\"\n",
    )
    .unwrap();
    fs::write(
        project.0.join("hello.mika"),
        "func main() { repeat 2 { println(6 * 7) } }\n",
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(&project.0)
        .env("PATH", "")
        .args(["jit", "--repeat", "2", "--timings"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"),
        "42\n42\n42\n42\n"
    );
    assert!(
        stderr.contains("compile_us=") && stderr.contains("repeats=2"),
        "{stderr}"
    );
    assert_eq!(fs::read_dir(&project.0).unwrap().count(), 2);
}
