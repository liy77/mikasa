#![cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]

use std::{
    fs,
    io::{Read, Write},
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
        to_guest.write_all(b"MKSVH001").unwrap();
        assert_eq!(&exact::<8>(&mut from_guest), b"MKSVA001");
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
                b"MKSVP001" => {
                    let len = u64::from_le_bytes(exact::<8>(&mut from_guest));
                    assert!(len < 1000);
                    let mut bytes = vec![0; len as usize];
                    from_guest.read_exact(&mut bytes).unwrap();
                    stdout.extend(bytes);
                }
                b"MKSVC001" => {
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
                    to_guest.write_all(b"MKSVR001").unwrap();
                    to_guest.write_all(&123i64.to_le_bytes()).unwrap();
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
