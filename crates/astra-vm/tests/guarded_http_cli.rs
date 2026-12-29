use std::{
    fs,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "astra-guarded-http-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, name: &str, contents: &str) -> PathBuf {
        let p = self.0.join(name);
        fs::write(&p, contents).unwrap();
        p
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn listener() -> TcpListener {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    socket.set_nonblocking(true).unwrap();
    socket
}

fn origin(listener: &TcpListener) -> String {
    format!("http://{}", listener.local_addr().unwrap())
}

fn accept(listener: &TcpListener) -> TcpStream {
    let start = Instant::now();
    loop {
        match listener.accept() {
            Ok((socket, _)) => {
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                return socket;
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "no fixture connection"
                );
                thread::sleep(Duration::from_millis(5));
            }
            Err(err) => panic!("fixture accept: {err}"),
        }
    }
}

fn receive_request(socket: &mut TcpStream) {
    let mut request = Vec::new();
    let mut byte = [0_u8; 1];
    while !request.ends_with(b"\r\n\r\n") {
        assert!(request.len() < 8192);
        socket.read_exact(&mut byte).unwrap();
        request.push(byte[0]);
    }
    assert!(request.starts_with(b"GET /fixture HTTP/1.1\r\n"));
}

fn no_request(listener: &TcpListener) {
    assert!(matches!(listener.accept(), Err(e) if e.kind() == io::ErrorKind::WouldBlock));
}

fn source(fixture: &Fixture, uri: &str, timeout: i64, bytes: i64) -> PathBuf {
    fixture.file(
        "main.mika",
        &format!(
            r#"import {{ get_text }} from @http_guarded
func main() {{
    match get_text("{uri}", {timeout}, {bytes}) {{
        Ok(response) => println(response.status, response.body),
        Err(reason) => println(reason)
    }}
}}
"#
        ),
    )
}

fn astra(args: &[&str], file: &Path, proxy: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_astra"));
    cmd.args(args).arg(file);
    if let Some(proxy) = proxy {
        for variable in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "http_proxy"] {
            cmd.env(variable, proxy);
        }
        cmd.env_remove("NO_PROXY").env_remove("no_proxy");
    }
    cmd.output().unwrap()
}

fn stdout(out: &Output) -> String {
    assert!(
        out.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone()).unwrap()
}

#[test]
fn annotation_does_not_grant_network_and_wrong_origin_has_no_listener_hits() {
    let fixture = Fixture::new();
    let wanted = listener();
    let other = listener();
    let path = source(&fixture, &format!("{}/fixture", origin(&wanted)), 100, 6);
    assert_eq!(stdout(&astra(&["run"], &path, None)).trim(), "http_denied");
    assert_eq!(
        stdout(&astra(&["run-guarded"], &path, None)).trim(),
        "http_denied"
    );
    assert_eq!(
        stdout(&astra(
            &["run-guarded", "--allow-http-origin", &origin(&other)],
            &path,
            None
        ))
        .trim(),
        "http_denied"
    );
    let annotated = fixture.file("annotated.mika", &format!(
        "import {{ get_text }} from @http_guarded\n#[needs(io, net)]\nfunc main() {{\n    match get_text(\"{}/fixture\", 100, 6) {{\n        Ok(_) => println(\"unexpected success\"),\n        Err(reason) => println(reason)\n    }}\n}}\n",
        origin(&wanted)
    ));
    assert_eq!(
        stdout(&astra(&["run-guarded"], &annotated, None)).trim(),
        "http_denied"
    );
    no_request(&wanted);
    no_request(&other);
}

#[test]
fn exact_grant_accepts_bounded_loopback_without_proxy_or_retained_permissions() {
    let fixture = Fixture::new();
    let wanted = listener();
    let proxy = listener();
    let url = origin(&wanted);
    let path = source(&fixture, &format!("{url}/fixture"), 500, 6);
    let server = thread::spawn(move || {
        let mut socket = accept(&wanted);
        receive_request(&mut socket);
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nhello!")
            .unwrap();
    });
    let out = astra(
        &["run-guarded", "--allow-http-origin", &url],
        &path,
        Some(&origin(&proxy)),
    );
    assert_eq!(
        stdout(&out).split_whitespace().collect::<Vec<_>>(),
        ["200", "hello!"]
    );
    server.join().unwrap();
    no_request(&proxy);
    assert_eq!(
        stdout(&astra(&["run-guarded"], &path, None)).trim(),
        "http_denied"
    );
}

#[test]
fn redirect_and_stream_over_cap_return_errors_without_partial_body_or_second_request() {
    let fixture = Fixture::new();
    let wanted = listener();
    let destination = listener();
    let url = origin(&wanted);
    let path = source(&fixture, &format!("{url}/fixture"), 500, 3);
    let redirect = format!("HTTP/1.1 302 Found\r\nLocation: {}/follow\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", origin(&destination));
    let server = thread::spawn(move || {
        let mut socket = accept(&wanted);
        receive_request(&mut socket);
        socket.write_all(redirect.as_bytes()).unwrap();
        drop(socket);
        let mut socket = accept(&wanted);
        receive_request(&mut socket);
        socket.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n6\r\nsecret\r\n0\r\n\r\n").unwrap();
    });
    let params = ["run-guarded", "--allow-http-origin", &url];
    assert_eq!(stdout(&astra(&params, &path, None)).trim(), "http_redirect");
    no_request(&destination);
    assert_eq!(
        stdout(&astra(&params, &path, None)).trim(),
        "http_body_limit"
    );
    no_request(&destination);
    server.join().unwrap();
}

#[test]
fn loopback_body_delay_is_bounded() {
    let fixture = Fixture::new();
    let wanted = listener();
    let url = origin(&wanted);
    let path = source(&fixture, &format!("{url}/fixture"), 1000, 8);
    let server = thread::spawn(move || {
        let mut socket = accept(&wanted);
        receive_request(&mut socket);
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n")
            .unwrap();
        // Hold the body until the client cancels. A separate upper bound
        // keeps a broken deadline from hanging the test indefinitely.
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut byte = [0u8; 1];
        match socket.read(&mut byte) {
            Ok(0) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted
                ) => {}
            result => panic!("expected the client to abandon the pending body: {result:?}"),
        }
    });
    let out = astra(&["run-guarded", "--allow-http-origin", &url], &path, None);
    assert_eq!(stdout(&out).trim(), "http_deadline");
    server.join().unwrap();
}

#[test]
fn guarded_preserves_ordinary_mode_but_blocks_legacy_network_process_and_external_bridge() {
    let fixture = Fixture::new();
    let wanted = listener();
    let url = origin(&wanted);
    let legacy = fixture.file(
        "legacy.mika",
        &format!("import {{ get }} from @http_legacy\nfunc main() {{ println(get(\"{url}/fixture\")) }}\n"),
    );
    for (path, error) in [
        (legacy, "host builtin denied"),
        (
            fixture.file(
                "process.mika",
                r#"import { run } from @std
func main() { println(run("echo fail")) }
"#,
            ),
            "host builtin denied",
        ),
        (
            fixture.file("intrinsic.mika", "func main() { std::process::exit(0) }\n"),
            "host intrinsic denied",
        ),
    ] {
        let out = astra(&["run-guarded", "--allow-http-origin", &url], &path, None);
        assert!(
            !out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(error),
            "{out:?}"
        );
    }
    no_request(&wanted);
    fixture.file("bridge.rs", "pub fn answer() -> i64 { 42 }\n");
    let bridge = fixture.file(
        "bridge.mika",
        "import { answer } from bridge\nfunc main() { println(answer()) }\n",
    );
    let out = astra(&["run-guarded"], &bridge, None);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("external import unavailable"),
        "{out:?}"
    );
    let mui = fixture.file("ui.mika", "view Hello() { Text(\"hello\") }\n");
    let out = astra(&["run-guarded"], &mui, None);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("MocidaUI"),
        "{out:?}"
    );
}

#[test]
fn named_https_with_a_host_pin_times_out_during_the_tls_handshake() {
    let fixture = Fixture::new();
    let wanted = listener();
    let port = wanted.local_addr().unwrap().port();
    let url = format!("https://fixture.invalid:{port}");
    let path = source(&fixture, &format!("{url}/fixture"), 95, 8);
    assert!(
        !astra(&["run-guarded", "--allow-http-origin", &url], &path, None)
            .status
            .success()
    );
    no_request(&wanted);
    let server = thread::spawn(move || {
        let _socket = accept(&wanted);
        thread::sleep(Duration::from_millis(380));
    });
    let out = astra(
        &[
            "run-guarded",
            "--allow-http-origin",
            &url,
            "--http-connect-ip",
            "127.0.0.1",
        ],
        &path,
        None,
    );
    assert_eq!(stdout(&out).trim(), "http_deadline");
    server.join().unwrap();
}

#[test]
fn native_check_does_not_fallback_and_guarded_rejects_renamed_artifacts() {
    let fixture = Fixture::new();
    let path = source(&fixture, "http://127.0.0.1:18100/fixture", 100, 8);
    let out = astra(&["check", "--native"], &path, None);
    assert!(!out.status.success(), "{out:?}");
    let compiled = fixture.0.join("out.ast");
    let built = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(["build", "-o"])
        .arg(&compiled)
        .arg(&path)
        .output()
        .unwrap();
    assert!(built.status.success(), "{built:?}");
    let renamed = fixture.0.join("fake.mika");
    fs::rename(compiled, &renamed).unwrap();
    let out = astra(&["run-guarded"], &renamed, None);
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("requires source"),
        "{out:?}"
    );
}
