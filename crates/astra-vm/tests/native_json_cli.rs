#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const SOURCE: &str = include_str!("../../../tests/fixtures/jit_json.mika");
const GOLDEN: &str = include_str!("../../../tests/fixtures/jit_json.expected");

struct Scratch(PathBuf);

impl Scratch {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-native-json-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("main.mika"), source).unwrap();
        Self(path)
    }

    fn astra(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .args(args)
            .output()
            .unwrap()
    }

    fn native(&self) -> Output {
        let built = self.astra(&["native", "main.mika", "-o", "native.exe"]);
        assert!(built.status.success(), "{built:?}");
        Command::new(self.0.join("native.exe"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .output()
            .unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn stdout(output: &Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout.clone())
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn native_typed_json_matches_the_vm_fixture() {
    let project = Scratch::new(SOURCE);
    let gold = GOLDEN.replace("\r\n", "\n");
    assert_eq!(stdout(&project.astra(&["run", "main.mika"])), gold);
    assert_eq!(stdout(&project.native()), gold);
}

#[test]
fn native_typed_json_keeps_parse_pointer_and_range_errors() {
    let project = Scratch::new(
        r#"
import { decode, lookup, as_int } from @json
func main() {
    match decode("[1,") {
        Ok(_) => { println("bad parse") },
        Err(code) => { println(code) },
    }
    doc = decode("{\"n\":null}").unwrap()
    match lookup(&doc, "/n/x") {
        Ok(Some(_)) => { println("present") },
        Ok(None) => { println("missing") },
        Err(code) => { println(code) },
    }
    match lookup(&doc, "/missing/~2") {
        Ok(Some(_)) => { println("present") },
        Ok(None) => { println("missing") },
        Err(code) => { println(code) },
    }
    n = decode("18446744073709551615").unwrap()
    match as_int(&n) {
        Ok(value) => { println(value) },
        Err(code) => { println(code) },
    }
}
"#,
    );
    let expected = "json_invalid\njson_type\njson_pointer\njson_integer_range\n";
    assert_eq!(stdout(&project.astra(&["run", "main.mika"])), expected);
    assert_eq!(stdout(&project.native()), expected);
}

#[test]
fn native_json_exposes_numbers_and_ordered_keys() {
    let project = Scratch::new(include_str!(
        "../../../tests/fixtures/jit_json_projections.mika"
    ));
    let gold =
        include_str!("../../../tests/fixtures/jit_json_projections.expected").replace("\r\n", "\n");
    assert_eq!(stdout(&project.native()), gold);
}

#[test]
fn native_json_handles_escaped_keys_without_services() {
    let project = Scratch::new(
        r#"
import { decode, object_keys } from @json
func main() {
    doc = decode("{\"z\":1,\"a\\\",\":2}").unwrap()
    match object_keys(&doc) {
        Ok(keys) => {
            println(keys.len())
            println(keys[0])
            println(keys[1])
        },
        Err(code) => { println(code) },
    }
}
"#,
    );
    let expected = "2\na\",\nz\n";
    assert_eq!(stdout(&project.astra(&["run", "main.mika"])), expected);
    assert_eq!(stdout(&project.native()), expected);
}

#[test]
fn standalone_float_rounds_midpoints_and_extreme_exponents() {
    use std::fmt::Write;
    let mut source = String::from("import { decode, as_float } from @json\nfunc main() {\n");
    let halfway = "1.00000000000000011102230246251565404236316680908203125";
    let above = format!("{halfway}{}1", "0".repeat(820));
    let cases = [
        halfway,
        &above,
        "0.1",
        "5e-324",
        "1e-9000",
        "2.2250738585072014e-308",
        "1.7976931348623157e308",
    ];
    for (i, token) in cases.iter().enumerate() {
        let bits = token.parse::<f64>().unwrap().to_bits();
        writeln!(source, "    doc{i} = decode(\"{token}\").unwrap()").unwrap();
        writeln!(
            source,
            "    println(native_math_to_bits64(as_float(&doc{i}).unwrap()) == {bits})"
        )
        .unwrap();
    }
    source.push_str("}\n");
    assert_eq!(
        stdout(&Scratch::new(&source).native()),
        "true\n".repeat(cases.len())
    );
}
