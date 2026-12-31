//! Real scalar-specialized collections on the standalone AOT backend.
#![forbid(unsafe_code)]
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new(source: &str) -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-generic-collections-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("main.mika"), source).unwrap();
        Self(path)
    }
    fn astra(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", "")
            .args(args)
            .output()
            .unwrap()
    }
    fn run(&self, name: &str) -> Output {
        Command::new(self.0.join(name))
            .current_dir(&self.0)
            .env("PATH", "")
            .output()
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn output(out: Output) -> String {
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}
const PROGRAM: &str = include_str!("../../../examples/native/generic_collections.mika");
const EXPECTED: &str = "50\n444\n9223372036854775807\n55\nfalse\n1\ntrue\n1\nfalse\n-31\ntrue\n1\ntrue\n1\ntrue\n7\n77\n7\n2\nfalse\n2\n1\n2\ntrue\nfalse\ntrue\n0\n";

#[test]
fn actual_native_hash_tables_deque_and_typed_iterator() {
    let fixture = Fixture::new(PROGRAM);
    assert_eq!(output(fixture.astra(&["run", "main.mika"])), EXPECTED);
    assert_eq!(
        output(fixture.astra(&["run", "--owned", "main.mika"])),
        EXPECTED
    );
    output(fixture.astra(&["build", "main.mika", "-o", "collections.ast"]));
    assert_eq!(output(fixture.astra(&["run", "collections.ast"])), EXPECTED);
    output(fixture.astra(&[
        "native",
        "main.mika",
        "--target",
        "linux-x86_64",
        "-o",
        "collections-elf",
    ]));
    output(fixture.astra(&[
        "native",
        "main.mika",
        "--target",
        "windows-x86_64",
        "-o",
        "collections-pe.exe",
    ]));
    assert!(fs::read(fixture.0.join("collections-elf"))
        .unwrap()
        .starts_with(b"\x7fELF"));
    assert!(fs::read(fixture.0.join("collections-pe.exe"))
        .unwrap()
        .starts_with(b"MZ"));
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(output(fixture.run("collections-elf")), EXPECTED);
    #[cfg(all(windows, target_arch = "x86_64"))]
    assert_eq!(output(fixture.run("collections-pe.exe")), EXPECTED);
}

#[test]
fn borrowed_tuple_signatures_preserve_row_type_and_exclusivity() {
    let good = Fixture::new(
        r#"
func int read(rows: &Vec<(int,bool)>) { return rows[0].0 }
func void append(rows: &mut Vec<(int,bool)>) { rows.push((9,false)) }
func void forward(rows: &mut Vec<(int,bool)>) { append(rows) }
func main() {
 mut rows:Vec<(int,bool)> = [(7,true)]
 forward(&mut rows)
 println(read(&rows))
 println(rows[1].0)
}
"#,
    );
    output(good.astra(&[
        "native",
        "main.mika",
        "--target",
        "windows-x86_64",
        "-o",
        "borrow.exe",
    ]));
    #[cfg(all(windows, target_arch = "x86_64"))]
    assert_eq!(output(good.run("borrow.exe")), "7\n9\n");
    for source in [
        r#"func int read(rows: &Vec<(int,bool)>) { return rows[0].0 }
func main() { data: Vec<int> = [7,1]; println(read(&data)) }"#,
        r#"func int read(rows: &Vec<(int,bool)>) { return rows[0].0 }
func main() { data: Vec<(bool,int)> = [(true,1)]; println(read(&data)) }"#,
        r#"func void edit(rows: &Vec<(int,bool)>) { rows.push((9,false)) }
func main() { data: Vec<(int,bool)> = [(7,true)]; edit(&data) }"#,
        r#"func int read(rows: &Vec<int>) { return rows[0] }
func main() { data: Vec<(int,bool)> = [(7,true)]; println(read(&data)) }"#,
        r#"func void change(rows: &mut Vec<(int,bool)>, x:int) { rows.push((x,true)) }
func main() { mut rows: Vec<(int,bool)> = [(1,false)]; change(&mut rows, rows[0].0) }"#,
        r#"import { HashMap, hashmap_int_new, hashmap_int_insert, hashmap_int_len } from @generic_collections
func main() { m: HashMap<int,int> = hashmap_int_new::<int>(0); next = hashmap_int_insert::<int>(m,1,2); println(hashmap_int_len::<int>(&m)) }"#,
    ] {
        let bad = Fixture::new(source);
        let out = bad.astra(&["check", "main.mika", "--native", "--target", "linux-x86_64"]);
        assert!(!out.status.success(), "{source}");
    }
}

#[test]
fn invalid_iterator_lane_is_rejected_without_erasing_type() {
    let text = Fixture::new(
        r#"
import { iterator_new, iterator_remaining } from @generic_collections
func main() {
    values:Vec<string> = ["a", "b"]
    cursor = iterator_new::<string>(&values,"")
    println(iterator_remaining::<string>(&cursor))
}
"#,
    );
    output(text.astra(&["check", "main.mika", "--native", "--target", "linux-x86_64"]));
    let bad = Fixture::new(
        r#"
import { iterator_new } from @generic_collections
func main() {
    values:Vec<string> = ["a"]
    cursor = iterator_new::<string>(&values,1)
}
"#,
    );
    let out = bad.astra(&["check", "main.mika", "--native", "--target", "linux-x86_64"]);
    assert!(!out.status.success(), "{out:?}");
}
