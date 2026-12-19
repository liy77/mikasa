#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

#[allow(dead_code)]
#[path = "../../../std/csv_text.rs"]
mod buffered_csv;

const MODULE: &str = include_str!("../../../std/portable_data.mika");
const MAIN: &str = include_str!("../../../tests/fixtures/portable_data_main.mika");
const GOLDEN: &str = include_str!("../../../tests/fixtures/portable_data.expected");

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "astra-portable-data-{}-{}",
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

    fn source(&self, script: &str) -> PathBuf {
        fs::write(self.0.join("portable_data.mika"), MODULE).unwrap();
        let file = self.0.join("main.mika");
        fs::write(&file, format!("import(\"portable_data.mika\")\n{script}")).unwrap();
        file
    }

    fn astra(&self, args: &[&str], file: &Path, out: Option<&Path>) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_astra"));
        command
            .args(args)
            .arg(file)
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-external-tools"));
        if let Some(out) = out {
            command.arg("-o").arg(out);
        }
        command.output().unwrap()
    }

    fn native(&self, input: &Path, target: &str, name: &str) -> PathBuf {
        let out = self.0.join(name);
        checked(self.astra(&["native", "--target", target], input, Some(&out)));
        out
    }

    fn execute(&self, path: &Path) -> String {
        checked(
            Command::new(path)
                .current_dir(&self.0)
                .env("PATH", self.0.join("no-external-tools"))
                .output()
                .unwrap(),
        )
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn checked(output: Output) -> String {
    assert!(
        output.status.success(),
        "{:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn native_artifacts_and_vm_match_the_shared_data_fixture() {
    let scratch = Scratch::new();
    let input = scratch.source(MAIN);
    let golden = GOLDEN.replace("\r\n", "\n");
    for mode in [&["run"][..], &["run", "--owned"][..]] {
        assert_eq!(checked(scratch.astra(mode, &input, None)), golden);
    }
    #[cfg(feature = "jit")]
    assert_eq!(checked(scratch.astra(&["jit"], &input, None)), golden);
    for (target, filename, magic, host) in [
        (
            "windows-x86_64",
            "data.exe",
            b"MZ".as_slice(),
            cfg!(windows),
        ),
        (
            "linux-x86_64",
            "data",
            b"\x7fELF".as_slice(),
            cfg!(target_os = "linux"),
        ),
    ] {
        let exe = scratch.native(&input, target, filename);
        assert!(fs::read(&exe).unwrap().starts_with(magic));
        if host {
            assert_eq!(scratch.execute(&exe), golden);
        }
    }
}

// This language test only uses data literals we produce. Preserve actual UTF-8
// rather than relying on backends having the same Unicode escape spelling.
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
fn cross_check_the_same_csv_grammar_and_budget_against_buffered_parse() {
    let samples = [
        "".into(),
        "\n".into(),
        "\r\n".into(),
        ",".into(),
        "a,\n\n".into(),
        "quoted,\"comma, é\",\"x\"\"y\"\r\n\"CR\ronly\",x\n".into(),
        "\"lf\nin\nquotes\",\"\r\n\",\"\0\"".into(),
        "a\rb".into(),
        "é\"".into(),
        "\"é\"x".into(),
        "\"unfinished".into(),
        "\n".repeat(4096),
        "\n".repeat(4097),
        ",".repeat(16383),
        ",".repeat(16384),
        "x".repeat(262144),
        "x".repeat(262145),
    ];
    let mut source = String::from(MAIN.split("func main()").next().unwrap());
    let mut expected = String::new();
    source.push_str("func main() {\n");
    for text in &samples {
        source.push_str(&format!("    show_csv({})\n", literal(text)));
        match buffered_csv::parse(text) {
            Ok(records) => expected.push_str(&format!("csv ok {}\n", records.len())),
            Err(error) if error == "csv_limit" => expected.push_str("csv error -1\n"),
            Err(error) => expected.push_str(&format!(
                "csv error {}\n",
                error.strip_prefix("csv_syntax:").expect("CSV syntax error")
            )),
        }
    }
    for text in ["x".repeat(65536), "x".repeat(65537)] {
        source.push_str(&format!("    show_scalars({})\n", literal(&text)));
    }
    for text in ["x".repeat(4096), "x".repeat(4097)] {
        source.push_str(&format!("    show_path({}, false)\n", literal(&text)));
    }
    source.push_str("}\n");
    expected.push_str("text ok 65536\ntext error -1\npath ok 1\npath error -1\n");

    let scratch = Scratch::new();
    let file = scratch.source(&source);
    assert_eq!(checked(scratch.astra(&["run"], &file, None)), expected);
    let (target, filename) = if cfg!(windows) {
        ("windows-x86_64", "data.exe")
    } else {
        ("linux-x86_64", "data")
    };
    assert_eq!(
        scratch.execute(&scratch.native(&file, target, filename)),
        expected
    );
}
