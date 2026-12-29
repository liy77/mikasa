use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mikasa-inspect-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        fs::write(self.0.join(name), content).unwrap();
    }

    fn inspect(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env("MUI_DEV_BIN", self.0.join("DO_NOT_OPEN"))
            .env("MOCIDA_RS_DIR", self.0.join("DO_NOT_OPEN"))
            .arg("inspect")
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn assert_error(output: Output, contains: &str) {
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(output.stdout.is_empty(), "partial summary: {output:?}");
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains(contains), "{error:?} lacks {contains:?}");
}

fn json(output: &Output) -> Value {
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn stable_summary_excludes_bodies_methods_and_comments_and_preserves_locations() {
    let fixture = Fixture::new();
    fixture.write(
        "local.mika",
        r#"// view Fake() {} BODY_COMMENT_MARKER
struct Meter { value: int }
impl Meter {
    func int internal() { return 123 }
}
  pub func int adjust(balance: int /* HIDDEN_PARAM_COMMENT */, change: int)
    requires { balance > 0 }
    ghost { before = balance }
    ensures { result == old(balance) + change }
  {
    println("BODY_ONLY_MARKER")
    return balance + change
  }
func<T> T identity(item: T) { return item }
func int twice(value: int) => value * 2
func App() {}
func view render() {}
"#,
    );
    let args = ["local.mika", "--format", "json"];
    let out = fixture.inspect(&args);
    let report = json(&out);
    let other = fixture.inspect(&args);
    assert_eq!(other.stdout, out.stdout);
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["scope"], "top_level_free_functions");
    let functions = report["functions"].as_array().unwrap();
    assert_eq!(functions.len(), 5);
    assert_eq!(functions[0]["line"], 6);
    assert_eq!(functions[0]["column"], 3);
    assert_eq!(
        functions[0]["signature"],
        "pub func int adjust(balance: int , change: int)"
    );
    assert_eq!(
        functions[0]["contracts"],
        serde_json::json!([
            {"kind":"requires", "text":"requires { balance > 0 }"},
            {"kind":"ghost", "text":"ghost { before = balance }"},
            {"kind":"ensures", "text":"ensures { result == old(balance) + change }"}
        ])
    );
    assert_eq!(functions[1]["signature"], "func<T> T identity(item: T)");
    assert_eq!(functions[2]["signature"], "func int twice(value: int)");
    let raw = String::from_utf8(out.stdout).unwrap();
    for excluded in [
        "BODY_ONLY_MARKER",
        "BODY_COMMENT_MARKER",
        "HIDDEN_PARAM_COMMENT",
        "internal",
        "local.mika",
        "value * 2",
    ] {
        assert!(!raw.contains(excluded), "leaked {excluded}: {raw}");
    }
    let filtered = fixture.inspect(&["local.mika", "--function", "adjust"]);
    assert!(filtered.status.success(), "{filtered:?}");
    let text = String::from_utf8(filtered.stdout).unwrap();
    assert!(text.contains("6:3 pub func int adjust("), "{text}");
    assert!(text.contains("  ghost { before = balance }"), "{text}");
    assert!(!text.contains("identity"));
}

#[test]
fn does_not_load_imports_or_project_files_and_never_runs_marker() {
    let fixture = Fixture::new();
    fixture.write("mikasa.toml", "[not-valid");
    fixture.write("properties.kson", "execute-payload {");
    fixture.write("unloadable.mika", "func @@@ not valid");
    fixture.write(
        "main.mika",
        r#"import("unloadable.mika")
import { write_file } from @fs
func main() {
    write_file("unexpected-marker.txt", "WAS_EXECUTED")
    println("BODY_ONLY")
}
"#,
    );
    let report = json(&fixture.inspect(&["main.mika", "--format", "json"]));
    assert_eq!(report["functions"][0]["name"], "main");
    assert!(!fixture.0.join("unexpected-marker.txt").exists());
    assert_eq!(
        fs::read_to_string(fixture.0.join("mikasa.toml")).unwrap(),
        "[not-valid"
    );
    assert!(!report.to_string().contains("unloadable.mika"));
    assert_error(fixture.inspect(&[]), "required");
}

#[test]
fn malformed_input_and_mocidaui_are_rejected_without_partial_summary() {
    let fixture = Fixture::new();
    let input = |name| fixture.inspect(&[name, "--format", "json"]);
    fixture.write("no_close.mika", "func good() {}\nfunc bad() {");
    assert_error(input("no_close.mika"), "2:13: unclosed delimiter");
    fixture.write("comment.mika", "func good() {}\n/* never closed");
    assert_error(input("comment.mika"), "unterminated block comment");
    fixture.write("missing_body.mika", "func missing()");
    assert_error(input("missing_body.mika"), "body delimiter");
    fixture.write(
        "bad_contract.mika",
        "func checked(x: int) requires { external(x) } {}",
    );
    assert_error(input("bad_contract.mika"), "calls are not allowed");
    fixture.write("app.mui", "view Inventory() {}");
    assert_error(input("app.mui"), ".mika");
    fixture.write("view.mika", "view Inventory() {}");
    assert_error(input("view.mika"), "MocidaUI");
    fixture.write("app.mika", "App () { name: \"Inventory\" }");
    assert_error(input("app.mika"), "MocidaUI");
    fixture.write("bytes.mika", [0xff, 0x80]);
    assert_error(input("bytes.mika"), "UTF-8");
    let dir = fixture.0.join("folder.mika");
    fs::create_dir(&dir).unwrap();
    assert_error(input("folder.mika"), "regular");
    assert_error(input("absent.mika"), "inspect:");
}

#[test]
fn bounded_input_and_output_and_ambiguous_selection_are_fail_closed() {
    let fixture = Fixture::new();
    fixture.write(
        "duplicate.mika",
        "func duplicate() {}\nfunc duplicate() {}\n",
    );
    assert_error(
        fixture.inspect(&["duplicate.mika", "--function", "duplicate"]),
        "found 2",
    );
    assert_error(
        fixture.inspect(&["duplicate.mika", "--function", "absent"]),
        "found 0",
    );
    fixture.write("large.mika", vec![b' '; 256 * 1024 + 1]);
    assert_error(fixture.inspect(&["large.mika"]), "256 KiB");
    fixture.write(
        "deep.mika",
        format!(
            "func deep() {{ return {}1{} }}",
            "(".repeat(68),
            ")".repeat(68)
        ),
    );
    assert_error(fixture.inspect(&["deep.mika"]), "64-level delimiter");
    fixture.write("tokens.mika", "func a() {}\n".repeat(900));
    assert_error(fixture.inspect(&["tokens.mika"]), "4096-token");
    let large_output = (0..200)
        .map(|n| format!("func a{}{}() {{}}\n", "z".repeat(300), n))
        .collect::<String>();
    fixture.write("wide.mika", large_output);
    assert_error(
        fixture.inspect(&["wide.mika", "--format", "json"]),
        "64 KiB",
    );
    assert!(fixture
        .inspect(&[
            "wide.mika",
            "--format",
            "json",
            "--function",
            &format!("a{}110", "z".repeat(300))
        ])
        .status
        .success());
}

#[test]
fn final_symlink_is_rejected_where_the_platform_can_create_one() {
    let fixture = Fixture::new();
    fixture.write("regular.mika", "func main() {}");
    let target = fixture.0.join("regular.mika");
    let symlink = fixture.0.join("link.mika");
    match link_file(&target, &symlink) {
        Ok(()) => assert_error(
            fixture.inspect(&["link.mika"]),
            "no final symlink or reparse point",
        ),
        Err(error)
            if cfg!(windows)
                && (error.kind() == io::ErrorKind::PermissionDenied
                    || error.raw_os_error() == Some(1314)) =>
        {
            // Standard Windows user accounts may not have Developer Mode or
            // SeCreateSymbolicLinkPrivilege. The network/device case below
            // still exercises Windows-side path rejection without privileges.
        }
        Err(error) => panic!("{error}"),
    }
    #[cfg(windows)]
    assert_error(
        fixture.inspect(&[r"\\.\pipe\cannot-open.mika"]),
        "network or device path",
    );
}

#[cfg(unix)]
fn link_file(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}
#[cfg(windows)]
fn link_file(target: &Path, link: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

#[test]
fn compact_rows_recover_all_json_data_with_the_same_order_and_filter() {
    let f = Fixture::new();
    f.write("inspect.mika", "func int same(x: int) requires { x > 0 } ensures { result == x } { return x }\nfunc int other(x: int) { return x }");
    for filter in [None, Some("same")] {
        let run = |format| {
            let mut args = vec!["inspect.mika", "--format", format];
            if let Some(s) = filter {
                args.extend(["--function", s]);
            }
            f.inspect(&args)
        };
        let normal = run("json");
        let small = run("compact");
        assert!(small.stdout.len() < normal.stdout.len());
        let n = json(&normal);
        let c = json(&small);
        assert_eq!(c[0], "mi1");
        let rows: Vec<_> = n["functions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                let clauses: Vec<_> = f["contracts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| serde_json::json!([c["kind"], c["text"]]))
                    .collect();
                serde_json::json!([f["name"], f["signature"], f["line"], f["column"], clauses])
            })
            .collect();
        assert_eq!(c, serde_json::json!(["mi1", rows]));
    }
}
