//! Windows x64 machine-code tests for the private closed-profile stream gate.
use super::{compile_hosted_stream, compile_owned, Target};
use mikasa_syntax::program::parse_program;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "astra-hosted-pe-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("scratch: {e}"),
            }
        }
    }

    fn image(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn command(&self, path: &Path) -> Command {
        let mut command = Command::new(path);
        command
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"));
        command
    }

    fn pipe(&self, path: &Path, input: &[u8]) -> Output {
        let mut process = self
            .command(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut pipe = process.stdin.take().unwrap();
        pipe.write_all(input).unwrap();
        drop(pipe);
        process.wait_with_output().unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn u16_at(image: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(image[offset..offset + 2].try_into().unwrap())
}

fn u32_at(image: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(image[offset..offset + 4].try_into().unwrap())
}

fn pe_bank(image: &[u8]) -> Option<&[u8]> {
    assert!(image.starts_with(b"MZ"));
    let pe = u32_at(image, 0x3c) as usize;
    assert_eq!(&image[pe..pe + 4], b"PE\0\0");
    assert_eq!(u16_at(image, pe + 4), 0x8664);
    let count = u16_at(image, pe + 6);
    let sections = pe + 24 + u16_at(image, pe + 20) as usize;
    image[sections..sections + usize::from(count) * 40]
        .as_chunks::<40>()
        .0
        .iter()
        .find(|header| header.starts_with(b".bss\0"))
        .map(|header| header.as_slice())
}

fn hosted(source: &str) -> Vec<u8> {
    compile_hosted_stream(parse_program(source), Target::WindowsX64).unwrap()
}

#[test]
fn standalone_stdin_ready_does_not_consume_or_wait_for_input() {
    use std::io::Read;
    let source = r#"
func main() {
    println(native_stdin_ready())
    if native_read(0, 1) != 1 { native_exit(2) }
    println(native_stdin_ready())
    if native_read(1, 1) != 1 { native_exit(3) }
    native_write(0, 2)
    if native_read(0, 1) != 0 { native_exit(4) }
    println(native_stdin_ready())
}
"#;
    let scratch = Scratch::new();
    let bytes = compile_owned(parse_program(source), Target::WindowsX64).unwrap();
    let mut child = scratch
        .command(&scratch.image("ready.exe", &bytes))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut initial = [0; 2];
        tx.send(stdout.read_exact(&mut initial).map(|_| initial))
            .unwrap();
        let mut rest = Vec::new();
        stdout.read_to_end(&mut rest).unwrap();
        rest
    });
    let initial = rx.recv_timeout(std::time::Duration::from_secs(10));
    if initial.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    assert_eq!(initial.unwrap().unwrap(), *b"0\n");
    child.stdin.take().unwrap().write_all(b"ab").unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(reader.join().unwrap(), b"1\nab-1\n");
}

#[test]
fn private_windows_pe_uses_inherited_pipes_and_closes_cleanly() {
    let source = r#"
func main() {
    if native_byte_get(33554431) != 0 { native_exit(7) }
    if native_read(33554432,0) != 0 { native_exit(8) }
    native_write(33554432,0)
    while true {
        n = native_read(33554430,2)
        if n == 0 { break }
        native_move(0,33554430,n)
        native_write(0,n)
    }
    eprintln("read-complete")
}

"#;
    let bytes = hosted(source);
    let bank = pe_bank(&bytes).expect("private zero-filled bank");
    assert!(u32_at(bank, 8) >= 33554432);
    assert_eq!(u32_at(bank, 16), 0); // raw bank bytes, not a large PE file
    assert_eq!(u32_at(bank, 36), 0xc0000080); // RW, NX, uninitialized data
    assert!(bytes
        .windows(b"ReadFile\0".len())
        .any(|s| s == b"ReadFile\0"));
    assert!(bytes
        .windows(b"GetLastError\0".len())
        .any(|s| s == b"GetLastError\0"));
    assert!(!bytes
        .windows(b"CreateFile".len())
        .any(|s| s == b"CreateFile"));

    let scratch = Scratch::new();
    let executable = scratch.image("echo.exe", &bytes);
    for input in [b"".as_slice(), b"\0\xffA\r\n\0Z".as_slice()] {
        let got = scratch.pipe(&executable, input);
        assert!(got.status.success(), "{got:?}");
        assert_eq!(got.stdout, input);
        assert_eq!(got.stderr, b"read-complete\n");
    }

    // ERROR_ACCESS_DENIED is not EOF. A write-only inherited handle cannot
    // be read; unlike a disconnected input pipe, this must fail closed.
    let write_only = fs::File::create(scratch.0.join("write-only")).unwrap();
    let got = scratch
        .command(&executable)
        .stdin(Stdio::from(write_only))
        .output()
        .unwrap();
    assert_eq!(got.status.code(), Some(2), "{got:?}");
    assert!(got.stdout.is_empty());
    assert!(String::from_utf8_lossy(&got.stderr).contains("native input read failed"));
}

#[test]
fn windows_pe_base64_pair_kernels_and_bounds() {
    let scratch = Scratch::new();
    let source = r#"func main() {
        native_byte_set(0, 102); native_byte_set(1, 111); native_byte_set(2, 111)
        native_byte_set(3296, 90); native_byte_set(3297, 109)
        native_byte_set(7922, 57); native_byte_set(7923, 118)
        native_base64_pairs(0, 10, 3, 20)
        native_buffer_fill(200000, 131072, 255)
        native_byte_set(255988, 102); native_byte_set(255989, 6)
        native_byte_set(260530, 111); native_byte_set(260531, 15)
        if native_base64_unpairs(10, 14, 4, 200000) != 4 { native_exit(1) }
        native_write(14, 3)
    }"#;
    let bytes = compile_owned(parse_program(source), Target::WindowsX64).unwrap();
    let image = scratch.image("base64-pairs.exe", &bytes);
    let got = scratch.pipe(&image, b"");
    assert!(got.status.success(), "{got:?}");
    assert_eq!(got.stdout, b"foo");
    for (index, operation) in [
        "native_base64_pairs(0, 1, 3, 100)",
        "native_base64_unpairs(0, 200000, 4, 200000)",
        "native_base64_unpairs(0, 9000, 4, 33423361)",
    ]
    .iter()
    .enumerate()
    {
        let source = format!("func main() {{ {operation}; }}");
        let bytes = compile_owned(parse_program(&source), Target::WindowsX64).unwrap();
        let image = scratch.image(&format!("base64-invalid-{index}.exe"), &bytes);
        let got = scratch.pipe(&image, b"");
        assert_eq!(got.status.code(), Some(2), "{got:?}");
        assert!(String::from_utf8_lossy(&got.stderr).contains("byte bank range out of bounds"));
    }
}

#[test]
fn private_windows_pe_checks_entire_ranges_and_standalone_stdio_is_opt_in() {
    let scratch = Scratch::new();
    for (i, operation) in [
        "native_read(33554432,1)",
        "native_write(33554431,2)",
        "native_read(-1,0)",
        "native_read(0,-1)",
    ]
    .iter()
    .enumerate()
    {
        let source = format!("func main() {{ {operation}; }}");
        let executable = scratch.image(&format!("bounded-{i}.exe"), &hosted(&source));
        let got = scratch.pipe(&executable, b"");
        assert_eq!(got.status.code(), Some(2), "{got:?}");
        assert!(got.stdout.is_empty());
        assert!(String::from_utf8_lossy(&got.stderr).contains("byte bank range out of bounds"));
    }

    let exit_image = scratch.image("exit.exe", &hosted("func main() { native_exit(17); }"));
    let exit = scratch.pipe(&exit_image, b"");
    assert_eq!(exit.status.code(), Some(17), "{exit:?}");
    assert!(exit.stdout.is_empty() && exit.stderr.is_empty());
    let plain = compile_owned(
        parse_program("func main() { println(42) }"),
        Target::WindowsX64,
    )
    .unwrap();
    assert!(pe_bank(&plain).is_none());
    assert!(!plain
        .windows(b"ReadFile\0".len())
        .any(|s| s == b"ReadFile\0"));
    let standalone = compile_owned(
        parse_program("func main() { n=native_read(0,1); native_write(0,n) }"),
        Target::WindowsX64,
    )
    .unwrap();
    let standalone = scratch.image("standalone.exe", &standalone);
    let got = scratch.pipe(&standalone, b"Z");
    assert!(got.status.success(), "{got:?}");
    assert_eq!(got.stdout, b"Z");
    // Hosted protocols remain closed to environment, processes and sockets.
    for operation in [
        "native_env_get(0,1,0,1)",
        "native_process_run(0,1)",
        "native_tcp_connect(2130706433,1)",
    ] {
        assert!(compile_hosted_stream(
            parse_program(&format!("func main() {{ {operation} }}")),
            Target::WindowsX64,
        )
        .unwrap_err()
        .contains("not allowed in hosted"));
    }
    for target in [Target::LinuxX64, Target::WindowsX64] {
        assert!(compile_hosted_stream(
            parse_program("func main() { native_open_arg(0); }"),
            target
        )
        .unwrap_err()
        .contains("not allowed in hosted stdin/stdout"));
    }
}
