#![cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]

use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
const CAPACITY: usize = 1 << 20;

struct TestDir(PathBuf);
impl TestDir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "astra-native-service-aot-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn build(&self, code: &str, name: &str) -> Output {
        fs::write(self.0.join("main.mika"), code).unwrap();
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args(["native", "main.mika", "-o", name])
            .output()
            .unwrap()
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn build(dir: &TestDir, code: &str, name: &str) -> PathBuf {
    let out = dir.build(code, name);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    dir.0.join(name)
}
fn exact<const N: usize>(input: &mut impl Read) -> [u8; N] {
    let mut b = [0; N];
    input.read_exact(&mut b).unwrap();
    b
}
fn wait(mut child: std::process::Child, deadline: Instant) -> Output {
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("native service guest timed out");
        }
        thread::sleep(Duration::from_millis(5));
    }
    child.wait_with_output().unwrap()
}
fn run_framed(path: &Path) -> (Output, Vec<u8>) {
    let mut child = Command::new(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to_guest = child.stdin.take().unwrap();
    let mut from_guest = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        to_guest.write_all(b"MKSVH002").unwrap();
        assert_eq!(&exact::<8>(&mut from_guest), b"MKSVA002");
        let mut stdout = Vec::new();
        let mut requests = 0;
        loop {
            let mut magic = [0; 8];
            match from_guest.read(&mut magic[..1]).unwrap() {
                0 => break,
                1 => from_guest.read_exact(&mut magic[1..]).unwrap(),
                _ => unreachable!(),
            }
            match &magic {
                b"MKSVP002" => {
                    let len = u64::from_le_bytes(exact::<8>(&mut from_guest));
                    assert!(len < 1000);
                    let mut bytes = vec![0; len as usize];
                    from_guest.read_exact(&mut bytes).unwrap();
                    stdout.extend(bytes);
                }
                b"MKSVC002" => {
                    assert_eq!(i64::from_le_bytes(exact::<8>(&mut from_guest)), 500);
                    for arg in [-1, 7, 2000000000, -9] {
                        assert_eq!(i64::from_le_bytes(exact::<8>(&mut from_guest)), arg);
                    }
                    let mut bank = vec![0; CAPACITY];
                    from_guest.read_exact(&mut bank).unwrap();
                    assert_eq!(bank[CAPACITY - 1], 55);
                    assert_eq!(bank[0], 0);
                    bank[CAPACITY - 1] = 99;
                    bank[..3].copy_from_slice(b"raw");
                    to_guest.write_all(b"MKSVR002").unwrap();
                    to_guest.write_all(&123i64.to_le_bytes()).unwrap();
                    for word in [0, CAPACITY as u64, CAPACITY as u64] {
                        to_guest.write_all(&word.to_le_bytes()).unwrap();
                    }
                    to_guest.write_all(&bank).unwrap();
                    requests += 1;
                }
                _ => panic!("unknown frame {magic:?}"),
            }
        }
        assert_eq!(requests, 1);
        tx.send(stdout).unwrap();
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    let stdout = match rx.recv_timeout(Duration::from_secs(20)) {
        Ok(s) => s,
        Err(e) => {
            let _ = child.kill();
            panic!("native service frame driver failed: {e}");
        }
    };
    (wait(child, deadline), stdout)
}

#[test]
fn generated_machine_code_uses_real_pipe_bank_and_preserves_output_exit() {
    let dir = TestDir::new();
    let path = build(
        &dir,
        r#"
func main() {
    println("before")
    eprintln("stderr")
    native_byte_set(1048575,55)
    result = native_service(500,-1,7,2000000000,-9)
    println(result)
    println(native_byte_get(1048575))
    native_write(0,3)
    println("after")
    native_exit(37)
}

"#,
        "guest.exe",
    );
    let (out, stdout) = run_framed(&path);
    assert_eq!(out.status.code(), Some(37));
    assert_eq!(
        String::from_utf8_lossy(&stdout).replace("\r\n", "\n"),
        "before\n123\n99\nrawafter\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n"),
        "stderr\n"
    );

    // Without a broker, the emitted machine code diagnoses the missing
    // service protocol before it executes main or emits user output.
    let out = Command::new(&path).stdin(Stdio::null()).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("astra native-services"));
}

#[test]
fn resident_stdin_distinguishes_idle_partial_reads_and_eof() {
    let dir = TestDir::new();
    fs::write(
        dir.0.join("main.mika"),
        r#"
import { Buffer } from @buffer
import { stdin_pending, stdin_read_into } from @io
import { system_sleep_ms } from @system
func int ready() {
    mut n = stdin_pending()
    while n == 0 { system_sleep_ms(5); n = stdin_pending() }
    return n
}
func main() {
    b = Buffer::alloc(2)
    println(stdin_pending())
    println(ready())
    println(stdin_read_into(b))
    println(b.get(0))
    println(b.get(1))
    println(ready())
    println(stdin_read_into(b))
    println(b.get(0))
    println(stdin_pending())
    println(ready())
    println(stdin_read_into(b))
    println(b.get(0))
    println(b.get(1))
    println(stdin_pending())
    println(ready())
    println(stdin_read_into(b))
    b.free()
}
"#,
    )
    .unwrap();
    #[allow(unused_mut)]
    let mut modes: Vec<&[&str]> = vec![
        &["run"],
        &["run", "--owned"],
        &["native-services", "--timeout-seconds", "0"],
    ];
    #[cfg(feature = "jit")]
    modes.push(&["jit"]);
    for mode in modes {
        let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&dir.0)
            .args(mode)
            .arg("main.mika")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut lines = Vec::new();
        let read_lines = |child: &mut std::process::Child, lines: &mut Vec<String>, count| {
            for _ in 0..count {
                match rx.recv_timeout(Duration::from_secs(10)) {
                    Ok(Ok(line)) => lines.push(line),
                    other => {
                        let _ = child.kill();
                        let status = child.wait();
                        let mut err = String::new();
                        if let Some(stderr) = child.stderr.as_mut() {
                            let _ = stderr.read_to_string(&mut err);
                        }
                        panic!("{mode:?}: resident pipe failed, {other:?}, {lines:?}, {status:?}: {err}");
                    }
                }
            }
        };
        read_lines(&mut child, &mut lines, 1);
        input.write_all(b"abc").unwrap();
        read_lines(&mut child, &mut lines, 8);
        input.write_all(b"de").unwrap();
        read_lines(&mut child, &mut lines, 5);
        drop(input);
        read_lines(&mut child, &mut lines, 2);
        let out = wait(child, Instant::now() + Duration::from_secs(10));
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            lines,
            [
                "0", "3", "2", "97", "98", "1", "1", "99", "0", "2", "2", "100", "101", "0", "1",
                "0"
            ],
            "{mode:?}"
        );
    }
}

#[test]
fn malformed_live_extent_reply_is_rejected_before_guest_write() {
    let dir = TestDir::new();
    let path = build(
        &dir,
        "func main() { println(native_service(230,0,0,0,0)) }",
        "guest.exe",
    );
    let bank_end = 1u64 << 25;
    for [offset, following, next] in [
        [0, 0, 0],
        [0, 0, bank_end + 1],
        [bank_end + 1, 0, CAPACITY as u64],
        [bank_end - 1, 2, CAPACITY as u64],
        [u64::MAX, 1, CAPACITY as u64],
        [1, u64::MAX, CAPACITY as u64],
    ] {
        let mut child = Command::new(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::sync_channel(1);
        thread::spawn(move || {
            input.write_all(b"MKSVH002").unwrap();
            assert_eq!(&exact::<8>(&mut output), b"MKSVA002");
            assert_eq!(&exact::<8>(&mut output), b"MKSVC002");
            assert_eq!(i64::from_le_bytes(exact::<8>(&mut output)), 230);
            assert_eq!(exact::<32>(&mut output), [0; 32]);
            let mut response = b"MKSVR002".to_vec();
            for word in [7, offset, following, next] {
                response.extend(word.to_le_bytes());
            }
            response.extend(b"xx");
            input.write_all(&response).unwrap();
            drop(input);
            let mut rest = Vec::new();
            output.read_to_end(&mut rest).unwrap();
            tx.send(rest).unwrap();
        });
        let rest = rx
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|error| {
                let _ = child.kill();
                panic!("malformed reply driver failed: {error}");
            });
        let out = wait(child, Instant::now() + Duration::from_secs(10));
        assert_eq!(
            out.status.code(),
            Some(2),
            "{offset} {following} {next}: {out:?}"
        );
        assert!(rest.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("native service protocol unavailable")
        );
    }
}

#[test]
fn standalone_program_unchanged_and_conflicting_raw_stdin_rejected() {
    let dir = TestDir::new();
    let path = build(&dir, "func main(){ println(42) }", "plain.exe");
    let out = Command::new(path).output().unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "42\n"
    );
    for code in [
        "func main(){ native_read(0,1); native_service(500,0,0,0,0) }",
        "func main(){ native_service(500,0,0,0,0); native_read(0,1) }",
    ] {
        let out = dir.build(code, "invalid.exe");
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("reserves stdin/stdout"));
    }
}

#[test]
fn companion_executes_output_only_path_and_enforces_deadline() {
    let dir = TestDir::new();
    // Standalone source cannot forge compiler authority by embedding protocol
    // magic in output literals. The companion requires actual service codegen.
    fs::write(
        dir.0.join("main.mika"),
        "func main(){ print(\"MKSVH001MKSVA001MKSVC001\") }",
    )
    .unwrap();
    let counterfeit = Command::new(env!("CARGO_BIN_EXE_astra"))
        .current_dir(&dir.0)
        .args(["native-services", "main.mika"])
        .output()
        .unwrap();
    assert!(!counterfeit.status.success());
    assert!(counterfeit.stdout.is_empty());
    assert!(String::from_utf8_lossy(&counterfeit.stderr)
        .contains("does not use the native service gateway"));

    fs::write(
        dir.0.join("main.mika"),
        r#"
func int unused_gateway() { return native_service(500,0,0,0,0) }
func main() { println("without requests"); eprintln("stderr intact"); native_exit(17) }
"#,
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_astra"))
        .current_dir(&dir.0)
        .args(["native-services", "main.mika", "--timeout-seconds", "10"])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(17),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "without requests\n"
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n"),
        "stderr intact\n"
    );
    fs::write(
        dir.0.join("main.mika"),
        r#"
func int unused_gateway() { return native_service(500,0,0,0,0) }
func main() { println("starting"); while true {} }
"#,
    )
    .unwrap();
    let started = Instant::now();
    let out = Command::new(env!("CARGO_BIN_EXE_astra"))
        .current_dir(&dir.0)
        .args(["native-services", "main.mika", "--timeout-seconds", "1"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("timed out"),
        "{:?}",
        out
    );
}
