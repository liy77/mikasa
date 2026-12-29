//! CLI coverage of deterministic fixtures and native watch validation.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-developer-tools-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
    fn put(&self, name: &str, text: &str) {
        fs::write(self.0.join(name), text).unwrap();
    }
    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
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

#[test]
fn test_fixtures_and_clock_are_reproducible_and_writes_stay_virtual() {
    let f = Fixture::new();
    f.put("fixture.txt", "seed");
    f.put("result.txt", "host untouched");
    f.put(
        "main.mika",
        r#"
import { read, write } from @fs
import { now_ms, sleep_ms } from @time

#[needs(fs, time, io)]
func main() {
    println(read("input.txt"))
    println(now_ms())
    sleep_ms(30)
    write("result.txt", "virtual only")
    println(read("result.txt"))
    println(now_ms())
}
"#,
    );
    let args = [
        "test",
        "main.mika",
        "--time-ms",
        "-5",
        "--file",
        "input.txt=fixture.txt",
    ];
    for _ in 0..2 {
        let out = f.cli(&args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "seed\n-5\nvirtual only\n25\n"
        );
    }
    assert_eq!(
        fs::read_to_string(f.0.join("result.txt")).unwrap(),
        "host untouched"
    );
    assert!(!f.0.join("input.txt").exists());
}

#[test]
fn test_refuses_foreign_code_or_bad_fixture() {
    let f = Fixture::new();
    f.put(
        "main.mika",
        "import { bridge } from ext\nfunc main() { println(bridge()) }\n",
    );
    f.put("ext.rs", "pub fn bridge() -> i64 { 42 }");
    let out = f.cli(&["test", "main.mika"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Rust, Cargo, and embedded Wasm"));
    let out = f.cli(&["test", "main.mika", "--file", "malformed"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("VIRTUAL_PATH=HOST_SOURCE"));
}

#[test]
fn watch_once_checks_native_without_emitting_an_artifact() {
    let f = Fixture::new();
    f.put("main.mika", "func main() { println(comptime(6 * 7)) }\n");
    let args = ["watch", "main.mika", "--once", "--target", "linux-x86_64"];
    let out = f.cli(&args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!f.0.join("main.native").exists());
    f.put("main.mika", "func int wrong() { return false }\n");
    let out = f.cli(&args);
    assert!(!out.status.success());
}

#[test]
fn watch_process_rechecks_a_changed_import_and_reuses_other_proofs() {
    use std::{
        io::{BufRead, BufReader},
        process::{Child, Stdio},
        sync::mpsc,
        time::{Duration, Instant},
    };

    struct Running(Child);
    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let f = Fixture::new();
    f.put("dep.mika", "pub func int edited() { return 1 }\n");
    f.put(
        "main.mika",
        "import { edited } from dep\nfunc int other() { return 5 }\nfunc main() { println(edited() + other()) }\n",
    );
    let mut process = Running(
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&f.0)
            .args([
                "watch",
                "main.mika",
                "--interval-ms",
                "25",
                "--target",
                "linux-x86_64",
            ])
            .stdout(Stdio::piped())
            .env("PATH", f.0.join("no-tools"))
            .spawn()
            .unwrap(),
    );
    let stdout = process.0.stdout.take().unwrap();
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if send.send(line).is_err() {
                break;
            }
        }
    });
    let wait_for = |needle: &str| {
        let stop = Instant::now() + Duration::from_secs(5);
        loop {
            let line = receive
                .recv_timeout(stop.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|e| panic!("missing watch report {needle:?}: {e}"));
            if line.contains(needle) {
                break;
            }
        }
    };
    wait_for("0 function proofs reused, 3 checked");
    f.put("dep.mika", "pub func int edited() { return 2 }\n");
    wait_for("2 function proofs reused, 1 checked");
    assert!(!f.0.join("main.native").exists());
}
