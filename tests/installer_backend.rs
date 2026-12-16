// The GUI backend invokes Windows registry updates on Windows. Test the
// portable build/copy pipeline without changing the host's registry or PATH.
#![cfg(not(windows))]

#[allow(dead_code)]
#[path = "../installer-gui/backend.rs"]
mod backend;

use std::{fs, path::PathBuf, process::Command};

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn installer_builds_and_copies_the_current_binary_names() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let tmp = TempDir(
        std::env::temp_dir().join(format!("mikasa-installer-{}-{stamp}", std::process::id())),
    );
    let src = tmp.0.join("source with spaces");
    let install = tmp.0.join("install with spaces");
    fs::create_dir_all(src.join("std")).unwrap();
    fs::write(
        src.join("Cargo.toml"),
        "[workspace]\nresolver = \"2\"\nmembers = [\"mikasa\", \"lson\"]\n",
    )
    .unwrap();
    fs::write(src.join("std/fixture.mika"), "func main() {}\n").unwrap();

    for name in ["mikasa", "lson"] {
        fs::create_dir_all(src.join(name).join("src")).unwrap();
        fs::write(
            src.join(name).join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
        )
        .unwrap();
        fs::write(
            src.join(name).join("src/main.rs"),
            format!("fn main() {{ println!(\"{name}\"); }}\n"),
        )
        .unwrap();
    }

    let lock = Command::new(env!("CARGO"))
        .args(["generate-lockfile", "--offline"])
        .current_dir(&src)
        .output()
        .unwrap();
    assert!(
        lock.status.success(),
        "{}",
        String::from_utf8_lossy(&lock.stderr)
    );

    backend::install_mikasa(
        src.to_str().unwrap(),
        install.to_str().unwrap(),
        false,
        |_, _| {},
    )
    .unwrap();

    for (path, expected) in [("bin/mikasa", "mikasa"), ("lson/lson", "lson")] {
        let result = Command::new(install.join(path)).output().unwrap();
        assert!(result.status.success());
        assert_eq!(String::from_utf8_lossy(&result.stdout).trim(), expected);
    }
    assert_eq!(
        fs::read_to_string(install.join("std/fixture.mika")).unwrap(),
        "func main() {}\n"
    );
}
