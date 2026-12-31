//! Integration coverage for child ownership and recursive heap accounting.
#![forbid(unsafe_code)]

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const COMMON: &str = include_str!("../../../tests/fixtures/nested_owned_vectors.mika");
const EXPECTED: &[u8] = b"2\n3\n8\n6\ntrue\n9\n0\ntrue\n";

struct Program(PathBuf);

impl Program {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let dir = std::env::temp_dir().join(format!(
                "astra-nested-owners-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&dir) {
                Ok(()) => {
                    fs::write(dir.join("main.mika"), source).unwrap();
                    fs::write(dir.join("mikasa.toml"), "[project]\nentry = 'main.mika'\n").unwrap();
                    return Self(dir);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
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

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    fn native(&self) -> Output {
        ok(self.astra(&["build", "--native", "--target", "linux-x86_64", "-o", "app"]));
        let exe = self.0.join("app");
        assert!(fs::read(&exe).unwrap().starts_with(b"\x7fELF"));
        self.command(exe).output().unwrap()
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ok(out: Output) -> Vec<u8> {
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    out.stdout
}

fn rejected(out: Output, meanings: &[&str]) {
    let diagnostic = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success()
            && out.stdout.is_empty()
            && meanings.iter().any(|reason| diagnostic.contains(reason)),
        "expected {meanings:?}, got {out:?}"
    );
}

fn positive(source: &str, expected: &[u8]) {
    let program = Program::new(source);
    assert_eq!(ok(program.astra(&["run", "--owned"])), expected);
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(ok(program.native()), expected);
    #[cfg(all(feature = "jit", target_os = "linux", target_arch = "x86_64"))]
    assert_eq!(ok(program.astra(&["jit"])), expected);
}

#[test]
fn nested_owners_move_between_indices_calls_and_pop_without_aliasing() {
    positive(COMMON, EXPECTED);
    positive(
        r#"
func int length(v: Vec<Vec<int>>) { return v[0].len() + v[1][0] }
func main() { println(length([[], [42, 43]])) }
"#,
        b"42\n",
    );
}

#[test]
fn nested_child_escape_wrong_type_and_use_after_move_are_rejected() {
    for (body, meaning) in [
        (
            "child: Vec<int> = [1]; grid.push(child); println(child[0])",
            &["moved", "dropped"][..],
        ),
        (
            "child: Vec<int> = [1]; grid.push(child); grid.push(child)",
            &["moved", "dropped"],
        ),
        (
            "child: Vec<int> = [1]; loan = &child; grid.push(child); println(loan[0])",
            &["borrowed", "loan", "moved or dropped"],
        ),
        (
            "child: Vec<int> = [1]; loan = &child; grid.push(*loan)",
            &["borrow", "loan", "owner"],
        ),
        (
            "flags: Vec<bool> = [true]; grid.push(flags)",
            &["element type", "different", "Vec<int>"],
        ),
        (
            "child: Vec<int> = [1]; grid.push(child); loan = &grid[0]; drop(grid); println(loan[0])",
            &["borrow", "loan", "cannot be copied"],
        ),
    ] {
        let source = format!("func main() {{\n mut grid: Vec<Vec<int>> = Vec::new(); {body}\n}}");
        let program = Program::new(&source);
        rejected(program.astra(&["run", "--owned"]), meaning);
        rejected(
            program.astra(&["check", "--native", "--target", "linux-x86_64"]),
            meaning,
        );
    }
    // Native code reads a child as a copy of its own.
    let program = Program::new(
        "func main() {\n mut grid: Vec<Vec<int>> = Vec::new(); child: Vec<int> = [1]; grid.push(child); escaped = grid[0]; println(escaped[0])\n}",
    );
    rejected(
        program.astra(&["run", "--owned"]),
        &["escape", "cannot be copied", "child"],
    );
    ok(program.astra(&["check", "--native", "--target", "linux-x86_64"]));
}

#[test]
fn nested_cleanup_releases_children_on_scope_exit_clear_truncate_and_replace() {
    // Each nonempty child initially reserves a 4 KiB arena page. 17,000
    // leaked children on any one path would exceed the 64 MiB heap budget.
    positive(
        r#"
func main() {
    for step in 0..17000 {
        mut ephemeral: Vec<Vec<int>> = Vec::new()
        child: Vec<int> = [step]
        ephemeral.push(child)
        if step < 16999 { continue }
        println(ephemeral[0][0])
    }

    mut reusable: Vec<Vec<int>> = Vec::new()
    for step in 0..17000 {
        child: Vec<int> = [step]
        reusable.push(child)
        reusable.clear()
    }
    println(reusable.len())

    for step in 0..17000 {
        child: Vec<int> = [step]
        reusable.push(child)
        reusable.truncate(0)
    }
    println(reusable.len())

    first: Vec<int> = [0]
    reusable.push(first)
    for step in 0..17000 {
        child: Vec<int> = [step]
        reusable[0] = child
    }
    println(reusable[0][0])
}
"#,
        b"16999\n0\n0\n16999\n",
    );
}

#[test]
fn transfer_of_large_outer_owner_does_not_deep_copy_and_heap_budget_is_aggregate() {
    // 110,000 individually allocated children fit, but copying all their
    // 4 KiB pages during a function transfer would exceed the arena budget.
    positive(
        r#"
func Vec<Vec<int>> handoff(rows: Vec<Vec<int>>) { return rows }
func main() {
    mut rows: Vec<Vec<int>> = Vec::new()
    for i in 0..110000 {
        child: Vec<int> = [i]
        rows.push(child)
    }
    mut owned = handoff(rows)
    println(owned.len())
    last = owned.pop().unwrap()
    println(last[0])
    drop(owned)
}
"#,
        b"110000\n109999\n",
    );

    let excessive = Program::new(
        r#"
func main() {
    mut rows: Vec<Vec<int>> = Vec::new()
    for i in 0..196609 {
        child: Vec<int> = [i]
        rows.push(child)
    }
    println(rows.len())
}
"#,
    );
    let expected = &["vector allocation limit exceeded"];
    rejected(excessive.astra(&["run", "--owned"]), expected);
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    rejected(excessive.native(), expected);
    #[cfg(all(feature = "jit", target_os = "linux", target_arch = "x86_64"))]
    rejected(excessive.astra(&["jit"]), expected);
}
