//! Test the shipping entry point with no external tools on PATH.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-utils-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn put(&self, file: &str, source: &str) {
        fs::write(self.0.join(file), source).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .args(args)
            .output()
            .unwrap()
    }

    fn success(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn source_and_portable_artifact_match_without_source_or_external_tools() {
    let f = Fixture::new();
    fs::create_dir_all(f.0.join("data/sub")).unwrap();
    fs::create_dir_all(f.0.join("data/.hidden")).unwrap();
    f.put("data/sub/b.txt", "abc");
    f.put("data/a.txt", "é");
    f.put("data/.hidden/c.txt", "d");
    f.put("data/sub/.d.txt", "ef");
    f.put("data/other", "");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("..", f.0.join("data/sub/cycle")).unwrap();
        std::os::unix::fs::symlink("a.txt", f.0.join("data/link.txt")).unwrap();
        std::os::unix::fs::symlink("missing", f.0.join("data/broken.txt")).unwrap();
    }
    f.put(
        "main.mika",
        r#"
import { fd, fd_all } from @fd
import { du } from @du
import { grep } from @grep
import { awk } from @awk
import { jq_raw } from @jq
func main() {
    println(fd("data", ".txt").join("|"))
    println(fd_all("data", ".txt").len())
    println(du("data"))
    println(du("data/sub/b.txt"))
    println(awk(grep("ok:42\nno:0", "ok").join("\n"), 2, ":")[0])
    println(jq_raw("[{\"id\":1},{\"id\":2}]", ".[].id").join("|"))
}
"#,
    );
    let first = Path::new("data").join("a.txt");
    let second = Path::new("data").join("sub").join("b.txt");
    let expected = format!(
        "{}|{}\n4\n8\n3\n42\n1|2\n",
        first.display(),
        second.display()
    );
    assert_eq!(f.success(&["run", "main.mika"]), expected);
    f.success(&["build", "main.mika", "-o", "test.ast"]);
    fs::remove_file(f.0.join("main.mika")).unwrap();
    assert_eq!(f.success(&["run", "test.ast"]), expected);

    #[cfg(unix)]
    {
        f.put(
            "link.mika",
            "import { du } from @du\nprintln(du(\"data/sub/cycle/\"))",
        );
        assert_eq!(f.success(&["run", "link.mika"]), "0\n");
    }
}

#[test]
fn local_source_still_wins_over_new_bundled_names() {
    let f = Fixture::new();
    f.put("grep.mika", "pub func int grep() { return 42 }");
    f.put("grep.crs", "pub func int grep() { return 43 }");
    f.put("main.mika", "import { grep } from grep\nprintln(grep())");
    assert_eq!(f.success(&["run", "main.mika"]), "42\n");
    fs::remove_file(f.0.join("grep.mika")).unwrap();
    assert_eq!(f.success(&["run", "main.mika"]), "43\n");
    fs::remove_file(f.0.join("grep.crs")).unwrap();
    let out = f.run(&["run", "main.mika"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("from @grep"));
}

#[test]
fn bad_inputs_fail_loudly() {
    let f = Fixture::new();
    for (program, message) in [
        ("import { nope } from @grep", "does not export"),
        ("import { du } from @du\ndu(\"missing\")", "fs_entry"),
        (
            "import { awk } from @awk\nawk(\"x\", -1, \",\" )",
            "non-negative",
        ),
        (
            "import { awk } from @awk\nawk(\"x\", 1, \"\")",
            "empty separator",
        ),
        (
            "import { jq } from @jq\njq(\"nonsense\", \".\")",
            "invalid json",
        ),
        (
            "import { jq } from @jq\njq(\"[]\", \".[][\")",
            "closing bracket",
        ),
        (
            "import { jq } from @jq\njq(\"0\", \".[]\")",
            "expects an array",
        ),
        (
            "import { jq } from @jq\njq(\"[]\", \".[-1]\")",
            "invalid array index",
        ),
    ] {
        f.put("main.mika", program);
        let out = f.run(&["run", "main.mika"]);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && stderr.contains(message),
            "{program}: {stderr}"
        );
    }
}

#[test]
fn repeated_and_partial_bundled_imports_keep_later_exports() {
    let f = Fixture::new();
    f.put("present.txt", "ok");
    f.put(
        "early.mika",
        "import { jq } from @jq\nimport { trim } from @std",
    );
    f.put(
        "main.mika",
        r#"
import("early.mika")
import { jq } from @jq
import { jq_raw } from @jq
import { exists } from @std
func main() {
    println(trim("  42  "))
    println(jq_raw("{\"n\":69}", ".n")[0])
    println(exists("present.txt"))
}
"#,
    );
    assert_eq!(f.success(&["run", "main.mika"]), "42\n69\ntrue\n");
    f.success(&["build", "main.mika", "-o", "frozen.ast"]);
    fs::remove_file(f.0.join("early.mika")).unwrap();
    fs::remove_file(f.0.join("main.mika")).unwrap();
    assert_eq!(f.success(&["run", "frozen.ast"]), "42\n69\ntrue\n");

    f.put(
        "bad.mika",
        "import { jq } from @jq\nimport { missing_export } from @jq",
    );
    let out = f.run(&["run", "bad.mika"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("does not export `missing_export`"));
}
