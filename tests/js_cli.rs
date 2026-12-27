//! Real Node.js integration exercises the same source on each available backend.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mikasa-js-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn mikasa(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mikasa"))
        .current_dir(dir)
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(args)
        .output()
        .unwrap()
}

fn ok(result: Output) -> String {
    assert!(
        result.status.success(),
        "status={:?}\nstdout={}\nstderr={}",
        result.status,
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

fn node_path() -> Option<String> {
    let result = Command::new("node")
        .args(["-p", "process.execPath"])
        .output()
        .ok()?;
    if !result.status.success() {
        return None;
    }
    let path = String::from_utf8(result.stdout)
        .ok()?
        .trim()
        .replace('\\', "/");
    if !Path::new(&path).is_absolute() {
        return None;
    }
    Some(path)
}

const SOURCE: &str = r#"
import { JavaScript, JsResult } from @js

func main() {
    bad = JavaScript::with_executable("unknown-runtime")
    println(!bad.valid())
    invalid = bad.eval("42",5000)
    println(invalid.status() == -1)

    selected = JavaScript::with_executable(__NODE_EXECUTABLE__)
    discovered = JavaScript::with_executable("node")
    println(selected.valid() && discovered.valid() && discovered.runtime_name() == "node")
    selected.close()
    js = discovered
    arg = js.eval_with_arg("process.stdout.write(process.argv[1]);process.stderr.write('err');","a & b | c",5000)
    println(arg.valid() && arg.status() == 0 && arg.stdout_text_status() == 0 && arg.stdout_text() == "a & b | c" && arg.stderr_text() == "err")
    println(arg.close() == 0 && !arg.valid())

    file = js.run_file(__SCRIPT_FILE__,"a && b | c",5000)
    println(file.status() == 0 && file.stdout_text() == "a && b | c")
    file.close()

    value = js.eval_json("({sum:input.a+input.b,name:input.name})","{\"a\":12,\"b\":30,\"name\":\"acao\"}",5000)
    println(value.status() == 0 && value.stdout_text() == "{\"sum\":42,\"name\":\"acao\"}")
    value.close()

    binary = js.eval_bytes("process.stdout.write(require('node:fs').readFileSync(0));process.stderr.write(Buffer.from([255]));",[0,255,42],5000)
    bytes = binary.stdout_bytes(0,3).unwrap()
    err = binary.stderr_bytes(0,1).unwrap()
    println(binary.status() == 0 && bytes[0] == 0 && bytes[1] == 255 && bytes[2] == 42 && err[0] == 255)
    println(binary.stderr_text_status() == -10)
    binary.close()

    failed = js.eval("process.exit(23)",5000)
    println(failed.valid() && failed.status() == 23)
    failed.close()

    timeout = js.eval("while(true){}",100)
    println(!timeout.valid() && timeout.status() == -8)
    badByte = js.eval_bytes("process.exit(77)",[-1],5000)
    println(!badByte.valid() && badByte.status() == -1)

    long = js.eval("process.stdout.write(Buffer.alloc(32769,65))",5000)
    tail = long.stdout_bytes(32760,16).unwrap()
    println(long.status() == 0 && long.stdout_len() == 32769 && long.stdout_text_status() == -9 && tail.len() == 9 && tail[0] == 65)
    long.close()

    println(js.close() == 0 && !js.valid())
}
"#;
const EXPECTED: &str =
    "true\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\ntrue\n";

#[test]
fn node_adapter_runs_real_javascript_on_available_backends() {
    let Some(node) = node_path() else {
        eprintln!("skipping Node.js runtime integration: node is not installed");
        return;
    };
    let dir = Scratch::new();
    let literal = serde_json::to_string(&node).unwrap();
    let source_path = serde_json::to_string(
        &dir.0
            .join("script file.cjs")
            .to_string_lossy()
            .replace('\\', "/"),
    )
    .unwrap();
    let source = SOURCE
        .replace("__NODE_EXECUTABLE__", &literal)
        .replace("__SCRIPT_FILE__", &source_path);
    fs::write(dir.0.join("main.mika"), source).unwrap();
    fs::write(
        dir.0.join("script file.cjs"),
        "process.stdout.write(process.argv[2]);",
    )
    .unwrap();
    fs::write(
        dir.0.join("properties.kson"),
        "name='mikasa_js_cli'\nversion='0.1.0'\nedition=2021\n",
    )
    .unwrap();

    ok(mikasa(&dir.0, &["check", "main.mika"]));
    assert_eq!(ok(mikasa(&dir.0, &["run", "--backend", "vm"])), EXPECTED);
    assert_eq!(
        ok(mikasa(&dir.0, &["run", "--backend", "vm", "--owned"])),
        EXPECTED
    );
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    assert_eq!(ok(mikasa(&dir.0, &["run", "--services"])), EXPECTED);
    #[cfg(feature = "jit")]
    assert_eq!(ok(mikasa(&dir.0, &["run", "--backend", "jit"])), EXPECTED);

    ok(mikasa(&dir.0, &["build", "--backend", "rust"]));
    assert_eq!(
        ok(Command::new("cargo")
            .args(["run", "--offline", "--quiet"])
            .current_dir(dir.0.join("dist/rust"))
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_NET_OFFLINE", "true")
            .env("CARGO_TARGET_DIR", dir.0.join("rust-target"))
            .output()
            .unwrap()),
        EXPECTED
    );
}
