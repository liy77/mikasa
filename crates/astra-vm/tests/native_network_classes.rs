#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
use rustls::{
    pki_types::{CertificateDer, PrivateKeyDer},
    ServerConfig, ServerConnection, StreamOwned,
};
use std::{
    fs::{self, File},
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

const CA: &[u8] = include_bytes!("../src/native_services/test_tls/ca.der");
const CERT: &[u8] = include_bytes!("../src/native_services/test_tls/server.der");
const KEY: &[u8] = include_bytes!("../src/native_services/test_tls/test-only-key.der");

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn listener() -> TcpListener {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    l
}
fn accept(l: TcpListener, done: &AtomicBool) -> Option<TcpStream> {
    let until = Instant::now() + Duration::from_secs(45);
    while Instant::now() < until && !done.load(Ordering::Relaxed) {
        match l.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false).unwrap();
                s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                s.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
                return Some(s);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(5))
            }
            Err(e) => panic!("accept: {e}"),
        }
    }
    None
}
fn http_peer(l: TcpListener, done: Arc<AtomicBool>) {
    let mut s = accept(l, &done).expect("HTTP class did not connect");
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        assert!(header.len() < 8192, "oversized HTTP header");
        let mut b = [0];
        s.read_exact(&mut b).unwrap();
        header.push(b[0]);
    }
    let headers = String::from_utf8(header).unwrap().to_ascii_lowercase();
    assert!(headers.starts_with("post /binary http/1.1\r\n"));
    assert!(headers.contains("x-test: hello\r\n"));
    assert!(headers.contains("content-length: 4\r\n"));
    let mut data = [0; 4];
    s.read_exact(&mut data).unwrap();
    assert_eq!(data, [0, 255, 128, 1]);
    data.reverse();
    s.write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 4\r\nX-Result: one\r\nX-Result: two\r\nConnection: close\r\n\r\n").unwrap();
    s.write_all(&data).unwrap();
}
fn tls_peer(l: TcpListener, done: Arc<AtomicBool>) {
    let s = accept(l, &done).expect("TLS class did not connect");
    let mut config =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(CERT.to_vec())],
                PrivateKeyDer::try_from(KEY.to_vec()).unwrap(),
            )
            .unwrap();
    config.alpn_protocols = vec![b"mika/1".to_vec()];
    let conn = ServerConnection::new(Arc::new(config)).unwrap();
    let mut stream = StreamOwned::new(conn, s);
    let mut data = [0; 4];
    stream.read_exact(&mut data).unwrap();
    assert_eq!(stream.conn.alpn_protocol(), Some(b"mika/1".as_slice()));
    assert_eq!(data, [0, 255, 128, 1]);
    data.reverse();
    stream.write_all(&data).unwrap();
    stream.flush().unwrap();
}
fn run_bounded(mode: &[&str], dir: &Path) -> Output {
    let stdout = dir.join("stdout");
    let stderr = dir.join("stderr");
    let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
        .current_dir(dir)
        .args(mode)
        .arg("main.mika")
        .stdin(Stdio::null())
        .stdout(File::create(&stdout).unwrap())
        .stderr(File::create(&stderr).unwrap())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return Output {
                status,
                stdout: fs::read(stdout).unwrap(),
                stderr: fs::read(stderr).unwrap(),
            };
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "network class mode {mode:?} timed out: {}",
                String::from_utf8_lossy(&fs::read(stderr).unwrap())
            );
        }
        thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn managed_network_classes_real_loopback_and_independent_handles() {
    let path = std::env::temp_dir().join(format!("astra-network-classes-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let _cleanup = Scratch(path.clone());
    let modes: &[&[&str]] = &[
        &["run"],
        &["run", "--owned"],
        &["native-services", "--timeout-seconds", "25"],
        #[cfg(feature = "jit")]
        &["jit"],
    ];
    for (index, mode) in modes.iter().enumerate() {
        let dir = path.join(index.to_string());
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("main.mika"),
            include_str!("../../../examples/native/network_classes_loopback.mika"),
        )
        .unwrap();
        fs::write(dir.join("ca.der"), CA).unwrap();
        fs::write(dir.join("server.der"), CERT).unwrap();
        fs::write(dir.join("key.der"), KEY).unwrap();
        let http = listener();
        let tls = listener();
        fs::write(
            dir.join("http.addr"),
            format!("http://{}/binary", http.local_addr().unwrap()),
        )
        .unwrap();
        fs::write(dir.join("tls.addr"), tls.local_addr().unwrap().to_string()).unwrap();
        let done = Arc::new(AtomicBool::new(false));
        let http_done = Arc::clone(&done);
        let tls_done = Arc::clone(&done);
        let h = thread::spawn(move || http_peer(http, http_done));
        let t = thread::spawn(move || tls_peer(tls, tls_done));
        let output = run_bounded(mode, &dir);
        done.store(true, Ordering::Relaxed);
        assert!(output.status.success(), "mode={mode:?}, output={output:?}");
        let stdout = String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n");
        assert_eq!(
            stdout,
            "true\n".repeat(35),
            "mode={mode:?}; stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        h.join().unwrap();
        t.join().unwrap();
    }
}

/// Answers any number of requests on any number of connections, until the test ends.
fn http_server(l: TcpListener) {
    l.set_nonblocking(false).unwrap();
    for s in l.incoming().flatten() {
        thread::spawn(move || {
            let mut s = s;
            loop {
                let (mut head, mut byte) = (Vec::new(), [0]);
                while !head.ends_with(b"\r\n\r\n") {
                    if s.read_exact(&mut byte).is_err() {
                        return;
                    }
                    head.push(byte[0]);
                }
                let head = String::from_utf8(head).unwrap().to_ascii_lowercase();
                let long = head
                    .split("content-length: ")
                    .nth(1)
                    .and_then(|n| n.split("\r\n").next())
                    .map_or(0, |n| n.parse().unwrap());
                let mut body = vec![0; long];
                s.read_exact(&mut body).unwrap();
                let path = head.split(' ').nth(1).unwrap();
                let done = if head.starts_with("head") {
                    s.write_all(b"HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n")
                } else if path == "/lines" {
                    assert!(head.contains("authorization: bearer key\r\n"));
                    s.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n")
                        .unwrap();
                    for n in 0..3 {
                        thread::sleep(Duration::from_millis(30));
                        if write!(s, "8\r\ndata: {n}\n\r\n").is_err() {
                            return;
                        }
                    }
                    s.write_all(b"0\r\n\r\n")
                } else if path == "/silent" {
                    let _ = s.read(&mut byte);
                    return;
                } else if path == "/big" {
                    s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 12000000\r\n\r\n")
                        .unwrap();
                    s.write_all(&vec![7; 12_000_000])
                } else {
                    assert_eq!(path, "/echo?page=1+2");
                    let text = String::from_utf8(body).unwrap();
                    let shown = if text.contains("\r\n") {
                        assert!(
                            head.contains("content-type: multipart/form-data; boundary=mikasa-")
                        );
                        assert!(text.contains("name=\"file\"; filename=\"a.txt\"\r\nContent-Type: text/plain\r\n\r\nhello\r\n--"));
                        "parts"
                    } else {
                        &text
                    };
                    write!(
                        s,
                        "HTTP/1.1 200 OK\r\nX-Body: {shown}\r\nContent-Length: 0\r\n\r\n"
                    )
                };
                if done.is_err() {
                    return;
                }
            }
        });
    }
}

#[test]
fn http_streams_forms_uploads_and_downloads_in_every_engine() {
    let path = std::env::temp_dir().join(format!("astra-http-stream-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let _cleanup = Scratch(path.clone());
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", server.local_addr().unwrap());
    thread::spawn(move || http_server(server));
    let modes: &[&[&str]] = &[
        &["run"],
        &["run", "--owned"],
        &["native-services", "--timeout-seconds", "25"],
        #[cfg(feature = "jit")]
        &["jit"],
    ];
    thread::scope(|scope| {
        for (index, mode) in modes.iter().enumerate() {
            let (dir, address) = (path.join(index.to_string()), &address);
            scope.spawn(move || {
                fs::create_dir(&dir).unwrap();
                let source = include_str!("../../../examples/native/http_streaming.mika");
                fs::write(dir.join("main.mika"), source).unwrap();
                fs::write(dir.join("http.addr"), address).unwrap();
                let output = run_bounded(mode, &dir);
                let stdout = String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n");
                assert_eq!(
                    stdout,
                    "true\n".repeat(source.matches("println(").count()),
                    "mode={mode:?}; stderr={}",
                    String::from_utf8_lossy(&output.stderr)
                );
                assert_eq!(fs::metadata(dir.join("big.bin")).unwrap().len(), 12_000_000);
            });
        }
    });
}
