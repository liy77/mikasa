#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const CLI: &str = include_str!("../../../examples/native/base64.mika");

struct Fixture(PathBuf);
impl Fixture {
    fn build() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let dir = loop {
            let path = std::env::temp_dir().join(format!(
                "mika-base64-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => break Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        };
        let cli = dir.0.join("main.mika");
        fs::write(&cli, CLI).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&dir.0)
            .env_clear()
            .args([
                "build",
                "--native",
                "--target",
                "linux-x86_64",
                "main.mika",
                "-o",
                "mika-base64",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let elf = fs::read(dir.binary()).unwrap();
        assert!(elf.starts_with(b"\x7fELF"));
        let header_count = u16::from_le_bytes(elf[56..58].try_into().unwrap());
        assert!((0..usize::from(header_count)).all(|i| elf[64 + 56 * i] != 3)); // no PT_INTERP
        fs::remove_file(cli).unwrap();
        dir
    }

    fn binary(&self) -> PathBuf {
        self.0.join("mika-base64")
    }

    fn run(&self, args: &[&str], data: impl AsRef<[u8]>) -> Output {
        let file = self.0.join("stdin.bin");
        fs::write(&file, data).unwrap();
        Command::new(self.binary())
            .current_dir(&self.0)
            .env_clear()
            .args(args)
            .stdin(File::open(file).unwrap())
            .output()
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ok(output: Output) -> Vec<u8> {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

#[test]
fn rfc4648_vectors_and_file_input() {
    let f = Fixture::build();
    for (plain, encoded) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(ok(f.run(&[], plain)), encoded.as_bytes());
        assert_eq!(ok(f.run(&["--decode"], encoded)), plain.as_bytes());
    }
    fs::write(f.0.join("-file"), [0, 255, 128]).unwrap();
    assert_eq!(ok(f.run(&["--encode", "--", "-file"], [])), b"AP+A");
    assert_eq!(ok(f.run(&["-d", "-"], "AP+A")), [0, 255, 128]);
    assert_eq!(f.run(&["--invalid"], []).status.code(), Some(2));
    assert_eq!(f.run(&["missing.bin"], []).status.code(), Some(2));
}

#[test]
fn strictly_rejects_bad_padding_alphabet_and_noncanonical_tail_bits() {
    let f = Fixture::build();
    for invalid in [
        "Zg", "Zg=", "Zg===", "Zg==AAAA", "Zg==\n", "Zm 8=", "Zm9v\n", "Zh==", "Zm9=", "Zg=A",
        "=m8=", "Zm-_", "é==", "Zm\0=",
    ] {
        let result = f.run(&["-d"], invalid);
        assert_eq!(result.status.code(), Some(1), "{invalid:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains("non-canonical"));
    }
    // Exercise the pair-table path before each malformed final quartet.
    for suffix in [
        &b"AA=A"[..],
        &b"AB=="[..],
        &b"===="[..],
        &b"_AAA"[..],
        &b"\xffAAA"[..],
    ] {
        let mut input = b"QUFB".repeat(8200);
        input.extend_from_slice(suffix);
        let result = f.run(&["-d"], input);
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
    }
}

#[test]
fn oracle_and_large_binary_block_edges() {
    let f = Fixture::build();
    // Independent bit-reservoir oracle rather than the program's sextet
    // arithmetic. Fixtures include all byte values, invalid UTF-8 and NULs.
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for len in [
        1,
        2,
        8191,
        8192,
        8193,
        24575,
        24576,
        24577,
        65535,
        65536,
        65537,
        131075,
        1024 * 1024 + 2,
    ] {
        let data: Vec<u8> = (0..len)
            .map(|i| ((i * 131 + i / 433) % 256) as u8)
            .collect();
        let mut expected = Vec::new();
        let (mut bits, mut width) = (0u16, 0u32);
        for &b in &data {
            bits = (bits << 8) | u16::from(b);
            width += 8;
            while width >= 6 {
                width -= 6;
                expected.push(alphabet[usize::from((bits >> width) & 63)]);
            }
        }
        if width != 0 {
            expected.push(alphabet[usize::from((bits << (6 - width)) & 63)]);
        }
        while expected.len() % 4 != 0 {
            expected.push(b'=');
        }
        assert_eq!(ok(f.run(&[], &data)), expected);
        assert_eq!(ok(f.run(&["-d"], expected)), data);
    }
}

fn fragmented(program: &Path, mode: &[&str], first: &[u8], second: &[u8], output: &[u8]) {
    let mut child = Command::new(program)
        .args(mode)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut result = child.stdout.take().unwrap();
    input.write_all(first).unwrap();
    let first_len = if mode.is_empty() { 4 } else { 3 };
    let mut got = vec![0; first_len];
    // Wait for the first complete group before sending the rest; the partial
    // group in the first write is necessarily carried over to another read.
    result.read_exact(&mut got).unwrap();
    input.write_all(second).unwrap();
    drop(input);
    result.read_to_end(&mut got).unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(got, output);
}

#[test]
fn pipes_keep_partial_groups_across_short_reads() {
    let f = Fixture::build();
    fragmented(&f.binary(), &[], b"foob", b"ar", b"Zm9vYmFy");
    fragmented(&f.binary(), &["-d"], b"Zm9vY", b"mFy", b"foobar");
    let tail = vec![b'a'; 8192];
    let mut expected = b"Zm9vWGFh".to_vec();
    expected.extend_from_slice("YWFh".repeat(2730).as_bytes());
    fragmented(&f.binary(), &[], b"fooX", &tail, &expected);
}
