//! The checked heap stores each scalar pair as one row on all native backends.
#![forbid(unsafe_code)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const PROGRAM: &str = include_str!("../../../examples/mikasa/tuple-vec.mika");

const EXPECTED: &[u8] =
    b"10\ntrue\n20\nfalse\n30\ntrue\n30\ntrue\n20\n2\n7\nfalse\n-9223372036854775808\ntrue\n";

struct Program(PathBuf);

impl Program {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "astra-tuple-vector-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => {
                    fs::write(dir.join("main.mika"), source).unwrap();
                    fs::write(dir.join("mikasa.toml"), "").unwrap();
                    return Self(dir);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("{e}"),
            }
        }
    }

    fn command(&self, executable: impl AsRef<Path>) -> Command {
        let mut cmd = Command::new(executable.as_ref());
        cmd.current_dir(&self.0)
            .env("PATH", "")
            .env_remove("RUSTC")
            .env_remove("CARGO");
        cmd
    }

    fn astra(&self, args: &[&str]) -> Output {
        self.command(env!("CARGO_BIN_EXE_astra"))
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ok(out: Output) -> Vec<u8> {
    assert!(out.status.success(), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    out.stdout
}

fn rejected(out: Output, reason: &str) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && stderr.contains(reason), "{stderr}");
}

#[test]
fn local_tuple_vectors_match_checked_vm_and_native() {
    let fixture = Program::new(PROGRAM);
    assert_eq!(ok(fixture.astra(&["run", "--owned"])), EXPECTED);
    ok(fixture.astra(&["native", "--target", "linux-x86_64", "-o", "elf"]));
    assert!(fs::read(fixture.0.join("elf"))
        .unwrap()
        .starts_with(b"\x7fELF"));
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(
        ok(fixture.command(fixture.0.join("elf")).output().unwrap()),
        EXPECTED
    );
    #[cfg(all(feature = "jit", target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(ok(fixture.astra(&["jit"])), EXPECTED);
}

#[test]
fn invalid_tuple_types_owners_and_indices_are_rejected() {
    for (body, reason) in [
        ("rows: Vec<(int,bool)> = [(0, true)]; leak: Vec<int> = rows", "row type"),
        ("rows: Vec<(int,bool)> = [(0, true)]; println(rows[0].2)", "only fields"),
        ("mut rows: Vec<(int,bool)> = [(0, true)]; next = rows; println(rows.len())", "moved"),
        ("mut rows: Vec<(int,bool)> = [(0, true)]; read = &rows; rows.push((1, true)); println(read[0].0)", "borrowed"),
        ("mut rows: Vec<(int,bool)> = [(0, true)]; rows.push(({ rows.pop(); 1 }, true))", "operands"),
        ("rows: Vec<(int,bool)> = [(0, 1)]", "condition requires Bool"),
    ] {
        let fixture = Program::new(&format!("func main() {{\n{body}\n}}"));
        rejected(fixture.astra(&["check", "--native", "--target", "linux-x86_64"]), reason);
    }
    // Native code prints a whole row.
    let row =
        Program::new("func main() {\nrows: Vec<(int,bool)> = [(0, true)]; println(rows[0])\n}");
    ok(row.astra(&["check", "--native", "--target", "linux-x86_64"]));

    let out_of_range = Program::new("func main() {\n rows: Vec<(int,bool)> = [(0, true)]\n println(rows[9223372036854775807].1)\n}");
    rejected(
        out_of_range.astra(&["run", "--owned"]),
        "vector index out of bounds",
    );

    for (source, machine_reason, vm_reason) in [
        (
            "func main() {\n rows: Vec<(int,bool)> = [(0, 1)]\n}",
            "condition requires Bool",
            "condition is not bool",
        ),
        (
            "func main() {\n rows: Vec<(int,bool)> = [(true, false)]\n}",
            "requires Int",
            "vector element has the wrong type",
        ),
        (
            "func bool returns_int() { return 1; }\nfunc main() {\n rows: Vec<(int,bool)> = [(0, returns_int())]\n}",
            "return value requires Bool",
            "declared to return `bool` but returned a `int`",
        ),
        (
            "func int returns_bool() { return true; }\nfunc main() {\n rows: Vec<(int,bool)> = [(returns_bool(), false)]\n}",
            "return value requires Int",
            "declared to return `int` but returned a `bool`",
        ),
    ] {
        let fixture = Program::new(source);
        rejected(
            fixture.astra(&["check", "--native", "--target", "linux-x86_64"]),
            machine_reason,
        );
        rejected(fixture.astra(&["run", "--owned"]), vm_reason);
    }
}

#[test]
fn by_value_functions_keep_the_exact_tuple_shape() {
    let fixture = Program::new(include_str!(
        "../../../examples/mikasa/tuple-vec-functions.mika"
    ));
    let expected = b"2\n17\ntrue\n42\nfalse\n70\n";
    assert_eq!(ok(fixture.astra(&["run", "--owned"])), expected);
    ok(fixture.astra(&["native", "--target", "linux-x86_64", "-o", "elf"]));
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(
        ok(fixture.command(fixture.0.join("elf")).output().unwrap()),
        expected
    );
    #[cfg(all(feature = "jit", target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(ok(fixture.astra(&["jit"])), expected);

    const TAKE: &str = "func consume(rows: Vec<(int,bool)>) { println(rows[0].0); }";
    for (functions, body, reason) in [
        (TAKE, "v: Vec<int> = [42]; consume(v)", "initialize a tuple vector"),
        (TAKE, "v: Vec<(bool,int)> = [(true,42)]; consume(v)", "same row type"),
        (TAKE, "v: Vec<(int,bool)> = [(42,true)]; loan = &v; consume(loan)", "needs an owner"),
        (TAKE, "v: Vec<(int,bool)> = [(42,true)]; consume(v); println(v[0].0)", "moved"),
        ("func steal(rows: Vec<int>) {}", "v: Vec<(int,bool)> = [(42,true)]; steal(v)", "cannot escape"),
        ("func Vec<(int,bool)> bad() { return [(42,true)]; }", "v: Vec<int> = bad()", "row type"),
        ("func Vec<(int,bool)> bad() { v: Vec<int> = [42]; return v; }", "()", "initialize a tuple vector"),
        ("func Vec<(int,bool)> make() { return [(42,true)]; }\nfunc Vec<int> bad() { return make(); }", "()", "cannot escape"),
    ] {
        let bad = Program::new(&format!("{functions}\nfunc main() {{\n{body}\n}}"));
        rejected(bad.astra(&["check", "--native", "--target", "linux-x86_64"]), reason);
        rejected(bad.astra(&["run", "--owned"]), reason);
    }
}

#[test]
fn replace_tuple_owner_with_a_call_consuming_its_previous_value() {
    const TYPES: &str = r#"
type Entry<T> = (T, bool);
type Table<T> = Vec<Entry<T>>;

func Table<int> move_table(items: Table<int>, n: int) {
    mut data = items
    data.push((n, true))
    return data
}
"#;
    let source = format!(
        "{TYPES}{}",
        r#"
func main() {
    mut data: Table<int> = [(40, false)]
    target = data[0].0 + 2
    data = move_table(data, target)
    println(data[1].0)
    println(data[1].1)
}
"#
    );
    let fixture = Program::new(&source);
    let expected = b"42\ntrue\n";
    assert_eq!(ok(fixture.astra(&["run", "--owned"])), expected);
    ok(fixture.astra(&["native", "--target", "linux-x86_64", "-o", "elf"]));
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(
        ok(fixture.command(fixture.0.join("elf")).output().unwrap()),
        expected
    );
    #[cfg(all(feature = "jit", target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(ok(fixture.astra(&["jit"])), expected);

    for (body, reason) in [
        ("data = move_table(data, data[0].0)", "moved"),
        (
            "alias = &data; data = move_table(data, 42); println(alias.len())",
            "borrowed",
        ),
        (
            "data[0] = ({ data = move_table(data, 42); 7 }, true)",
            "while evaluating its operands",
        ),
        (
            "data.push(({ data = move_table(data, 42); 7 }, true))",
            "while evaluating its operands",
        ),
    ] {
        let source =
            format!("{TYPES}\nfunc main() {{\n mut data: Table<int> = [(40, false)]; {body}\n}}");
        let fixture = Program::new(&source);
        rejected(fixture.astra(&["run", "--owned"]), reason);
        rejected(
            fixture.astra(&["check", "--native", "--target", "linux-x86_64"]),
            reason,
        );
    }
}
