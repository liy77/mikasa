use std::{
    fs,
    path::PathBuf,
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-kv-{}-{}",
                std::process::id(),
                COUNT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }

    fn write(&self, file: &str, text: &str) {
        fs::write(self.0.join(file), text).unwrap();
    }

    fn cmd(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_astra"));
        cmd.current_dir(&self.0)
            .env("PATH", self.0.join("unusable-path"))
            .args(args);
        cmd
    }

    fn run(&self, file: &str) -> String {
        text(self.cmd(&["run", file]).output().unwrap())
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn persistent_batch_delete_and_compare_exchange_work_without_toolchain() {
    let f = Fixture::new();
    f.write("write.mika", r#"
import { put_many, put } from @kv
func main() {
    println(put_many("store.kv", [("user", "old"), ("place", "São Paulo"), ("user", "ação")]).is_ok())
    println(put("store.kv", "version", "1").unwrap().is_none())
}
"#);
    f.write(
        "read.mika",
        r#"
import { get, delete, compare_exchange } from @kv
func main() {
    println(get("store.kv", "user").unwrap().unwrap())
    println(get("store.kv", "place").unwrap().unwrap())
    println(compare_exchange("store.kv", "version", "0", "2").unwrap())
    println(compare_exchange("store.kv", "version", "1", "2").unwrap())
    println(delete("store.kv", "version").unwrap().unwrap())
    println(get("store.kv", "version").unwrap().is_none())
}
"#,
    );
    assert_eq!(f.run("write.mika"), "true\ntrue\n");
    assert_eq!(
        f.run("read.mika"),
        "ação\nSão Paulo\nfalse\ntrue\n2\ntrue\n"
    );
    text(
        f.cmd(&["build", "write.mika", "-o", "write.ast"])
            .output()
            .unwrap(),
    );
    fs::remove_file(f.0.join("write.mika")).unwrap();
    assert_eq!(f.run("write.ast"), "true\ntrue\n");
}

#[test]
fn invalid_batch_corruption_and_orphaned_temp_snapshot() {
    let f = Fixture::new();
    f.write(
        "init.mika",
        r#"
import { put } from @kv
func main() { put("store.kv", "k", "stable").unwrap() }
"#,
    );
    f.write(
        "read.mika",
        r#"
import { get, put, put_many } from @kv
func main() {
    println(put_many("store.kv", [("k", "bad"), ("", "invalid")]).is_err())
    println(get("store.kv", "k").unwrap().unwrap())
}
"#,
    );
    f.run("init.mika");
    // Simulate a crash after starting a staged file but before rename.
    f.write("store.kv.mikasa-kv.tmp.123.0", "incomplete bytes");
    assert_eq!(f.run("read.mika"), "true\nstable\n");

    let db = f.0.join("store.kv");
    let mut damaged = fs::read(&db).unwrap();
    damaged[12] ^= 1;
    fs::write(&db, &damaged).unwrap();
    f.write(
        "corrupt.mika",
        r#"
import { get, put } from @kv
func main() {
    println(get("store.kv", "k").is_err())
    println(put("store.kv", "k", "new").is_err())
}
"#,
    );
    assert_eq!(f.run("corrupt.mika"), "true\ntrue\n");
    assert_eq!(fs::read(db).unwrap(), damaged);
}

#[test]
fn concurrent_processes_do_not_lose_updates_or_both_win_compare_exchange() {
    let f = Fixture::new();
    f.write(
        "init.mika",
        r#"
import { put } from @kv
func main() { put("store.kv", "winner", "pending").unwrap() }
"#,
    );
    f.run("init.mika");
    let mut jobs = Vec::new();
    for i in 0..12 {
        let file = format!("worker-{i}.mika");
        f.write(
            &file,
            &format!(
                r#"
import {{ put, compare_exchange }} from @kv
func main() {{
    put("store.kv", "k{i}", "v{i}").unwrap()
    println(compare_exchange("store.kv", "winner", "pending", "winner{i}").unwrap())
}}
"#
            ),
        );
        jobs.push(
            f.cmd(&["run", &file])
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
    }
    let outcomes: Vec<_> = jobs
        .into_iter()
        .map(|c| text(c.wait_with_output().unwrap()))
        .collect();
    assert_eq!(outcomes.iter().filter(|out| *out == "true\n").count(), 1);
    let body: String = (0..12)
        .map(|i| format!("println(get(\"store.kv\", \"k{i}\").unwrap().unwrap())\n"))
        .collect();
    f.write(
        "read.mika",
        &format!("import {{ get }} from @kv\nfunc main() {{\n{body}}}"),
    );
    assert_eq!(
        f.run("read.mika"),
        (0..12).map(|i| format!("v{i}\n")).collect::<String>()
    );
}

#[test]
fn requires_fs_and_test_mode_does_not_touch_disk() {
    let f = Fixture::new();
    f.write(
        "main.mika",
        r#"
import { put } from @kv
#[needs()]
func main() { put("store.kv", "k", "v") }
"#,
    );
    let denied = f.cmd(&["run", "main.mika"]).output().unwrap();
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("fs"));
    f.write(
        "main.mika",
        r#"
import { put } from @kv
#[needs(fs)]
func main() { put("store.kv", "k", "v") }
"#,
    );
    let scoped = f.cmd(&["test", "main.mika"]).output().unwrap();
    assert!(!scoped.status.success());
    assert!(String::from_utf8_lossy(&scoped.stderr).contains("not available with test services"));
    assert!(!f.0.join("store.kv").exists());
    assert!(!f.0.join("store.kv.mikasa-kv.lock").exists());
    f.run("main.mika");
    assert!(f.0.join("store.kv").is_file());
}

#[cfg(unix)]
#[test]
fn does_not_follow_database_or_lock_symlinks() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    f.write("unrelated", "must remain unchanged");
    f.write(
        "main.mika",
        r#"
import { put } from @kv
func main() {
    println(put("symlinked-db.kv", "k", "v").is_err())
    println(put("symlinked-lock.kv", "k", "v").is_err())
}
"#,
    );
    symlink(f.0.join("unrelated"), f.0.join("symlinked-db.kv")).unwrap();
    symlink(
        f.0.join("unrelated"),
        f.0.join("symlinked-lock.kv.mikasa-kv.lock"),
    )
    .unwrap();
    assert_eq!(f.run("main.mika"), "true\ntrue\n");
    assert_eq!(
        fs::read(f.0.join("unrelated")).unwrap(),
        b"must remain unchanged"
    );
    assert!(!f.0.join("symlinked-lock.kv").exists());
}
