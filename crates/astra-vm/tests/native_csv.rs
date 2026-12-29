//! Exercise the bundled Mikasa module through Astra's real native CLI.
#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const EXAMPLE: &str = include_str!("../../../examples/native/csv_filter.mika");
const TARGET: &str = "linux-x86_64";

struct Work(PathBuf);

impl Work {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "astra-csv-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }

    fn file(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn command(&self, exe: impl AsRef<Path>) -> Command {
        let mut cmd = Command::new(exe.as_ref());
        cmd.current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .env_remove("CARGO")
            .env_remove("RUSTC");
        cmd
    }

    fn astra(&self, args: &[&str]) -> Output {
        self.command(env!("CARGO_BIN_EXE_astra"))
            .args(args)
            .output()
            .unwrap()
    }

    fn example(&self) -> PathBuf {
        self.file("main.mika", EXAMPLE);
        ok(self.astra(&["lock", "--target", TARGET]));
        ok(self.astra(&["native", "--target", TARGET, "--locked", "-o", "csv"]));
        let exe = self.0.join("csv");
        assert!(fs::read(&exe).unwrap().starts_with(b"\x7fELF"));
        exe
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ok(output: Output) -> Vec<u8> {
    assert!(output.status.success(), "{output:?}");
    output.stdout
}

#[test]
fn bundled_module_is_target_checked_and_enforces_typed_limits_and_effects() {
    let work = Work::new();
    work.example();
    // The CLI argument helpers in csv_filter are Linux-specific.
    work.file(
        "main.mika",
        include_str!("../../../examples/native/csv_rewrite.mika"),
    );
    ok(work.astra(&["native", "--target", "windows-x86_64", "-o", "csv.exe"]));
    assert!(fs::read(work.0.join("csv.exe")).unwrap().starts_with(b"MZ"));

    for (body, expected) in [
        ("func main() { csv_rewrite(786433, false); }", "argument"),
        (
            "func Pure<int> wrong() { return csv_rewrite(4096, false); }\nfunc main() {}",
            "perform IO",
        ),
        (
            "import { csv_native_stop } from @csv\nfunc main() {}",
            "does not export",
        ),
    ] {
        work.file(
            "test.mika",
            format!("import {{ csv_rewrite }} from @csv\n{body}"),
        );
        let output = work.astra(&["check", "--native", "--target", TARGET, "test.mika"]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && stderr.contains(expected),
            "{stderr}"
        );
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod host {
    use super::*;

    fn from_stdin(work: &Work, exe: &Path, bytes: &[u8]) -> Output {
        let input = fs::File::open(work.file("stdin.csv", bytes)).unwrap();
        work.command(exe).arg("-").stdin(input).output().unwrap()
    }

    // Independent writer used only by tests. Input may be minimally quoted,
    // but expected output always quotes every byte field.
    fn encoded(output: &mut Vec<u8>, cells: &[Vec<u8>], quote_all: bool) {
        for (i, cell) in cells.iter().enumerate() {
            if i > 0 {
                output.push(b',');
            }
            let quote = quote_all
                || cell
                    .iter()
                    .any(|byte| matches!(byte, b',' | b'"' | b'\r' | b'\n'));
            if quote {
                output.push(b'"');
            }
            for &byte in cell {
                output.push(byte);
                if quote && byte == b'"' {
                    output.push(byte);
                }
            }
            if quote {
                output.push(b'"');
            }
        }
    }

    #[test]
    fn normalizes_quote_escapes_empty_fields_multiline_content_and_eof() {
        let work = Work::new();
        let exe = work.example();
        let sample = b"one,\"two,three\"\n,\"a\"\"b\",\r\n\"line\r\nnext\",\xe9\nlast";
        let expected = b"\"one\",\"two,three\"\r\n\"\",\"a\"\"b\",\"\"\r\n\"line\r\nnext\",\"\xe9\"\r\n\"last\"\r\n";
        work.file("-example.csv", sample);
        let by_file = work
            .command(&exe)
            .args(["--", "-example.csv"])
            .output()
            .unwrap();
        assert_eq!(ok(by_file), expected);
        assert_eq!(ok(from_stdin(&work, &exe, sample)), expected);
        assert_eq!(ok(from_stdin(&work, &exe, expected)), expected);
        assert_eq!(ok(from_stdin(&work, &exe, b"")), b"");
        assert_eq!(
            ok(from_stdin(&work, &exe, b",\r\n\n\"\"")),
            b"\"\",\"\"\r\n\"\"\r\n\"\"\r\n"
        );
        assert!(
            String::from_utf8(ok(work.command(&exe).arg("--help").output().unwrap()))
                .unwrap()
                .contains("usage: mika-csv")
        );
        assert_eq!(
            work.command(&exe)
                .args(["a", "b"])
                .output()
                .unwrap()
                .status
                .code(),
            Some(2)
        );
    }

    #[test]
    fn handles_quotes_and_crlf_split_at_the_64_kib_read_boundary() {
        let work = Work::new();
        let exe = work.example();

        let text = vec![b'a'; 65_534];
        let mut input = vec![b'"'];
        input.extend_from_slice(&text);
        assert_eq!(input.len(), 65_535);
        input.extend_from_slice(b"\"\"tail\",b\r\n");
        let mut cell = text;
        cell.extend_from_slice(b"\"tail");
        let mut expected = Vec::new();
        encoded(&mut expected, &[cell, b"b".to_vec()], true);
        expected.extend_from_slice(b"\r\n");
        assert_eq!(ok(from_stdin(&work, &exe, &input)), expected);

        let text = vec![b'x'; 65_535];
        let mut input = text.clone();
        input.extend_from_slice(b"\r\nend");
        let mut expected = Vec::new();
        encoded(&mut expected, &[text], true);
        expected.extend_from_slice(b"\r\n\"end\"\r\n");
        assert_eq!(ok(from_stdin(&work, &exe, &input)), expected);
    }

    #[test]
    fn error_offsets_and_record_limits_do_not_emit_the_failed_record() {
        let work = Work::new();
        let exe = work.example();
        for (bad, offset) in [
            (b"\"open".as_slice(), 8),
            (b"a\"b", 4),
            (b"\"a\" b", 6),
            (b"a\rb", 5),
            (b"a\r", 5),
        ] {
            let mut input = b"ok\n".to_vec();
            input.extend_from_slice(bad);
            let output = from_stdin(&work, &exe, &input);
            assert_eq!(output.status.code(), Some(2));
            assert_eq!(output.stdout, b"\"ok\"\r\n");
            assert_eq!(
                String::from_utf8(output.stderr).unwrap(),
                format!("mika-csv: malformed CSV at input byte {offset}\n")
            );
        }

        let mut text = vec![b'x'; 786_428];
        let mut expected = Vec::new();
        encoded(&mut expected, &[text.clone()], true);
        expected.extend_from_slice(b"\r\n");
        assert_eq!(expected.len(), 786_432);
        assert_eq!(ok(from_stdin(&work, &exe, &text)), expected);
        text.push(b'x');
        let output = from_stdin(&work, &exe, &text);
        assert_eq!(output.status.code(), Some(3));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("byte 786428"));

        work.file(
            "limit.mika",
            "import { csv_rewrite } from @csv\nfunc main() { println(csv_rewrite(4, false)); }",
        );
        ok(work.astra(&["native", "limit.mika", "--target", TARGET, "-o", "limit"]));
        let exe = work.0.join("limit");
        let too_large = from_stdin(&work, &exe, b"x");
        assert!(too_large.stderr.is_empty());
        assert_eq!(ok(too_large), b"2\n");
        assert_eq!(ok(from_stdin(&work, &exe, b"\n")), b"\"\"\r\n0\n");
    }

    #[test]
    fn handles_thousands_of_mixed_records_and_is_idempotent() {
        let work = Work::new();
        let exe = work.example();
        let mut input = Vec::new();
        let mut expected = Vec::new();
        let mut state = 0xc57a_4180_u32;
        let mut rnd = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        for i in 0..18_000 {
            let mut fields = vec![format!("row-{i}").into_bytes()];
            for _ in 0..1 + rnd() % 7 {
                fields.push((0..rnd() % 40).map(|_| rnd() as u8).collect());
            }
            // First field nonempty; no ambiguity between an empty file and
            // an empty unquoted final record with no terminator.
            encoded(&mut input, &fields, i % 4 == 0);
            encoded(&mut expected, &fields, true);
            expected.extend_from_slice(b"\r\n");
            if i < 17_999 {
                input.extend_from_slice(if i % 3 == 0 { b"\r\n" } else { b"\n" });
            }
        }
        assert!(input.len() > 1_000_000);
        assert_eq!(ok(from_stdin(&work, &exe, &input)), expected);
        assert_eq!(ok(from_stdin(&work, &exe, &expected)), expected);
    }
}
