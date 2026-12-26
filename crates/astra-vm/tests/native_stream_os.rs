//! Execute native OS I/O in an emitted PE or ELF, with no Cargo/runtime fallback.
#![cfg(all(any(windows, target_os = "linux"), target_arch = "x86_64"))]

use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, UdpSocket},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

// Independent assertion of the standalone raw-bank ABI. Hosted services use
// a smaller direct prefix plus their live managed allocations instead.
const RAW_BANK_CAPACITY: usize = 32 * 1024 * 1024;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astra-native-io-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn source(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(format!("{name}.mika"));
        fs::write(&path, text).unwrap();
        path
    }
    fn build(&self, name: &str, text: &str) -> PathBuf {
        let source = self.source(name, text);
        let executable = self
            .0
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(["native"])
            .arg(source)
            .arg("-o")
            .arg(&executable)
            .env("PATH", self.0.join("empty"))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        executable
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn output(program: &Path, envs: &[(&str, &str)], input: &[u8]) -> Output {
    let mut command = Command::new(program);
    command
        .envs(envs.iter().copied())
        .env("PATH", "")
        .env_remove("ASTRA_IO_MISSING");
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if child.try_wait().unwrap().is_some() {
            return child.wait_with_output().unwrap();
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            let result = child.wait_with_output().unwrap();
            panic!("native I/O timed out: {result:?}");
        }
        thread::sleep(Duration::from_millis(5));
    }
}
const COPY: &str = r#"
func int put_text(text: str, offset: int) {
    for i in 0..text.byte_len() { native_byte_set(offset+i, text.byte_at(i)) }
    return text.byte_len()
}
"#;

#[test]
fn real_buffer_stdio_env_and_child_process() {
    let dir = Scratch::new();
    let child = dir.build("child", "func main() { native_exit(37) }");
    let parent = dir.build(
        "parent",
        &format!(
            "{COPY}{}",
            r#"
func main() {
    native_buffer_fill(BANK_LAST_SIX, 6, 90)
    native_move(4, BANK_LAST_SIX, 6)
    native_write(4, 6)
    println("")
    count = native_read(0, 4)
    native_write(0, count)
    println("")
    println(native_read(0, 4))
    n = put_text("ASTRA_IO_VALUE", 0)
    native_buffer_fill(100, 32, 33)
    println(native_env_get(0, n, 100, 2))
    println(native_byte_get(100))
    bytes = native_env_get(0, n, 100, 32)
    native_write(100, bytes)
    println("")
    empty = put_text("ASTRA_IO_EMPTY", 0)
    println(native_env_get(0, empty, BANK_END, 0))
    missing = put_text("ASTRA_IO_MISSING", 0)
    println(native_env_get(0, missing, 100, 32))
    key = put_text("ASTRA_IO_CHILD", 0)
    path_len = native_env_get(0, key, 100, 4095)
    println(native_process_run(100, path_len))
    nope = put_text("ASTRA_IO_BAD_CHILD", 0)
    bad_len = native_env_get(0, nope, 100, 4095)
    println(native_process_run(100, bad_len) < 0)
}
"#
            .replace("BANK_LAST_SIX", &(RAW_BANK_CAPACITY - 6).to_string())
            .replace("BANK_END", &RAW_BANK_CAPACITY.to_string())
        ),
    );
    let nonexistent = dir.0.join("missing-executable");
    let out = output(
        &parent,
        &[
            ("ASTRA_IO_VALUE", "caf\u{e9}"),
            ("ASTRA_IO_EMPTY", ""),
            ("ASTRA_IO_CHILD", child.to_str().unwrap()),
            ("ASTRA_IO_BAD_CHILD", nonexistent.to_str().unwrap()),
        ],
        b"abcd",
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "ZZZZZZ\nabcd\n0\n-2\n33\ncaf\u{e9}\n0\n-1\n37\ntrue\n"
    );
}

#[test]
fn numeric_ipv4_tcp_udp_use_real_loopback_connections() {
    let dir = Scratch::new();
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let tcp_port = server.local_addr().unwrap().port();
    server.set_nonblocking(true).unwrap();
    let udp = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let udp_port = udp.local_addr().unwrap().port();
    udp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let tcp_worker = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut peer = loop {
            match server.accept() {
                Ok((peer, _)) => break peer,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(5))
                }
                Err(e) => panic!("accept: {e}"),
            }
        };
        peer.set_nonblocking(false).unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        peer.set_write_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut input = [0; 5];
        peer.read_exact(&mut input).unwrap();
        assert_eq!(&input, b"hello");
        peer.write_all(b"world").unwrap();
    });
    let udp_worker = thread::spawn(move || {
        let mut buf = [0; 1024];
        let (n, addr) = udp.recv_from(&mut buf).unwrap();
        assert_eq!(&buf[..n], b"udp");
        udp.send_to(b"oversized datagram", addr).unwrap();
        let (n, addr) = udp.recv_from(&mut buf).unwrap();
        assert_eq!(&buf[..n], b"udp");
        udp.send_to(b"reply", addr).unwrap();
    });
    let text = format!(
        "{COPY}{}",
        r#"
func main() {
    if native_tcp_connect(-1, TCPPORT) >= 0 { native_exit(13) }
    if native_udp_connect(4294967296, UDPPORT) >= 0 { native_exit(14) }
    if native_tcp_connect(2130706433, 65536) >= 0 { native_exit(15) }
    if native_udp_close() >= 0 { native_exit(16) }
    println(native_tcp_connect(2130706433, 0) < 0)
    println(native_tcp_connect(2130706433, TCPPORT))
    println(native_tcp_connect(2130706433, TCPPORT) < 0)
    size = put_text("hello", 0)
    mut sent = 0
    while sent < size {
        n = native_tcp_send(sent, size-sent)
        if n <= 0 { native_exit(10) }
        sent = sent+n
    }
    mut got = 0
    while got < 5 {
        n = native_tcp_recv(100+got,5-got)
        if n <= 0 { native_exit(11) }
        got = got+n
    }
    native_write(100, got)
    println("")
    println(native_tcp_recv(100,1))
    println(native_tcp_close())
    println(native_tcp_recv(100,1) < 0)
    println(native_udp_connect(2130706433, UDPPORT))
    size2 = put_text("udp",0)
    println(native_udp_send(0,size2))
    println(native_udp_recv(100,4) < 0)
    println(native_udp_send(0,size2))
    reply = native_udp_recv(100,10)
    if reply != 5 { native_exit(12) }
    native_write(100,reply)
    println("")
    println(native_udp_close())
}
"#
        .replace("TCPPORT", &tcp_port.to_string())
        .replace("UDPPORT", &udp_port.to_string())
    );
    let program = dir.build("network", &text);
    let out = output(&program, &[], b"");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "true\n0\ntrue\nworld\n0\n0\ntrue\n0\n3\ntrue\n3\nreply\n0\n"
    );
    tcp_worker.join().unwrap();
    udp_worker.join().unwrap();
}

#[test]
fn bounds_fail_before_memory_access_and_effects_are_checked() {
    let dir = Scratch::new();
    let end = RAW_BANK_CAPACITY;
    let last = end - 1;
    // The final byte is valid, and an empty range at the end is valid too.
    let exe = dir.build(
        "last-byte",
        &format!("func main() {{ native_buffer_fill({last}, 1, 90); println(native_byte_get({last})); native_buffer_fill({end}, 0, 0) }}"),
    );
    let out = output(&exe, &[], b"");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(out.stdout, b"90\n");
    assert!(out.stderr.is_empty(), "{out:?}");
    for (i, call) in [
        format!("native_buffer_fill({end}, 1, 0)"),
        format!("native_buffer_fill({last}, 2, 0)"),
        "native_env_get(-1, 1, 0, 1)".into(),
        format!("native_env_get(0, 1, {end}, 1)"),
        format!("native_env_get(0, 1, {last}, 2)"),
        format!("native_process_run({end}, 1)"),
        format!("native_process_run({last}, 2)"),
        format!("native_tcp_send({end}, 1)"),
        format!("native_tcp_send({last}, 2)"),
        "native_udp_recv(0, -1)".into(),
    ]
    .iter()
    .enumerate()
    {
        let exe = dir.build(
            &format!("bounds{i}"),
            &format!("func main() {{ println({call}) }}"),
        );
        let out = output(&exe, &[], b"");
        assert_eq!(out.status.code(), Some(2), "{call}: {out:?}");
        assert!(out.stdout.is_empty(), "{call}: {out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("range out of bounds"),
            "{call}: {out:?}"
        );
    }
    for (i, text) in [
        "func Pure<int> bad() { return native_tcp_connect(2130706433, 1) }\nfunc main() {}",
        "#[needs(io)]\nfunc main() { println(native_env_get(0,1,100,20)) }",
        "#[needs()]\nfunc main() { println(native_udp_connect(2130706433,1)) }",
        "#[needs(env)]\nfunc main() { println(native_process_run(0,1)) }",
    ]
    .iter()
    .enumerate()
    {
        let source = dir.source(&format!("effect{i}"), text);
        let result = Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(["check", "--native"])
            .arg(source)
            .output()
            .unwrap();
        assert!(!result.status.success(), "{result:?}");
    }
}

#[test]
fn loopback_refusal_and_receive_timeout_are_not_eof() {
    let dir = Scratch::new();
    let refused = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let refused_port = refused.local_addr().unwrap().port();
    drop(refused);
    let udp = UdpSocket::bind(("127.0.0.1", 0)).unwrap();
    let udp_port = udp.local_addr().unwrap().port();
    let source = format!(
        r#"
func main() {{
    println(native_tcp_connect(2130706433,{refused_port}) < 0)
    println(native_udp_connect(2130706433,{udp_port}))
    println(native_udp_recv(0,4) < 0)
    println(native_udp_close())
}}
"#
    );
    let exe = dir.build("timeout", &source);
    let start = Instant::now();
    let out = output(&exe, &[], b"");
    assert!(out.status.success(), "{out:?}");
    assert!(start.elapsed() >= Duration::from_millis(4500));
    assert!(start.elapsed() < Duration::from_secs(20));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "true\n0\ntrue\n0\n"
    );
}
