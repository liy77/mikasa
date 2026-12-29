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

const NAMED_IMPORT: &str = "import { portable_scalar_count, portable_csv_row_count, portable_relative_segments } from @portable_data\n";

fn named_source(scratch: &Scratch, source: &str) -> PathBuf {
    let file = scratch.0.join("main.mika");
    fs::write(&file, source).unwrap();
    file
}

#[test]
fn named_data_does_not_resolve_a_local_shadow_and_links_in_vm_and_native() {
    let scratch = Scratch::new();
    let input = named_source(&scratch, &format!("{NAMED_IMPORT}{MAIN}"));
    fs::write(
        scratch.0.join("portable_data.mika"),
        "not a Mikasa module @",
    )
    .unwrap();
    let golden = GOLDEN.replace("\r\n", "\n");
    assert_eq!(checked(scratch.astra(&["run"], &input, None)), golden);
    let (target, filename) = if cfg!(windows) {
        ("windows-x86_64", "data.exe")
    } else {
        ("linux-x86_64", "data")
    };
    assert_eq!(
        scratch.execute(&scratch.native(&input, target, filename)),
        golden
    );
}

#[test]
fn installed_portable_data_explicit_path_exports_only_the_public_api() {
    let scratch = Scratch::new();
    let dir = scratch.0.join("fresh install").join("std");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("portable_data.mika"), MODULE).unwrap();
    let import = "import { portable_scalar_count, portable_csv_row_count, portable_relative_segments } from \"./fresh install/std/portable_data.mika\"\n";
    let input = named_source(&scratch, &format!("{import}{MAIN}"));
    let golden = GOLDEN.replace("\r\n", "\n");
    assert_eq!(checked(scratch.astra(&["run"], &input, None)), golden);
    let (target, filename) = if cfg!(windows) {
        ("windows-x86_64", "installed-data.exe")
    } else {
        ("linux-x86_64", "installed-data")
    };
    assert_eq!(
        scratch.execute(&scratch.native(&input, target, filename)),
        golden
    );
    let private = named_source(
        &scratch,
        "import { portable_path_sep } from \"./fresh install/std/portable_data.mika\"\nprintln(7)",
    );
    let refusal = scratch.astra(&["run"], &private, None);
    assert!(!refusal.status.success() && refusal.stdout.is_empty());
    assert!(String::from_utf8_lossy(&refusal.stderr).contains("private"));
}

#[test]
fn named_data_refuses_private_and_unknown_names_and_owned_artifact_without_closure() {
    let scratch = Scratch::new();
    for name in ["portable_path_sep", "portable_undefined"] {
        let input = named_source(
            &scratch,
            &format!("import {{ {name} }} from @portable_data\nprintln(7)"),
        );
        let refusal = scratch.astra(&["run"], &input, None);
        assert!(!refusal.status.success(), "{refusal:?}");
        assert!(refusal.stdout.is_empty(), "{refusal:?}");
        assert!(String::from_utf8_lossy(&refusal.stderr).contains("does not export"));
    }
    let collision = named_source(
        &scratch,
        &format!("{NAMED_IMPORT}func int portable_scalar_count() {{ return 9 }}\nprintln(7)"),
    );
    let refuse = scratch.astra(&["run"], &collision, None);
    assert!(
        !refuse.status.success() && refuse.stdout.is_empty(),
        "{refuse:?}"
    );
    assert!(
        String::from_utf8_lossy(&refuse.stderr).contains("collides with a project declaration"),
        "{refuse:?}"
    );
    let input = named_source(&scratch, &format!("{NAMED_IMPORT}{MAIN}"));
    let artifact = scratch.0.join("owned.ast");
    for (args, output) in [
        (&["build", "--owned"][..], Some(artifact.as_path())),
        (&["lock"][..], None),
    ] {
        let refusal = scratch.astra(args, &input, output);
        assert!(!refusal.status.success(), "{refusal:?}");
        assert!(refusal.stdout.is_empty(), "{refusal:?}");
        assert!(
            String::from_utf8_lossy(&refusal.stderr).contains("explicit file import"),
            "{refusal:?}"
        );
    }
    assert!(!artifact.exists());
}

#[cfg(feature = "jit")]
#[test]
fn named_data_jit_matches_golden_repeatedly_and_uses_fuel() {
    let scratch = Scratch::new();
    let input = named_source(&scratch, &format!("{NAMED_IMPORT}{MAIN}"));
    let out = scratch.astra(&["jit", "--repeat", "2", "--timings"], &input, None);
    let timing = String::from_utf8_lossy(&out.stderr);
    assert!(
        timing.contains("astra jit: compile_us=") && timing.contains("repeats=2"),
        "{out:?}"
    );
    assert_eq!(checked(out), GOLDEN.replace("\r\n", "\n").repeat(2));
    let refusal = scratch.astra(&["jit", "--fuel", "1"], &input, None);
    assert!(!refusal.status.success(), "{refusal:?}");
    assert!(refusal.stdout.is_empty(), "{refusal:?}");
    assert!(
        String::from_utf8_lossy(&refusal.stderr).contains("fuel exhausted"),
        "{refusal:?}"
    );
}

#[test]
fn machine_code_concatenates_utf8_and_compares_contents_not_addresses() {
    let scratch = Scratch::new();
    let input = scratch.0.join("strings.mika");
    fs::write(
        &input,
        r#"
func main() {
    joined = "é\0" + "猫"
    separate = "é" + "\0猫"
    saved = joined + "!"
    nums: Vec<int> = [17, 18]
    println(joined)
    println(saved)
    println(joined == separate, joined == "é\0猫", joined != "é\0狗", "" == "" + "")
    if saved != joined {
        println("branch", joined.byte_len(), joined.byte_at(2), nums[1])
    }
}
"#,
    )
    .unwrap();
    let target = if cfg!(windows) {
        "windows-x86_64"
    } else {
        "linux-x86_64"
    };
    let exe = scratch.native(&input, target, "strings.exe");
    const EXPECTED: &str = "é\0猫\né\0猫!\ntrue true true true\nbranch 6 0 18\n";
    let vm = scratch.astra(&["run"], &input, None);
    assert!(vm.status.success(), "{vm:?}");
    assert_eq!(vm.stdout, EXPECTED.as_bytes());
    let native = Command::new(&exe)
        .current_dir(&scratch.0)
        .env("PATH", scratch.0.join("no-external-tools"))
        .output()
        .unwrap();
    assert!(native.status.success(), "{native:?}");
    assert_eq!(native.stdout, vm.stdout);
}

#[test]
fn native_utf8_arena_rejects_its_limit_without_corrupting_output() {
    let scratch = Scratch::new();
    let input = scratch.0.join("large_strings.mika");
    fs::write(
        &input,
        r#"
func main() {
    mut payload = "é"
    for i in 0..22 {
        payload = payload + payload
    }
    println(payload)
}
"#,
    )
    .unwrap();
    let target = if cfg!(windows) {
        "windows-x86_64"
    } else {
        "linux-x86_64"
    };
    let exe = scratch.native(&input, target, "large_strings.exe");
    let result = Command::new(&exe)
        .current_dir(&scratch.0)
        .env("PATH", scratch.0.join("no-external-tools"))
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(1), "{result:?}");
    assert!(result.stdout.is_empty(), "{result:?}");
    assert_eq!(result.stderr, b"astra: native UTF-8 arena exceeds 1 MiB\n");
}
