#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

struct Project(PathBuf);

impl Project {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astra-services-parity-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn run(&self, mode: &[&str], source: &str, id: usize) -> Output {
        let case = self.0.join(id.to_string());
        fs::create_dir(&case).unwrap();
        fs::write(case.join("main.mika"), source).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_astra"));
        cmd.current_dir(&case).args(mode).arg("main.mika");
        let output = run_bounded(&mut cmd, &case);
        assert!(
            !case.join("parity.bin").exists(),
            "fixture leaked file in mode {mode:?}"
        );
        output
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Capture to files instead of pipes: verbose compiler diagnostics cannot deadlock
// a child on a full pipe while the harness is polling its deadline.
fn run_bounded(cmd: &mut Command, cwd: &Path) -> Output {
    let out = cwd.join("stdout");
    let err = cwd.join("stderr");
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(File::create(&out).unwrap())
        .stderr(File::create(&err).unwrap())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Output {
                status,
                stdout: fs::read(out).unwrap(),
                stderr: fs::read(err).unwrap(),
            };
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "command timed out: {cmd:?}; stderr: {}",
                String::from_utf8_lossy(&fs::read(err).unwrap())
            );
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn modes() -> Vec<Vec<&'static str>> {
    #[allow(unused_mut)]
    let mut modes = vec![
        vec!["run"],
        vec!["run", "--owned"],
        vec!["native-services", "--timeout-seconds", "15"],
    ];
    #[cfg(feature = "jit")]
    modes.push(vec!["jit"]);
    modes
}

const PARITY: &str = include_str!("../../../examples/native/service_composition.mika");

#[test]
fn services_produce_identical_output_on_all_backends() {
    let p = Project::new();
    let expected = concat!(
        "buffer\ntrue\ntrue\n",
        "tcp\ntrue\ntrue\ntrue\ntrue\n",
        "udp\ntrue\ntrue\ntrue\ntrue\n",
        "io\ntrue\ntrue\ntrue\ntrue\n",
        "data\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\n",
        "system\ntrue\ntrue\ntrue\ntrue\n",
    );
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, PARITY, id);
        assert!(out.status.success(), "mode {mode:?}: {out:?}");
        let stdout = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
        assert_eq!(
            stdout,
            expected,
            "mode {mode:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn gateway_rejects_unknown_operations_bad_ranges_and_pure_effects() {
    let p = Project::new();
    let cases = [
        ("func main() { println(native_service(999,0,0,0,0)) }","unknown"),
        ("import { sha256 } from native_data\nfunc main() { println(sha256(1048576,1,0,32)) }","bounds"),
        ("import { wall_ms } from native_system\nfunc Pure<int> bad() { return wall_ms() }\nfunc main() { println(bad()) }","Pure"),
    ];
    let mut id = 0;
    for mode in modes() {
        for (source, needle) in cases {
            let out = p.run(&mode, source, id);
            id += 1;
            assert!(
                !out.status.success(),
                "mode {mode:?}, unexpectedly accepted {source}: {out:?}"
            );
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert!(
                stderr.to_lowercase().contains(&needle.to_lowercase()),
                "mode {mode:?} expected diagnostic {needle}, got {stderr}"
            );
        }
    }
}

#[test]
fn host_standard_streams_preserve_output_and_eof() {
    let p = Project::new();
    let src = r#"
import { buffer_write_text } from native_buffer
import { stdin_read, stdout_write, stderr_write, stdout_flush, stderr_flush } from native_io
func main() {
    println(stdin_read(0,8) == 0)
    n = buffer_write_text(0,"host")
    written = stdout_write(0,n)
    err = stderr_write(0,n)
    f1 = stdout_flush()
    f2 = stderr_flush()
    println(written == n && err == n && f1 == 0 && f2 == 0)
}
"#;
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, src, id + 20);
        assert!(out.status.success(), "mode {mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\nhosttrue\n"
        );
        assert_eq!(String::from_utf8(out.stderr).unwrap(), "host");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn direct_subprocess_receives_binary_stdin() {
    let p = Project::new();
    let src = r#"
import { buffer_write_text, buffer_write_i64, buffer_set, buffer_get } from native_buffer
import { process_run_with_input, process_status, process_stdout, process_output_len, io_close } from native_io
func main() {
    n = buffer_write_text(0,"/bin/cat")
    buffer_set(128,0)
    buffer_set(129,255)
    buffer_set(130,65)
    buffer_write_i64(256,128)
    buffer_write_i64(264,3)
    child = process_run_with_input(0,n,256,3000)
    println(child > 0)
    println(process_status(child) == 0)
    println(process_output_len(child,0) == 3)
    println(process_stdout(child,0,512,3) == 3)
    println(buffer_get(512) == 0 && buffer_get(513) == 255 && buffer_get(514) == 65)
    println(io_close(child) == 0)
}
"#;
    for (id, mode) in modes().into_iter().enumerate() {
        let out = p.run(&mode, src, id + 30);
        assert!(out.status.success(), "mode {mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(6)
        );
    }
}
