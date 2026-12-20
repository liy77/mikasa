#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const MODULE: &str = include_str!("../../../std/portable_json_document.mika");
const FIXTURE: &str = include_str!("../../../tests/fixtures/portable_json_document_main.mika");
const EXPECTED: &str = concat!(
    "5 1 88\n",
    "0 18 22\n",
    "3 40 44\n",
    "2 51 57\n",
    "2 78 79\n",
    "4 85 87\n",
    "error -5\n",
    "error -3\n",
    "error -2\n",
    "error -1\n",
    "error -1\n",
    "error -1\n",
    "error -1\n",
);

struct Scratch(PathBuf);

impl Scratch {
    fn new(script: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = loop {
            let path = std::env::temp_dir().join(format!(
                "astra-json-document-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => break path,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("temporary directory: {error}"),
            }
        };
        fs::write(path.join("main.mika"), script).unwrap();
        fs::write(path.join("portable_json_document.mika"), MODULE).unwrap();
        Self(path)
    }

    fn astra(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(arguments)
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .output()
            .unwrap()
    }

    fn execute(&self, executable: &Path) -> Output {
        Command::new(executable)
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .output()
            .unwrap()
    }

    fn compare(&self, expected: &str) {
        let vm = stdout(self.astra(&["run", "main.mika"]));
        assert_eq!(vm, expected);
        for (target, file, magic) in [
            ("windows-x86_64", "fixture.exe", b"MZ".as_slice()),
            ("linux-x86_64", "fixture.elf", b"\x7fELF".as_slice()),
        ] {
            stdout(self.astra(&["native", "--target", target, "main.mika", "-o", file]));
            let artifact = self.0.join(file);
            assert!(fs::read(&artifact).unwrap().starts_with(magic));
            let current = if cfg!(windows) {
                "windows-x86_64"
            } else {
                "linux-x86_64"
            };
            if current == target {
                assert_eq!(stdout(self.execute(&artifact)), expected);
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn standalone_json_matches_vm_on_document_spans_and_pointer_errors() {
    Scratch::new(FIXTURE).compare(EXPECTED);
}

#[test]
fn standalone_json_enforces_caps_and_checks_the_whole_document() {
    let deep_ok = format!("{}null{}", "[".repeat(48), "]".repeat(48));
    let deep_err = format!("{}null{}", "[".repeat(49), "]".repeat(49));
    let huge_pointer = format!("/{}", "z".repeat(4096));
    let excess_segments = "/z".repeat(129);
    let max_document = format!("{}null", " ".repeat(65_532));
    let excess_document = format!("{}null", " ".repeat(65_533));
    let source = format!(
        r#"
import("portable_json_document.mika")
func void check(text: &str, path: &str) {{
    match portable_json_locate(text, path) {{
        Ok(loc) => println("{{}} {{}} {{}}", loc[0], loc[1], loc[2]),
        Err(code) => println("error {{}}", code),
    }}
}}
func main() {{
    check("{deep_ok}", "")
    check("{deep_err}", "")
    check("{{}}", "{huge_pointer}")
    check("{{}}", "{excess_segments}")
    check("{max_document}", "")
    check("{excess_document}", "")
    check("[null,1e+]", "/0")
    check("[null,1.]", "/0")
    check("[null]{{}}", "/0")
    check("[true]", "/0")
}}
"#
    );
    Scratch::new(&source).compare(concat!(
        "4 0 100\nerror -4\nerror -4\nerror -4\n",
        "0 65532 65536\nerror -4\n",
        "error -1\nerror -1\nerror -1\n1 1 5\n",
    ));
}

#[allow(dead_code)]
#[path = "../../../std/json_checked.rs"]
mod json_checked;

#[test]
fn standalone_json_pins_common_pointer_outcomes_and_numeric_profile_difference() {
    const DOC: &str = r#"{"":3,"~1":11,"/":22,"n":null,"a":[7],"raw":18446744073709551615}"#;
    const WIDE: &str = r#"{"wanted":7,"unread":18446744073709551616}"#;
    const BROKEN: &str = r#"{"wanted":7,"unread":[0,]}"#;

    let doc = json_checked::decode(DOC).unwrap();
    let mut expected = String::new();
    let mut calls = String::new();
    for (pointer, token) in [
        ("", DOC),
        ("/", "3"),
        ("/~01", "11"),
        ("/~1", "22"),
        ("/n", "null"),
        ("/raw", "18446744073709551615"),
    ] {
        let found = json_checked::lookup(&doc, pointer).unwrap().unwrap();
        let kind = match json_checked::kind(&found).as_str() {
            "object" => 5,
            "integer" => 2,
            "null" => 0,
            value => panic!("unexpected fixture kind: {value}"),
        };
        if !pointer.is_empty() {
            assert_eq!(json_checked::encode(&found), token);
        }
        if pointer == "/raw" {
            assert_eq!(
                json_checked::as_int(&found),
                Err("json_integer_range".into())
            );
        }
        let start = DOC.find(token).unwrap();
        let end = start + token.len();
        expected.push_str(&format!("{kind} {start} {end}\n"));
        calls.push_str(&format!("    display({DOC:?}, {pointer:?})\n"));
    }

    assert_eq!(json_checked::lookup(&doc, "/missing"), Ok(None));
    assert_eq!(
        json_checked::lookup(&doc, "/missing/~2"),
        Err("json_pointer".into())
    );
    assert_eq!(
        json_checked::lookup(&doc, "/a/01"),
        Err("json_index".into())
    );
    for (pointer, err) in [("/missing", -3), ("/missing/~2", -2), ("/a/01", -5)] {
        calls.push_str(&format!("    display({DOC:?}, {pointer:?})\n"));
        expected.push_str(&format!("error {err}\n"));
    }

    assert_eq!(json_checked::decode(BROKEN), Err("json_invalid".into()));
    calls.push_str(&format!("    display({BROKEN:?}, \"/wanted\")\n"));
    expected.push_str("error -1\n");

    // Portable lookup returns source spans, not the typed library's numbers.
    assert_eq!(json_checked::decode(WIDE), Err("json_integer_range".into()));
    calls.push_str(&format!("    display({WIDE:?}, \"/wanted\")\n"));
    expected.push_str("2 10 11\n");

    let source = format!(
        r#"
import("portable_json_document.mika")
func void display(text: &str, path: &str) {{
    match portable_json_locate(text, path) {{
        Ok(loc) => println("{{}} {{}} {{}}", loc[0], loc[1], loc[2]),
        Err(code) => println("error {{}}", code),
    }}
}}
func main() {{
{calls}}}
"#
    );
    Scratch::new(&source).compare(&expected);
}
