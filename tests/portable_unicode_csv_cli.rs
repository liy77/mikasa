#![cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn checked(out: Output) -> String {
    assert!(out.status.success(), "{:?}", out);
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}
#[test]
fn unicode_csv_same_named_import_executes_as_vm_and_standalone() {
    let dir = Scratch(std::env::temp_dir().join(format!(
        "mikasa-portable-unicode-csv-{}",
        std::process::id()
    )));
    fs::create_dir(&dir.0).unwrap();
    fs::write(
        dir.0.join("main.mika"),
        include_str!("../examples/native/portable_unicode_csv.mika"),
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&dir.0)
            .args(args)
            .output()
            .unwrap()
    };
    let expected = "true\n".repeat(22);
    for mode in [
        &["vm", "run", "main.mika"][..],
        &["vm", "run", "--owned", "main.mika"][..],
    ] {
        assert_eq!(checked(run(mode)), expected);
    }
    for (target, exe, magic, local) in [
        (
            "linux-x86_64",
            "unicode-csv",
            b"\x7fELF".as_slice(),
            cfg!(target_os = "linux"),
        ),
        (
            "windows-x86_64",
            "unicode-csv.exe",
            b"MZ".as_slice(),
            cfg!(windows),
        ),
    ] {
        checked(run(&["build", "--target", target, "main.mika", "-o", exe]));
        assert!(fs::read(dir.0.join(exe)).unwrap().starts_with(magic));
        if local {
            assert_eq!(
                checked(
                    Command::new(dir.0.join(exe))
                        .current_dir(&dir.0)
                        .env("PATH", "")
                        .output()
                        .unwrap()
                ),
                expected
            );
        }
    }
}

#[allow(dead_code)]
#[path = "../std/csv_text.rs"]
mod reference_csv;

fn literal(value: &str) -> String {
    let mut result = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => result.push_str("\\\""),
            '\\' => result.push_str("\\\\"),
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\0' => result.push_str("\\0"),
            _ => result.push(c),
        }
    }
    result.push('"');
    result
}

#[test]
fn csv_shape_matches_existing_buffered_parser() {
    let dir = Scratch(
        std::env::temp_dir().join(format!("mikasa-portable-csv-shape-{}", std::process::id())),
    );
    fs::create_dir(&dir.0).unwrap();
    let mut samples = vec![
        "".into(),
        "\n".into(),
        "\r\n".into(),
        ",".into(),
        "a,\n\n".into(),
        "\"a,b\",\"x\"\"y\"\r\n\"CR\ronly\",x\n".into(),
        "\"lf\nin\nquotes\",\"\r\n\",\"\0\"".into(),
        "a\rb".into(),
        "é\"".into(),
        "\"é\"x".into(),
        "\"unfinished".into(),
        "\n".repeat(4096),
        "\n".repeat(4097),
        ",".repeat(16383),
        ",".repeat(16384),
    ];
    for a in ["x", "", "\"x,y\"", "\"x\"\"y\"", "\"x\ny\""] {
        for b in ["z", "", "\"é\"", "\"\r\""] {
            samples.push(format!("{a},{b}\r\n{b}\n"));
        }
    }
    let mut source = String::from(
        r#"
import { portable_csv_column_counts, portable_csv_is_rectangular } from @portable_data
func void show(text: &str) {
    match portable_csv_column_counts(text) {
        Ok(counts) => {
            println(counts.len())
            mut sum = 0
            mut hash = 0
            for i in 0..counts.len() {
                sum += counts[i]
                hash = (hash*31 + counts[i])%1000003
            }
            println(sum)
            println(hash)
        },
        Err(code) => println(code),
    }
    match portable_csv_is_rectangular(text) {
        Ok(flag) => println(flag),
        Err(code) => println(code),
    }
}
func main() {
"#,
    );
    let mut expected = String::new();
    for text in samples {
        source.push_str(&format!("    show({})\n", literal(&text)));
        match reference_csv::parse(&text) {
            Ok(records) => {
                let mut hash = 0;
                for r in &records {
                    hash = (hash * 31 + r.len()) % 1000003;
                }
                let sum: usize = records.iter().map(Vec::len).sum();
                let rectangle = records
                    .first()
                    .is_none_or(|first| records.iter().all(|row| row.len() == first.len()));
                expected.push_str(&format!("{}\n{sum}\n{hash}\n{rectangle}\n", records.len()));
            }
            Err(error) => {
                let code = if error == "csv_limit" {
                    "-1"
                } else {
                    error.strip_prefix("csv_syntax:").unwrap()
                };
                expected.push_str(&format!("{code}\n{code}\n"));
            }
        }
    }
    source.push_str("}\n");
    fs::write(dir.0.join("main.mika"), source).unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&dir.0)
            .args(args)
            .output()
            .unwrap()
    };
    assert_eq!(checked(run(&["vm", "run", "main.mika"])), expected);
    let target = if cfg!(windows) {
        "windows-x86_64"
    } else {
        "linux-x86_64"
    };
    let filename = if cfg!(windows) { "csv.exe" } else { "csv" };
    checked(run(&[
        "build",
        "--target",
        target,
        "main.mika",
        "-o",
        filename,
    ]));
    assert_eq!(
        checked(
            Command::new(dir.0.join(filename))
                .current_dir(&dir.0)
                .env("PATH", "")
                .output()
                .unwrap()
        ),
        expected
    );
}
