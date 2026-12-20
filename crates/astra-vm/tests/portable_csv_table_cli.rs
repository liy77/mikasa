#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

#[allow(dead_code)]
#[path = "../../../std/csv_text.rs"]
mod reference;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "astra-portable-csv-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("temporary test directory: {e}"),
            }
        }
    }

    fn source(&self) -> PathBuf {
        fs::write(
            self.0.join("portable_csv_table.mika"),
            include_str!("../../../std/portable_csv_table.mika"),
        )
        .unwrap();
        let path = self.0.join("main.mika");
        fs::write(
            &path,
            format!(
                "import(\"portable_csv_table.mika\")\n{}",
                include_str!("../../../tests/fixtures/portable_csv_table_main.mika")
            ),
        )
        .unwrap();
        path
    }

    fn command(&self, executable: impl AsRef<Path>) -> Command {
        let mut command = Command::new(executable.as_ref());
        command
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-external-tools"));
        command
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn successful(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn check(bytes: &[u8]) {
    let output = std::str::from_utf8(bytes).unwrap();
    let mut lines = output.lines();
    assert_eq!(lines.next(), Some("rows 2"));
    assert_eq!(lines.next(), Some("cell 2 195 169"));
    let mut actual = Vec::new();
    for line in lines.by_ref() {
        if line == "old 9 111" {
            break;
        }
        actual.push(line.parse::<u8>().unwrap());
    }
    let mut rows = reference::parse("id,note\r\né,\"old\nvalue\"\n").unwrap();
    rows[1][1] = "new\n\"x\"".to_owned();
    let expected = reference::stringify(&rows).unwrap();
    assert_eq!(actual, expected.as_bytes());
    assert_eq!(
        actual,
        b"\"id\",\"note\"\r\n\"\xc3\xa9\",\"new\n\"\"x\"\"\"\r\n"
    );
    assert_eq!(
        lines.collect::<Vec<_>>(),
        [
            "missing -2",
            "grown 3",
            "left 2",
            "last 0",
            "missing row -2",
            "empty row -3",
            "still 2",
            "syntax 5",
            "utf8 -3",
            "empty 0",
            "empty cell 0"
        ]
    );
}

#[test]
fn standalone_csv_compiles_and_runs_without_a_host_or_toolchain() {
    let scratch = Scratch::new();
    let source = scratch.source();
    let astra = env!("CARGO_BIN_EXE_astra");
    let vm = successful(
        scratch
            .command(astra)
            .arg("run")
            .arg(&source)
            .output()
            .unwrap(),
    );
    check(&vm);
    let owned = successful(
        scratch
            .command(astra)
            .args(["run", "--owned"])
            .arg(&source)
            .output()
            .unwrap(),
    );
    assert_eq!(owned, vm);
    for (target, filename, magic, host) in [
        (
            "linux-x86_64",
            "csv.elf",
            b"\x7fELF".as_slice(),
            cfg!(target_os = "linux"),
        ),
        ("windows-x86_64", "csv.exe", b"MZ".as_slice(), cfg!(windows)),
    ] {
        let exe = scratch.0.join(filename);
        successful(
            scratch
                .command(astra)
                .args(["native", "--target", target])
                .arg(&source)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap(),
        );
        assert!(fs::read(&exe).unwrap().starts_with(magic));
        if host {
            assert_eq!(successful(scratch.command(&exe).output().unwrap()), vm);
        }
    }
    #[cfg(windows)]
    if std::env::var_os("MIKASA_TEST_WSL_PORTABLE_CSV").as_deref()
        == Some(std::ffi::OsStr::new("1"))
    {
        let wsl = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/wsl.exe");
        let output = Command::new(wsl)
            .args(["-d", "Ubuntu", "--cd"])
            .arg(&scratch.0)
            .args([
                "--exec",
                "/usr/bin/env",
                "PATH=/not-a-toolchain",
                "./csv.elf",
            ])
            .output()
            .unwrap();
        assert_eq!(successful(output), vm);
    }
}
