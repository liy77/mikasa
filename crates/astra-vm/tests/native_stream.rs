//! The real Astra CLI emits the utility and the Linux kernel runs it directly.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::ffi::OsStr;
use std::fs::{self, File};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const GREP: &str = include_str!("../../../examples/native/grep.mika");

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static INDEX: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-stream-{}-{}",
                std::process::id(),
                INDEX.fetch_add(1, Ordering::Relaxed),
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("unable to create test directory: {error}"),
            }
        }
    }

    fn fixture(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn build(&self, name: &str, source: &str) -> PathBuf {
        let source = self.fixture(&format!("{name}.mika"), source);
        let out = self.0.join(name);
        let result = Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(["build", "--native", "--target", "linux-x86_64"])
            .arg(&source)
            .arg("-o")
            .arg(&out)
            .env_clear()
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        fs::remove_file(source).unwrap();
        out
    }

    fn run(&self, path: &Path, args: &[impl AsRef<OsStr>], input: impl AsRef<[u8]>) -> Output {
        let stdin = self.fixture("stdin", input);
        Command::new(path)
            .args(args)
            .env_clear()
            .stdin(File::open(stdin).unwrap())
            .output()
            .unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn status(result: &Output, expected: i32) {
    assert_eq!(
        result.status.code(),
        Some(expected),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn standalone_grep_handles_flags_literal_bytes_final_line_and_file() {
    let dir = Scratch::new();
    let grep = dir.build("mika-grep", GREP);
    let bytes = fs::read(&grep).unwrap();
    assert!(bytes.starts_with(b"\x7fELF"));
    let ph_count = u16::from_le_bytes(bytes[56..58].try_into().unwrap());
    assert_eq!(ph_count, 3);
    // RX text, RW/NX zero-filled bank, RW/NX stack, no loader or imports.
    assert_eq!(
        [
            (bytes[64], bytes[68]),
            (bytes[120], bytes[124]),
            (bytes[176], bytes[180])
        ],
        [(1, 5), (1, 6), (0x51, 6)]
    );
    assert_eq!(bytes[152..160], [0; 8]); // writable segment has no file contents
    assert_eq!(bytes[128..136], [0; 8]); // no file backing for writable segment
    let text_size = u64::from_le_bytes(bytes[96..104].try_into().unwrap()) as usize;
    assert_eq!(bytes.len(), text_size); // no padding to the next writable page

    let input = b"axb\nA.B\r\na.b\0yes\nend A.B";
    let matches = dir.run(&grep, &["-Fi", "a.b", "-"], input);
    status(&matches, 0);
    assert_eq!(matches.stdout, b"A.B\r\na.b\0yes\nend A.B");
    assert!(matches.stderr.is_empty());

    let file = dir.fixture("source data", input);
    let file_args = [OsStr::new("-vi"), OsStr::new("a.b"), file.as_os_str()];
    let inverted = dir.run(&grep, &file_args, "not read");
    status(&inverted, 0);
    assert_eq!(inverted.stdout, b"axb\n");

    let escaped = dir.run(&grep, &["--", "-Fi"], b"literal -Fi\n");
    status(&escaped, 0);
    assert_eq!(escaped.stdout, b"literal -Fi\n");

    let binary_args = [OsStr::from_bytes(&[0xff])];
    let binary = dir.run(&grep, &binary_args, b"\xff\x00\nother");
    status(&binary, 0);
    assert_eq!(binary.stdout, b"\xff\x00\n");
}

#[test]
fn grep_distinguishes_failure_no_match_and_usage() {
    let dir = Scratch::new();
    let grep = dir.build("mika-grep", GREP);
    let absent = dir.run(&grep, &["z"], "a\nb");
    status(&absent, 1);
    assert!(absent.stderr.is_empty() && absent.stdout.is_empty());
    let empty = dir.run(&grep, &[""], "");
    status(&empty, 1);
    assert!(empty.stderr.is_empty() && empty.stdout.is_empty());
    let blank = dir.run(&grep, &[""], "\n");
    status(&blank, 0);
    assert_eq!(blank.stdout, b"\n");

    for bad in [&[][..], &["-E", "x"][..], &["x", "y", "z"][..]] {
        let usage = dir.run(&grep, bad, "");
        status(&usage, 2);
        assert!(usage.stderr.starts_with(b"usage:"));
    }
    let help = dir.run(&grep, &["--help"], "");
    status(&help, 0);
    assert!(help.stdout.starts_with(b"usage:"));

    let lost_file = dir.run(&grep, &["x", "/file-that-does-not-exist"], "");
    status(&lost_file, 2);
    assert!(lost_file.stderr.ends_with(b"input open failed\n"));
    let directory = dir.run(&grep, &[OsStr::new("x"), dir.0.as_os_str()], "");
    status(&directory, 2);
    assert!(directory.stderr.ends_with(b"input read failed\n"));

    let multiline = dir.run(&grep, &["a\nb"], "");
    status(&multiline, 2);
    assert!(multiline
        .stderr
        .ends_with(b"pattern must not contain a newline\n"));
    let long_pattern = "a".repeat(4097);
    let rejected = dir.run(&grep, &[long_pattern], "");
    status(&rejected, 2);
    assert!(rejected.stderr.ends_with(b"argument exceeds byte limit\n"));
    let max_pattern = "a".repeat(4096);
    let accepted = dir.run(&grep, &[&max_pattern], &max_pattern);
    status(&accepted, 0);
    assert_eq!(accepted.stdout, max_pattern.as_bytes());
}

#[test]
fn grep_matches_across_read_boundaries_and_caps_a_line_without_truncating() {
    let dir = Scratch::new();
    let grep = dir.build("mika-grep", GREP);
    let mut spanning = vec![b'a'; 65_538];
    spanning.extend_from_slice(b"b\nnot included\n");
    let result = dir.run(&grep, &["aaaab"], &spanning);
    status(&result, 0);
    assert_eq!(result.stdout, spanning[..65_540]);

    let mut max = vec![b'x'; 970_751];
    max.push(b'\n');
    let result = dir.run(&grep, &["x"], &max);
    status(&result, 0);
    assert_eq!(result.stdout, max);
    max.insert(0, b'x');
    let result = dir.run(&grep, &["x"], max);
    status(&result, 2);
    assert!(result.stdout.is_empty());
    assert!(result
        .stderr
        .ends_with(b"input line exceeds 948 KiB (including newline)\n"));
}

#[test]
fn checked_byte_bank_has_no_pointer_access_or_integer_overflow_path() {
    let dir = Scratch::new();
    for (i, (call, problem)) in [
        ("native_byte_get(-1)", "bank range out of bounds"),
        ("native_byte_get(33554432)", "bank range out of bounds"),
        ("native_byte_set(0, 256)", "byte value out of range"),
        ("native_byte_set(0, -1)", "byte value out of range"),
        ("native_byte_set(-1, 0)", "bank range out of bounds"),
        ("native_byte_set(33554432, 0)", "bank range out of bounds"),
        (
            "native_base64_pairs(0, 9000, 4, 100)",
            "invalid native base64 block length",
        ),
        (
            "native_base64_pairs(-1, 9000, 3, 100)",
            "bank range out of bounds",
        ),
        (
            "native_base64_pairs(0, 33554430, 3, 100)",
            "bank range out of bounds",
        ),
        (
            "native_base64_pairs(0, 9000, 3, 33546241)",
            "bank range out of bounds",
        ),
        (
            "native_base64_pairs(0, 1, 3, 100)",
            "bank range out of bounds",
        ),
        (
            "native_base64_pairs(0, 100, 3, 100)",
            "bank range out of bounds",
        ),
        (
            "native_base64_unpairs(0, 9000, 5, 200000)",
            "invalid native base64 block length",
        ),
        (
            "native_base64_unpairs(-1, 9000, 4, 200000)",
            "bank range out of bounds",
        ),
        (
            "native_base64_unpairs(0, 33554430, 4, 200000)",
            "bank range out of bounds",
        ),
        (
            "native_base64_unpairs(0, 9000, 4, 33423361)",
            "bank range out of bounds",
        ),
        (
            "native_base64_unpairs(0, 1, 4, 200000)",
            "bank range out of bounds",
        ),
        (
            "native_base64_unpairs(0, 200000, 4, 200000)",
            "bank range out of bounds",
        ),
        (
            "while true { native_byte_set(0, 256); break }",
            "byte value out of range",
        ),
        (
            "while true { native_byte_set(-1, 0); break }",
            "bank range out of bounds",
        ),
        (
            "native_write(1, 9223372036854775807)",
            "bank range out of bounds",
        ),
        (
            "native_read(9223372036854775807, 0)",
            "bank range out of bounds",
        ),
        ("native_move(0, -1, 0)", "bank range out of bounds"),
        ("native_move(33554431, 0, 2)", "bank range out of bounds"),
        ("native_arg_load(-1, 0, 0)", "argument index out of bounds"),
        (
            "native_arg_load(0, 33554432, 1)",
            "bank range out of bounds",
        ),
        ("native_exit(256)", "exit status out of range"),
    ]
    .into_iter()
    .enumerate()
    {
        let executable = dir.build(&format!("case{i}"), &format!("func main() {{ {call}; }}"));
        let result = dir.run(&executable, &["a"], "");
        status(&result, 2);
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(problem),
            "{call}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    let valid = dir.build(
        "safe",
        "func main() {\n\
           println(native_byte_get(33554431))\n\
           println(native_read(33554432, 0))\n\
           println(native_arg_load(0, 33554432, 0))\n\
           native_write(33554432, 0)\n\
           native_exit(37)\n\
         }",
    );
    let result = dir.run(&valid, &[""], "not read");
    status(&result, 37);
    assert!(result.stderr.is_empty());
    assert_eq!(result.stdout, b"0\n0\n0\n");
}

#[test]
fn base64_pair_kernel_checks_ranges_and_encodes_the_requested_block() {
    let dir = Scratch::new();
    let executable = dir.build(
        "base64-pairs",
        r#"func main() {
            native_byte_set(0, 102)
            native_byte_set(1, 111)
            native_byte_set(2, 111)
            native_byte_set(3296, 90)
            native_byte_set(3297, 109)
            native_byte_set(7922, 57)
            native_byte_set(7923, 118)
            native_base64_pairs(0, 10, 3, 20)
            native_base64_pairs(33554432, 33554432, 0, 0)
            native_write(10, 4)
        }"#,
    );
    let result = dir.run(&executable, &[] as &[&str], "");
    status(&result, 0);
    assert_eq!(result.stdout, b"Zm9v");
    assert!(result.stderr.is_empty());
}

#[test]
fn base64_unpair_kernel_stops_before_invalid_pairs() {
    let dir = Scratch::new();
    let executable = dir.build(
        "base64-unpairs",
        r#"func main() {
            native_buffer_fill(200000, 131072, 255)
            native_byte_set(0, 90)
            native_byte_set(1, 109)
            native_byte_set(2, 57)
            native_byte_set(3, 118)
            native_byte_set(4, 63)
            native_byte_set(5, 63)
            native_byte_set(6, 63)
            native_byte_set(7, 63)
            native_byte_set(255988, 102)
            native_byte_set(255989, 6)
            native_byte_set(260530, 111)
            native_byte_set(260531, 15)
            if native_base64_unpairs(0, 10, 8, 200000) != 4 { native_exit(1) }
            if native_base64_unpairs(33554432, 33554432, 0, 0) != 0 { native_exit(1) }
            native_write(10, 4)
        }"#,
    );
    let result = dir.run(&executable, &[] as &[&str], "");
    status(&result, 0);
    assert_eq!(result.stdout, b"foo\0");
    assert!(result.stderr.is_empty());
}

#[test]
fn byte_set_evaluates_arguments_in_order_and_keeps_checked_values() {
    let dir = Scratch::new();
    let executable = dir.build(
        "byte-set-arguments",
        r#"
        func int offset() { println(7); return 33554431 }
        func int value() { println(8); return native_byte_get(0) + 254 }
        func main() {
            native_byte_set(0, 1)
            mut i = 0
            while i < 1 {
                native_byte_set(offset(), value())
                i += 1
            }
            println(native_byte_get(33554431))
        }
        "#,
    );
    let result = dir.run(&executable, &[] as &[&str], "");
    status(&result, 0);
    assert_eq!(result.stdout, b"7\n8\n255\n");
    assert!(result.stderr.is_empty());
}

#[test]
fn stream_bank_move_checks_and_preserves_overlapping_bytes() {
    let dir = Scratch::new();
    let valid = dir.build(
        "move",
        "func main() {\n\
           native_read(0, 6)\n\
           native_move(1, 0, 5)\n\
           native_write(0, 6)\n\
           native_move(0, 2, 4)\n\
           native_write(0, 6)\n\
           native_move(33554432, 33554432, 0)\n\
         }",
    );
    let out = dir.run(&valid, &[] as &[&str], "abcdef");
    status(&out, 0);
    assert_eq!(out.stdout, b"aabcdebcdede");
}

#[test]
fn stream_operations_are_effectful_and_typed() {
    let dir = Scratch::new();
    for (i, (text, target, diagnostic)) in [
        (
            "func Pure<int> secret() { return native_argc() }\nfunc main() {}",
            "linux-x86_64",
            "Pure function",
        ),
        (
            "func main() { native_write(0) }",
            "linux-x86_64",
            "expects 2 arguments",
        ),
        (
            "func main() { native_byte_get(false); }",
            "linux-x86_64",
            "requires Int",
        ),
        (
            "func Pure<int> secret() { return native_argc() }\nfunc main() {}",
            "windows-x86_64",
            "Pure function",
        ),
        (
            "#[needs()]\nfunc main() { native_argc(); }",
            "windows-x86_64",
            "requires capability env",
        ),
        (
            "#[needs()]\nfunc main() { native_argc(); }",
            "linux-x86_64",
            "requires capability env",
        ),
        (
            "#[needs(env)]\nfunc main() { native_open_arg(0); }",
            "linux-x86_64",
            "requires capability fs",
        ),
        (
            "#[needs(io)]\nfunc main() { native_exit(0); }",
            "linux-x86_64",
            "requires capability process",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let source = dir.fixture(&format!("bad{i}.mika"), text);
        let result = Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(["check", "--native", "--target", target])
            .arg(source)
            .env_clear()
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(diagnostic),
            "{}",
            String::from_utf8_lossy(&result.stderr),
        );
    }
}
