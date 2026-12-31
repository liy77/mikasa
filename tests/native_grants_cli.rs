//! Authority granted on the command line of `mikasa build` and `mikasa run`.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mikasa-grants-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("cargo-home")).unwrap();
        Self(dir)
    }
    fn put(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env("CARGO_HOME", self.0.join("cargo-home"))
            .env_remove("CARGO_TARGET_DIR")
            .args(args)
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> String {
        let out = self.cli(args);
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n")
    }
    fn refused(&self, args: &[&str], why: &str) {
        let out = self.cli(args);
        assert!(!out.status.success(), "{args:?} accepted");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(why),
            "{args:?}: {out:?}"
        );
    }
    fn builds(&self, flag: &str, file: &str) {
        self.ok(&["build", flag, file, "-o", "app.exe"]);
        let image = fs::read(self.0.join("app.exe")).unwrap();
        assert!(image.starts_with(if cfg!(windows) { b"MZ" } else { b"\x7fELF" }));
        fs::remove_file(self.0.join("app.exe")).unwrap();
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn pqc_needs_its_grant() {
    let s = Scratch::new("pqc");
    for (source, line) in [
        (
            include_str!("../examples/mikasa/ml-kem-768.mika"),
            "ML-KEM-768 exchange complete\n",
        ),
        (
            include_str!("../examples/mikasa/ml-kem-768-jit.mika"),
            "JIT ML-KEM-768 exchange complete\n",
        ),
        (
            include_str!("../examples/mikasa/ml-kem-768-hosted-aot.mika"),
            "Hosted ML-KEM-768 exchange complete\n",
        ),
    ] {
        s.put("main.mika", source);
        s.refused(&["build", "main.mika", "-o", "app.exe"], "pqc");
        s.refused(&["run", "main.mika"], "pqc");
        s.builds("--allow-ml-kem768", "main.mika");
        assert_eq!(s.ok(&["run", "--allow-ml-kem768", "main.mika"]), line);
    }
    s.refused(
        &["run", "--allow-ml-kem768", "--services", "main.mika"],
        "closed hosted profiles",
    );
    s.refused(
        &["run", "--backend", "vm", "--allow-ml-kem768", "main.mika"],
        "native Mikasa programs only",
    );
    s.put("plain.mika", "func main() { println(1) }\n");
    s.refused(&["run", "--allow-ml-kem768", "plain.mika"], "PQC");
}

#[test]
fn guarded_http_needs_its_grant() {
    let s = Scratch::new("http");
    for source in [
        include_str!("../examples/cli-reference/guarded.mika"),
        include_str!("../examples/mikasa/guarded-http.mika"),
        include_str!("../examples/mikasa/stdlib-http-guarded.mika"),
    ] {
        s.put("main.mika", source);
        s.refused(&["build", "main.mika", "-o", "app.exe"], "http_guarded");
        s.builds("--guarded-http", "main.mika");
        assert!(s
            .ok(&["run", "--guarded-http", "main.mika"])
            .contains("http_denied"));
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut peer, _) = listener.accept().unwrap();
        let mut request = [0; 1024];
        let _ = peer.read(&mut request).unwrap();
        peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello")
            .unwrap();
    });
    s.put(
        "main.mika",
        &include_str!("../examples/mikasa/guarded-http.mika")
            .replace("http://127.0.0.1:8080", &origin),
    );
    assert_eq!(
        s.ok(&[
            "run",
            "--allow-http-origin",
            "http://127.0.0.1:9",
            "main.mika"
        ]),
        "http_denied\n"
    );
    assert_eq!(
        s.ok(&["run", "--allow-http-origin", &origin, "main.mika"]),
        "200 hello\n"
    );
    server.join().unwrap();
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn trust_prepares_rust_adapters() {
    let s = Scratch::new("rust");
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/mikasa");
    for dir in ["rust-interop", "rust-interop-cargo", "rust-interop-wasm"] {
        copy(&examples.join(dir), &s.0.join(dir));
    }
    s.refused(&["run", "rust-interop/main.mika"], "not prepared");
    assert!(!s.0.join("rust-interop/.mikasa").exists());
    s.builds("--trust", "rust-interop/main.mika");
    assert_eq!(
        s.ok(&["run", "--trust", "rust-interop/main.mika"]),
        "fib(10) = 55\n"
    );
    assert_eq!(
        s.ok(&["run", "--trust", "rust-interop-cargo/main.mika"]),
        "42\n91\n"
    );
    assert_eq!(
        s.ok(&["run", "--trust", "rust-interop-wasm/main.mika"]),
        "add(20, 22) = 42\nfib(10) = 55\n"
    );
    let sieve = s.ok(&["run", "--trust", "rust-interop-wasm/sieve.mika"]);
    assert!(sieve.contains("count = 10"), "{sieve}");

    s.put(
        "c/lib/Cargo.toml",
        "[package]\nname='score-core'\nversion='0.1.0'\nedition='2021'\n[workspace]\n",
    );
    s.put("c/lib/src/lib.rs", "pub fn score(x:i64)->i64{x*2}\n");
    s.put("c/adapter/Cargo.toml","[package]\nname='score-adapter'\nversion='0.1.0'\nedition='2021'\n[lib]\ncrate-type=['cdylib']\n[dependencies]\nscore-core={path='../lib'}\n[workspace]\n");
    s.put(
        "c/adapter/src/lib.rs",
        "#[no_mangle]\npub extern \"C\" fn score(x:i64)->i64{score_core::score(x)}\n",
    );
    s.put(
        "c/exports.json",
        r#"[{"name":"score","symbol":"score","lane":"i64","arity":1}]"#,
    );
    s.put(
        "c/main.mika",
        "import { score } from @cargo/score-core\nfunc main(){println(score(21))}\n",
    );
    s.put(
        "c/other.mika",
        "import { score } from @cargo/other\nfunc main(){println(score(21))}\n",
    );
    let locked = Command::new("cargo")
        .current_dir(s.0.join("c/adapter"))
        .env("CARGO_HOME", s.0.join("cargo-home"))
        .args(["generate-lockfile", "--offline"])
        .status()
        .unwrap();
    assert!(locked.success());
    s.refused(&["run", "--trust", "c/other.mika"], "does not depend on");
    assert_eq!(s.ok(&["run", "--trust", "c/main.mika"]), "42\n");
}
