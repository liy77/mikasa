//! The documented CLI emits a real Linux ELF for closed, granted file access.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const SOURCE: &str = include_str!("../../../tests/fixtures/hosted_file_main.mika");

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-file-cli-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("scratch test directory: {e}"),
            }
        }
    }

    fn astra(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_astra"));
        command.current_dir(&self.0);
        command
    }

    fn text(&self, name: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, contents).unwrap();
        path
    }

    fn run(&self, source: &Path, file: &Path, wsl: bool) -> Output {
        let mut command = self.astra();
        command
            .arg("native-hosted-file")
            .arg(source)
            .arg("--allow-read")
            .arg(file)
            .arg("--trace");
        if wsl {
            command.arg("--wsl");
        }
        command.output().unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn enabled_wsl() -> bool {
    cfg!(windows) && std::env::var_os("MIKASA_TEST_WSL_HOSTED_FILE").is_some()
}

#[test]
fn native_image_reads_only_the_host_grant_and_computes_on_the_utf8_bytes() {
    let wsl = enabled_wsl();

    let fixture = Scratch::new();
    let src = fixture.text("main.mika", SOURCE);
    let file = fixture.0.join("granted.txt");
    for (bytes, expected) in [
        ("é\0Z".as_bytes(), "4 3 195 90 -1 true false\n"),
        (b"", "0 0 -1 -1 -1 false true\n"),
        (b"123456", "error -3\n"),
        (&[0xff], "error -4\n"),
    ] {
        fs::write(&file, bytes).unwrap();
        let got = fixture.run(&src, &file, wsl);
        let stderr = String::from_utf8_lossy(&got.stderr);
        assert!(got.status.success(), "{stderr}");
        assert!(
            stderr.contains(if cfg!(windows) && !wsl {
                "target=windows-x86_64 execution=pe-child access=single-read"
            } else {
                "target=linux-x86_64 execution=elf-child access=single-read"
            }),
            "{stderr}"
        );
        assert_eq!(
            String::from_utf8(got.stdout).unwrap().replace("\r\n", "\n"),
            expected
        );
    }
    for (target, expected) in [
        (fixture.0.join("missing.txt"), "error -1\n"),
        (fixture.0.clone(), "error -2\n"),
    ] {
        let got = fixture.run(&src, &target, wsl);
        assert!(got.status.success(), "{got:?}");
        assert_eq!(
            String::from_utf8(got.stdout).unwrap().replace("\r\n", "\n"),
            expected
        );
    }
    // Over a pipe's usual capacity, requiring real incremental ELF reads.
    let maximum = fixture.text(
        "maximum.mika",
        SOURCE
            .replace("read_text_limit(5)", "read_text_limit(65536)")
            .replace("file_byte_at(3)", "file_byte_at(65535)")
            .replace("file_byte_at(4)", "file_byte_at(65536)"),
    );
    fs::write(&file, vec![b'Q'; 65_536]).unwrap();
    let got = fixture.run(&maximum, &file, wsl);
    assert!(got.status.success(), "{got:?}");
    assert_eq!(
        String::from_utf8(got.stdout).unwrap().replace("\r\n", "\n"),
        "65536 65536 81 81 -1 false false\n"
    );
    fs::write(&file, vec![b'Q'; 65_537]).unwrap();
    let got = fixture.run(&maximum, &file, wsl);
    assert!(got.status.success(), "{got:?}");
    assert_eq!(
        String::from_utf8(got.stdout).unwrap().replace("\r\n", "\n"),
        "error -3\n"
    );
    #[cfg(unix)]
    {
        let alias = fixture.0.join("not-a-grant.txt");
        std::os::unix::fs::symlink(&file, &alias).unwrap();
        let got = fixture.run(&src, &alias, wsl);
        assert!(got.status.success(), "{got:?}");
        assert_eq!(got.stdout, b"error -2\n");
    }
}

#[test]
fn deny_unapproved_reads_and_raw_syscalls_before_launch() {
    let fixture = Scratch::new();
    let file = fixture.text("granted.txt", "fixture");
    let base = fixture.text("main.mika", SOURCE);
    let missing = fixture
        .astra()
        .arg("native-hosted-file")
        .arg(&base)
        .output()
        .unwrap();
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("--allow-read"));

    let standalone = fixture
        .astra()
        .args(["native", "--target", "linux-x86_64"])
        .arg(&base)
        .output()
        .unwrap();
    assert!(!standalone.status.success());
    assert!(!base.with_extension("native").exists());

    let wsl = enabled_wsl();

    for bad in [
        SOURCE.replace("read_text_limit(5)", "read_text_limit(\"different.txt\")"),
        SOURCE.replace("read_text_limit(5)", "read_text_limit(65537)"),
        SOURCE.replace("file_byte_at(0)", "native_open_arg(0)"),
        SOURCE.replace("file_byte_at(0)", "native_argc()"),
        SOURCE.replace("println(\"error {}\", code)", "println(file_byte_at(0))"),
        SOURCE.replace("file_byte_at, ", ""),
        SOURCE.replace(
            "println(length",
            "println(std::fs::read(\"different.txt\"), length",
        ),
        SOURCE.replace(
            "match read_text_limit(5)",
            "file_scalar_count(); match read_text_limit(5)",
        ),
    ] {
        let invalid = fixture.text("invalid.mika", bad);
        let got = fixture.run(&invalid, &file, wsl);
        assert!(!got.status.success(), "{got:?}");
        assert!(got.stdout.is_empty(), "disallowed program produced output");
        assert!(
            !String::from_utf8_lossy(&got.stderr).contains("execution="),
            "{got:?}"
        );
    }
}
