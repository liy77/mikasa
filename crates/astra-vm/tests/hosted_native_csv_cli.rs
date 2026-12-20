#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const EXAMPLE: &str = include_str!("../../../tests/fixtures/hosted_csv_main.mika");
const TABLE: &str = "name,value,notes\r\nAda,\"é,🦜\",\"x\"\"y\"\r\nempty,,null\nquoted,\"line\r\ncontinuation\",none";

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "astra-csv-cell-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => return Self(dir),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("CSV test directory: {e}"),
            }
        }
    }

    fn run(&self, code: &str, options: &[&str]) -> Output {
        fs::write(self.0.join("query.mika"), code).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_astra"));
        command
            .current_dir(&self.0)
            .args(["native-hosted-csv", "query.mika", "--trace"]);
        if use_wsl() {
            command.arg("--wsl");
        }
        command.args(options).output().unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn use_wsl() -> bool {
    cfg!(windows) && std::env::var_os("MIKASA_TEST_WSL_HOSTED_CSV").is_some()
}

fn literal(text: &str) -> String {
    format!(
        "\"{}\"",
        text.replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
    )
}

fn query(text: &str, row: usize, column: usize) -> String {
    format!(
        r#"import {{ csv_cell, cell_byte_at, cell_matches, cell_scalar_count }} from hosted_csv
func main() {{
    match csv_cell({}, {row}, {column}) {{
        Ok(size) => println(size, cell_scalar_count(), cell_byte_at(0), cell_byte_at(size-1), cell_matches(""), cell_matches("null")),
        Err(code) => println("error {{}}", code),
    }}
}}
"#,
        literal(text)
    )
}

fn checked(output: Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr.contains(if cfg!(windows) && !use_wsl() {
            "target=windows-x86_64 execution=pe-child access=literal-csv-cell"
        } else {
            "target=linux-x86_64 execution=elf-child access=literal-csv-cell"
        }),
        "{stderr}"
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn native_image_observes_only_the_selected_utf8_cell() {
    let fixture = Scratch::new();
    assert_eq!(checked(fixture.run(EXAMPLE, &[])), "7 3 195 44 true\n");
    for (text, row, column, expected) in [
        (TABLE, 1, 1, "7 3 195 156 false false\n"),
        (TABLE, 1, 2, "3 3 120 121 false false\n"),
        (TABLE, 2, 1, "0 0 -1 -1 true false\n"),
        (TABLE, 2, 2, "4 4 110 108 false true\n"),
        (TABLE, 3, 1, "18 18 108 110 false false\n"),
        (TABLE, 4, 0, "error -2\n"),
        (TABLE, 1, 3, "error -2\n"),
        ("", 0, 0, "error -2\n"),
        ("a,\"bad", 0, 0, "error -1\n"),
    ] {
        assert_eq!(
            checked(fixture.run(&query(text, row, column), &[])),
            expected
        );
    }
    let fields_over_budget = ",".repeat(16_384);
    assert_eq!(
        checked(fixture.run(&query(&fields_over_budget, 0, 0), &[])),
        "error -3\n"
    );
}

#[test]
fn csv_profile_refuses_file_grants_undeclared_operations_and_invalid_query_shapes() {
    let fixture = Scratch::new();
    let revoked = fixture.run(EXAMPLE, &["--allow-read", "no.txt"]);
    assert!(!revoked.status.success());
    assert!(String::from_utf8_lossy(&revoked.stderr).contains("--allow-read"));
    for code in [
        EXAMPLE.replace(", 1, 1)", ", -1, 0)"),
        EXAMPLE.replace(", 1, 1)", ", 1+0, 0)"),
        EXAMPLE.replace("from hosted_csv", "from hosted_file"),
        EXAMPLE.replace("cell_byte_at(0)", "native_open_arg(0)"),
        EXAMPLE.replace("println(\"error {}\", code)", "println(cell_byte_at(0))"),
        EXAMPLE.replace("cell_byte_at, ", ""),
    ] {
        let got = fixture.run(&code, &[]);
        assert!(!got.status.success() && got.stdout.is_empty(), "{got:?}");
        assert!(
            !String::from_utf8_lossy(&got.stderr).contains("execution="),
            "{got:?}"
        );
    }
}

fn check_tables(wsl: bool, target: &str) {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_astra"));
    command.args([
        "native-hosted-csv",
        "tests/fixtures/hosted_csv_table.mika",
        "--trace",
    ]);
    if wsl {
        command.arg("--wsl");
    }
    command.current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    let output = command.output().expect("invoke hosted CSV table CLI");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(
        output.stdout,
        "\"name\",\"note\"\r\n\"é\",\"new\nvalue\"\r\n".as_bytes()
    );
    assert!(stderr.contains(target), "{stderr}");
    assert!(stderr.contains("broker=csv-table requests=8"), "{stderr}");
}

#[test]
fn csv_table_edits_emit_exact_csv_bytes_on_native_targets() {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        check_tables(false, "target=linux-x86_64 execution=elf-child");
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        check_tables(false, "target=windows-x86_64 execution=pe-child");
        if std::env::var_os("MIKASA_TEST_WSL_HOSTED_CSV").as_deref()
            == Some(std::ffi::OsStr::new("1"))
        {
            check_tables(true, "target=linux-x86_64 execution=elf-child");
        }
    }
}
