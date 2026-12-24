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
    #[allow(unused_mut)]
    let mut modes = vec![
        vec!["run"],
        vec!["run", "--owned"],
        vec!["native-services", "--timeout-seconds", "25"],
    ];
    #[cfg(feature = "jit")]
    modes.push(vec!["jit"]);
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
