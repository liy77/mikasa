//! Same-source tests for the advanced portable text/numeric APIs.
use std::{fs, process::Command};

#[test]
fn expanded_text_numeric_vm_and_native() {
    let path = std::env::temp_dir().join(format!("mikasa-text-numeric-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(path.clone());
    fs::write(
        path.join("main.mika"),
        include_str!("../examples/mikasa/portable-text-numeric-expanded.mika"),
    )
    .unwrap();
    let expected = "true\n".repeat(50);
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&path)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
    };
    assert_eq!(run(&["vm", "run", "main.mika"]), expected);
    assert_eq!(run(&["vm", "run", "--owned", "main.mika"]), expected);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    {
        let (target, exe) = if cfg!(windows) {
            ("windows-x86_64", "test.exe")
        } else {
            ("linux-x86_64", "test")
        };
        run(&[
            "vm",
            "build",
            "main.mika",
            "--native",
            "--target",
            target,
            "-o",
            exe,
        ]);
        let out = Command::new(path.join(exe))
            .current_dir(&path)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            expected
        );
    }
}

#[test]
fn utf8_counts_bytes_and_scalars_not_graphemes() {
    let path = std::env::temp_dir().join(format!("mikasa-utf8-counts-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(path.clone());
    fs::write(
        path.join("main.mika"),
        include_str!("../examples/mikasa/utf8-scalar-boundaries.mika"),
    )
    .unwrap();
    let expected = "6\n4\n8\n6\n15\n4\n3\n3\n";
    let run = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&path)
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout)
            .unwrap()
            .replace("\r\n", "\n")
    };
    assert_eq!(run(&["vm", "run", "main.mika"]), expected);
    assert_eq!(run(&["vm", "run", "--owned", "main.mika"]), expected);
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    {
        let (target, exe) = if cfg!(windows) {
            ("windows-x86_64", "test.exe")
        } else {
            ("linux-x86_64", "test")
        };
        run(&[
            "vm",
            "build",
            "main.mika",
            "--native",
            "--target",
            target,
            "-o",
            exe,
        ]);
        let result = Command::new(path.join(exe))
            .current_dir(&path)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            String::from_utf8(result.stdout)
                .unwrap()
                .replace("\r\n", "\n"),
            expected
        );
    }
}
