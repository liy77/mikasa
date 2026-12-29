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

#[test]
fn standalone_csv_output_can_exceed_the_public_text_decoder_limit() {
    let scratch = Scratch::new();
    let source = scratch.source();
    let exact = "\u{00e9}".repeat(32_766);
    let over = format!("{exact}a");
    for (text, size) in [(&exact, 65_536), (&over, 65_537)] {
        let encoded = reference::stringify(&reference::parse(text).unwrap()).unwrap();
        assert_eq!(encoded.len(), size);
        assert_eq!(encoded, format!("\"{text}\"\r\n"));
    }
    fs::write(
        &source,
        format!(
            r#"
import("portable_csv_table.mika")
import {{ utf8_from_bytes }} from @text_data

func void show_encoded(encoded: Vec<int>) {{
    size = encoded.len()
    println("{{}} {{}} {{}} {{}} {{}} {{}} {{}} {{}}", size, encoded[0], encoded[1], encoded[2], encoded[size - 4], encoded[size - 3], encoded[size - 2], encoded[size - 1])
    match utf8_from_bytes(encoded) {{
        Ok(decoded) => println("text {{}}", decoded.byte_len()),
        Err(reason) => println("text error {{}}", reason),
    }}
}}

func void show_table(table: &Vec<int>) {{
    match portable_csv_stringify_table(table) {{
        Ok(encoded) => {{ show_encoded(encoded) }},
        Err(code) => {{ println("stringify error {{}}", code) }},
    }}
}}

func void show(text: &str) {{
    match portable_csv_parse_table(text) {{
        Ok(table) => {{ show_table(&table) }},
        Err(code) => {{ println("parse error {{}}", code) }},
    }}
}}

func main() {{
    show("{exact}")
    show("{over}")
}}
"#
        ),
    )
    .unwrap();
    let astra = env!("CARGO_BIN_EXE_astra");
    let vm = successful(
        scratch
            .command(astra)
            .arg("run")
            .arg(&source)
            .output()
            .unwrap(),
    );
    assert_eq!(
        vm,
        b"65536 34 195 169 169 34 13 10\ntext 65536\n65537 34 195 169 97 34 13 10\ntext error text_data: byte vector exceeds 65536 items\n"
    );
    let exe = scratch.0.join("boundary.exe");
    successful(
        scratch
            .command(astra)
            .arg("native")
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap(),
    );
    let magic = if cfg!(windows) {
        b"MZ".as_slice()
    } else {
        b"\x7fELF".as_slice()
    };
    assert!(fs::read(&exe).unwrap().starts_with(magic));
    assert_eq!(successful(scratch.command(exe).output().unwrap()), vm);
}

#[test]
fn common_csv_normalizes_in_vm_and_standalone_without_a_host() {
    let scratch = Scratch::new();
    let source = scratch.0.join("normalize.mika");
    let cases = [
        "id,note\r\ncaf\u{e9},\"quoted \"\"word\"\"\nnext\"\n",
        "a,\n\n",
        "",
        "zero\0inside",
        "\"long field\"x",
        "a\rb",
        "\"unclosed",
        &"x".repeat(262_140),
        &"x".repeat(262_141),
        &"x".repeat(262_145),
    ];
    let mut body = format!(
        "{}\n",
        r#"import { normalize } from @csv_text
func void report(input: &str) {
    match normalize(input) {
        Ok(encoded) => print("ok {}:{}\n", encoded.byte_len(), encoded),
        Err(reason) => println("error {}", reason),
    }
}
func main() {"#
    );
    let mut expected = String::new();
    for input in cases {
        // JSON escaping keeps ASCII controls, quotes and embedded NUL explicit.
        let quoted = serde_json::to_string(input)
            .unwrap()
            .replace("\\u0000", "\\0");
        body.push_str(&format!("    report({quoted})\n"));
        match reference::normalize(input) {
            Ok(encoded) => expected.push_str(&format!("ok {}:{encoded}\n", encoded.len())),
            Err(reason) => expected.push_str(&format!("error {reason}\n")),
        }
    }
    body.push_str("}\n");
    fs::write(&source, body).unwrap();
    let astra = env!("CARGO_BIN_EXE_astra");
    let vm = successful(
        scratch
            .command(astra)
            .arg("run")
            .arg(&source)
            .output()
            .unwrap(),
    );
    assert_eq!(vm, expected.as_bytes());
    let exe = scratch.0.join("normalize.exe");
    successful(
        scratch
            .command(astra)
            .arg("native")
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap(),
    );
    let magic = if cfg!(windows) {
        b"MZ".as_slice()
    } else {
        b"\x7fELF".as_slice()
    };
    assert!(fs::read(&exe).unwrap().starts_with(magic));
    assert_eq!(successful(scratch.command(exe).output().unwrap()), vm);
}

#[test]
fn standalone_csv_named_import_rejects_other_exports_and_source_locks() {
    let scratch = Scratch::new();
    let source = scratch.0.join("unsupported.mika");
    let astra = env!("CARGO_BIN_EXE_astra");
    for example in [
        "import { unknown } from @csv_text\nfunc main() {}",
        "import { stringify } from @csv_text\nfunc main() { stringify(0) }",
        "import { normalize } from @csv_text\nfunc main() {}\nfunc void normalize() {}",
        "import { parse } from @csv_text\nfunc main() { rows = parse(\"a\").unwrap(); println(rows) }",
        "import { parse } from @csv_text\nfunc main() { rows = parse(\"a\").unwrap(); rows[0][0] = \"b\" }",
    ] {
        fs::write(&source, example).unwrap();
        let out = scratch
            .command(astra)
            .arg("check")
            .arg(&source)
            .arg("--native")
            .output()
            .unwrap();
        assert!(!out.status.success(), "{out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("csv_text"),
            "{out:?}"
        );
    }
    fs::write(
        &source,
        "import { normalize } from @csv_text\nfunc main() {}",
    )
    .unwrap();
    let out = scratch
        .command(astra)
        .arg("lock")
        .arg(&source)
        .output()
        .unwrap();
    assert!(!out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("not supported by native source locks"),
        "{out:?}"
    );
}

#[test]
fn common_csv_parses_edits_and_serializes_identical_source() {
    let scratch = Scratch::new();
    let source = scratch.0.join("edit.mika");
    fs::write(
        &source,
        include_str!("../../../examples/mikasa/csv_edit.mika"),
    )
    .unwrap();
    let astra = env!("CARGO_BIN_EXE_astra");
    let vm = successful(
        scratch
            .command(astra)
            .arg("run")
            .arg(&source)
            .output()
            .unwrap(),
    );
    let expected = concat!(
        "rows 3 columns 2\n",
        "old caf\u{e9}, \"example\"\n",
        "new novo\n\"valor\"\n",
        "\"id\",\"note\"\r\n\"1\",\"novo\n\"\"valor\"\"\"\r\n\"\"\r\n\n",
        "invalid csv_syntax:5\n",
        "parsed b\n",
    );
    assert_eq!(vm, expected.as_bytes());
    let exe = scratch.0.join("edit.exe");
    successful(
        scratch
            .command(astra)
            .arg("native")
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap(),
    );
    let image = fs::read(&exe).unwrap();
    let magic = if cfg!(windows) {
        b"MZ".as_slice()
    } else {
        b"\x7fELF".as_slice()
    };
    assert!(image.starts_with(magic));
    assert_eq!(successful(scratch.command(exe).output().unwrap()), vm);
}

#[test]
fn common_csv_edit_retains_the_256_kib_serialization_limit() {
    let scratch = Scratch::new();
    let source = scratch.0.join("limit.mika");
    let long = "x".repeat(262_139);
    let too_long = "y".repeat(262_145);
    let program = format!(
        r#"
import {{ parse, stringify }} from @csv_text
func void report(input: &str) {{
    mut rows = parse(input).unwrap()
    rows[0][0] = "{long}x"
    match stringify(&rows) {{
        Ok(text) => println("{{}} {{}}", text.byte_len(), text.byte_at(text.byte_len() - 1)),
        Err(reason) => println("{{}}", reason),
    }}
    rows[0][0] = "{long}xx"
    match stringify(&rows) {{
        Ok(_) => println("unexpected"),
        Err(reason) => println("{{}}", reason),
    }}
}}
func main() {{
    report("{long}")
    match parse("{too_long}") {{
        Ok(_) => println("unexpected"),
        Err(reason) => println("{{}}", reason),
    }}
}}
"#
    );
    fs::write(&source, program).unwrap();
    let astra = env!("CARGO_BIN_EXE_astra");
    let vm = successful(
        scratch
            .command(astra)
            .arg("run")
            .arg(&source)
            .output()
            .unwrap(),
    );
    assert_eq!(vm, b"262144 10\ncsv_limit\ncsv_limit\n");
    let exe = scratch.0.join("limit.exe");
    successful(
        scratch
            .command(astra)
            .arg("native")
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .unwrap(),
    );
    assert_eq!(successful(scratch.command(exe).output().unwrap()), vm);
}
