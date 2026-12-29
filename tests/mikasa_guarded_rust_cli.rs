use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mikasa-guard-cli-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, source: &str) -> PathBuf {
        let path = self.0.join("entry.mika");
        fs::write(&path, source).unwrap();
        path
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0.join("entry.mika"));
        let _ = fs::remove_dir(&self.0);
    }
}

fn listener() -> TcpListener {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    l
}

fn accept(l: &TcpListener) -> TcpStream {
    let start = Instant::now();
    loop {
        match l.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false).unwrap();
                s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                return s;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(start.elapsed() < Duration::from_secs(5));
                thread::sleep(Duration::from_millis(5));
            }
            Err(e) => panic!("{e}"),
        }
    }
}

fn no_request(l: &TcpListener) {
    assert!(matches!(l.accept(), Err(e) if e.kind()==std::io::ErrorKind::WouldBlock));
}

fn origin(l: &TcpListener) -> String {
    format!("http://{}", l.local_addr().unwrap())
}

fn source(url: &str, bytes: i64) -> String {
    format!(
        r#"import {{ get_text }} from @http_guarded
func main() {{
    match get_text("{url}/fixture", 500, {bytes}) {{
        Ok(response) => println(response.status, response.body),
        Err(reason) => println(reason)
    }}
}}
"#
    )
}

fn run(file: &Path, allow: Option<&str>, proxy: Option<&str>, rust: bool) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
    cmd.arg("run-guarded-rust");
    if let Some(origin) = allow {
        cmd.args(["--allow-http-origin", origin]);
    }
    if let Some(proxy) = proxy {
        cmd.env("HTTP_PROXY", proxy)
            .env("ALL_PROXY", proxy)
            .env_remove("NO_PROXY")
            .env_remove("no_proxy");
    }
    if !rust {
        cmd.env("PATH", "");
    }
    cmd.arg(file).output().unwrap()
}

fn stdout(output: Output) -> String {
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn rust_generated_guarded_http_uses_explicit_host_grant() {
    let fixture = Fixture::new();
    let wanted = listener();
    let proxy = listener();
    let allowed = origin(&wanted);
    let path = fixture.write(&source(&allowed, 6));
    assert_eq!(stdout(run(&path, None, None, true)).trim(), "http_denied");
    assert_eq!(
        stdout(run(&path, Some(&origin(&proxy)), None, true)).trim(),
        "http_denied"
    );
    no_request(&wanted);
    no_request(&proxy);
    let responder = thread::spawn(move || {
        let mut s = accept(&wanted);
        let mut header = Vec::new();
        let mut byte = [0];
        while !header.ends_with(b"\r\n\r\n") {
            s.read_exact(&mut byte).unwrap();
            header.push(byte[0]);
            assert!(header.len() < 4_096);
        }
        assert!(header.starts_with(b"GET /fixture HTTP/1.1\r\n"));
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nhello!")
            .unwrap();
    });
    assert_eq!(
        stdout(run(&path, Some(&allowed), Some(&origin(&proxy)), true)).trim(),
        "200 hello!"
    );
    no_request(&proxy);
    responder.join().unwrap();
}

#[test]
fn rust_guard_rejects_code_outside_projection_before_compiler_or_http() {
    let fixture = Fixture::new();
    let wanted = listener();
    let url = origin(&wanted);
    let ordinary = source(&url, 6);
    let scripts = [
        ordinary.replacen("func main() {", "func main() { std::process::exit(0);", 1),
        ordinary.replacen(
            "func main() {",
            "import { run } from @std\nfunc main() {",
            1,
        ),
        ordinary.replacen("func main() {", "import(\"other.mika\")\nfunc main() {", 1),
        ordinary.replacen(
            "Err(reason) => println(reason)",
            "Err(reason) => std::fs::write(\"marker\", reason)",
            1,
        ),
        format!("{ordinary}\n}}\nfunc ignored() {{ println(\"bad\") }}"),
    ];
    for script in scripts {
        let path = fixture.write(&script);
        let out = run(&path, Some(&url), None, false);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
        assert!(
            !err.contains("could not start rustc") && err.contains("guarded"),
            "{out:?}"
        );
        no_request(&wanted);
    }
}

#[cfg(feature = "jit")]
fn jit(file: &Path, allow: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
    cmd.arg("jit-guarded").env("PATH", "");
    if let Some(origin) = allow {
        cmd.args(["--allow-http-origin", origin]);
    }
    cmd.arg(file).output().unwrap()
}

#[cfg(feature = "jit")]
#[test]
fn jit_generated_guarded_http_runs_cranelift_without_rustc_and_keeps_host_limits() {
    let fixture = Fixture::new();
    let wanted = listener();
    let redirect = listener();
    let allowed = origin(&wanted);
    let path = fixture.write(&source(&allowed, 6));
    assert_eq!(stdout(jit(&path, None)).trim(), "http_denied");
    assert_eq!(
        stdout(jit(&path, Some(&origin(&redirect)))).trim(),
        "http_denied"
    );
    no_request(&wanted);
    no_request(&redirect);

    let target = origin(&redirect);
    let responder = thread::spawn(move || {
        for message in [
            "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nhello!".to_string(),
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n7\r\ntoolong\r\n0\r\n\r\n".to_string(),
            format!("HTTP/1.1 302 Found\r\nLocation: {target}/follow\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
        ] {
            let mut s = accept(&wanted);
            let mut header = Vec::new();
            let mut byte = [0];
            while !header.ends_with(b"\r\n\r\n") {
                s.read_exact(&mut byte).unwrap();
                header.push(byte[0]);
                assert!(header.len() < 4_096);
            }
            assert!(header.starts_with(b"GET /fixture HTTP/1.1\r\n"));
            s.write_all(message.as_bytes()).unwrap();
        }
    });
    assert_eq!(stdout(jit(&path, Some(&allowed))).trim(), "200 hello!");
    assert_eq!(stdout(jit(&path, Some(&allowed))).trim(), "http_body_limit");
    assert_eq!(stdout(jit(&path, Some(&allowed))).trim(), "http_redirect");
    no_request(&redirect);
    responder.join().unwrap();
}

#[cfg(feature = "jit")]
#[test]
fn jit_guard_rejects_foreign_or_effectful_code_before_grant_use() {
    let fixture = Fixture::new();
    let wanted = listener();
    let url = origin(&wanted);
    let path = fixture.write(&source(&url, 6).replacen(
        "func main() {",
        "import { run } from @std\nfunc main() {",
        1,
    ));
    let out = jit(&path, Some(&url));
    assert!(!out.status.success() && out.stdout.is_empty(), "{out:?}");
    no_request(&wanted);
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
fn hosted_aot(file: &Path, allow: Option<&str>, wsl: bool) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
    cmd.arg("aot-guarded").env("PATH", "");
    if wsl {
        cmd.arg("--wsl");
    }
    if let Some(origin) = allow {
        cmd.args(["--allow-http-origin", origin]);
    }
    cmd.arg(file).output().unwrap()
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
#[test]
fn hosted_aot_executes_with_no_rustc_and_preserves_multiline_nul_and_one_mebibyte() {
    check_hosted_text_without_rustc(false);
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
#[test]
#[ignore = "requires Ubuntu WSL"]
fn hosted_aot_can_also_run_ubuntu_wsl_when_explicitly_requested() {
    check_hosted_text_without_rustc(true);
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
fn check_hosted_text_without_rustc(wsl: bool) {
    let fixture = Fixture::new();
    let wanted = listener();
    let other = listener();
    let allowed = origin(&wanted);
    let path = fixture.write(&source(&allowed, 1_048_576).replace(", 500, ", ", 4000, "));
    assert_eq!(stdout(hosted_aot(&path, None, wsl)).trim(), "http_denied");
    assert_eq!(
        stdout(hosted_aot(&path, Some(&origin(&other)), wsl)).trim(),
        "http_denied"
    );
    no_request(&wanted);
    no_request(&other);
    let small = "café\nzero\0tail".as_bytes().to_vec();
    let mut full = vec![b'x'; 1_048_576];
    *full.last_mut().unwrap() = b'Z';
    let data = [small.clone(), full.clone()];
    let responder = thread::spawn(move || {
        for body in data {
            let mut s = accept(&wanted);
            let mut header = Vec::new();
            let mut byte = [0];
            while !header.ends_with(b"\r\n\r\n") {
                s.read_exact(&mut byte).unwrap();
                header.push(byte[0]);
                assert!(header.len() < 4_096);
            }
            assert!(header.starts_with(b"GET /fixture HTTP/1.1\r\n"));
            let header = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            s.write_all(header.as_bytes()).unwrap();
            s.write_all(&body).unwrap();
        }
    });
    for expected in [small, full] {
        let data = stdout(hosted_aot(&path, Some(&allowed), wsl)).into_bytes();
        assert!(data.starts_with(b"200 "));
        assert_eq!(data.last(), Some(&b'\n'));
        assert_eq!(&data[4..data.len() - 1], expected);
    }
    no_request(&other);
    responder.join().unwrap();
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
#[test]
fn hosted_aot_rejects_external_import_before_starting_native_guest_or_request() {
    let fixture = Fixture::new();
    let wanted = listener();
    let url = origin(&wanted);
    let source = source(&url, 6).replacen(
        "func main() {",
        "import { run } from @std\nfunc main() {",
        1,
    );
    let file = fixture.write(&source);
    let result = hosted_aot(&file, Some(&url), false);
    assert!(
        !result.status.success() && result.stdout.is_empty(),
        "{result:?}"
    );
    no_request(&wanted);
}
