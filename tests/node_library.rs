//! Actual Node-API export via the public Mikasa CLI, with runtime consumers.
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mikasa-js-lib-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn mikasa(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}
fn installed(runtime: &str) -> bool {
    Command::new(runtime)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}
fn run(runtime: &str, dir: &Path, file: &str) -> String {
    let mut command = Command::new(runtime);
    command.current_dir(dir).env("RUST_BACKTRACE", "0");
    if runtime == "deno" {
        command.args([
            "run",
            "--allow-read",
            "--allow-ffi",
            "--no-prompt",
            "--cached-only",
        ]);
    }
    command.arg(file);
    success(command.output().unwrap())
}
const EXPORTS: &str = "add,divide,unsigned_identity,small,scale,single,invert,echo,greet,noop";

#[test]
fn node_api_addon_is_a_real_library_and_calls_compiled_mikasa() {
    let fixture = Fixture::new();
    fs::write(
        fixture.0.join("math.mika"),
        include_str!("../examples/mikasa/js-lib/math.mika"),
    )
    .unwrap();
    let output = success(fixture.mikasa(&["js-lib", "math.mika", "--export", EXPORTS]));
    assert!(output.contains("math.node") && output.contains("math.d.mts"));
    let dir = fixture.0.join("dist/js/math");
    let binary = fs::read(dir.join("math.node")).unwrap();
    if cfg!(windows) {
        assert!(binary.starts_with(b"MZ"));
    }
    if cfg!(target_os = "linux") {
        assert!(binary.starts_with(b"\x7fELF"));
        assert_eq!(&binary[16..18], &3u16.to_le_bytes());
    }
    let esm = fs::read_to_string(dir.join("math.mjs")).unwrap();
    assert!(esm.contains("@ts-self-types=\"./math.d.mts\""));
    let types = fs::read_to_string(dir.join("math.d.mts")).unwrap();
    assert!(
        types.contains("number | bigint") && types.contains("string") && types.contains("boolean")
    );
    fs::write(
        dir.join("client.cjs"),
        include_str!("../examples/mikasa/js-lib/client.cjs"),
    )
    .unwrap();
    fs::write(
        dir.join("client.ts"),
        include_str!("../examples/mikasa/js-lib/client.ts"),
    )
    .unwrap();
    // The JS/ESM wrapper reaches the same .node binary, never invokes a process.
    fs::write(dir.join("client.mjs"),"import assert from 'node:assert/strict'; import {add, greet} from './math.mjs'; assert.equal(add(20,22),42); assert.equal(greet('Mikasa'),'Hello Mikasa'); console.log('ESM checks passed');").unwrap();
    let mut tested = 0;
    for runtime in ["node", "bun", "deno"] {
        if !installed(runtime) {
            eprintln!("{runtime} not installed; addon still built and inspected");
            continue;
        }
        tested += 1;
        assert!(
            run(runtime, &dir, "client.cjs").contains("30 checks passed"),
            "{runtime} commonjs"
        );
        assert!(
            run(runtime, &dir, "client.mjs").contains("ESM checks passed"),
            "{runtime} esm"
        );
        // Bun/Deno run TypeScript directly. Node 22.18+ strips erasable type
        // annotations by default; older Node still exercises CommonJS and ESM.
        let ts = if runtime == "node" {
            let version = success(Command::new(runtime).arg("--version").output().unwrap());
            let mut parts = version.trim().trim_start_matches('v').split('.');
            let major = parts
                .next()
                .and_then(|p| p.parse::<u32>().ok())
                .unwrap_or(0);
            let minor = parts
                .next()
                .and_then(|p| p.parse::<u32>().ok())
                .unwrap_or(0);
            major > 22 || (major == 22 && minor >= 18)
        } else {
            true
        };
        if ts {
            assert!(
                run(runtime, &dir, "client.ts").contains("3 checks passed"),
                "{runtime} TypeScript"
            );
        }

        if runtime == "deno" {
            fs::write(dir.join("typed-valid.ts"),"import {add,greet} from './math.mjs'; const n: number|bigint=add(20,22); const text: string=greet('Mikasa'); console.log(n,text);").unwrap();
            fs::write(
                dir.join("typed-invalid.ts"),
                "import {add,greet} from './math.mjs'; const n: string=add(20,22); greet(123);",
            )
            .unwrap();
            let check = |file: &str| {
                Command::new("deno")
                    .current_dir(&dir)
                    .args([
                        "check",
                        "--no-npm",
                        "--no-remote",
                        "--no-config",
                        "--no-lock",
                        file,
                    ])
                    .output()
                    .unwrap()
            };
            success(check("typed-valid.ts"));
            let invalid = check("typed-invalid.ts");
            assert!(!invalid.status.success());
            let error = String::from_utf8_lossy(&invalid.stderr);
            assert!(
                error.contains("TS2322") && error.contains("TS2345"),
                "{error}"
            );
        }
    }
    assert!(
        tested > 0 || std::env::var_os("MIKASA_REQUIRE_NODE_API_RUNTIME").is_none(),
        "no Node-API runtime available"
    );
}

#[test]
fn node_api_export_rejects_unchecked_or_unsupported_interfaces() {
    let fixture = Fixture::new();
    for (source, exports, expected) in [
        (
            "func int add(a:int,b:int){return a+b}",
            "add",
            "requires an explicit",
        ),
        (
            "#[needs()]\nfunc int f(x:&int){return 1}",
            "f",
            "fixed scalar signature",
        ),
        ("#[needs()]\nfunc int f(){return 1}", "f,f", "duplicate"),
        (
            "#[needs()]\nfunc int f(){return 1}",
            "missing",
            "no top-level function",
        ),
        (
            "#[needs()]\nfunc void f(){println(1)}",
            "f",
            "requires capability io",
        ),
    ] {
        fs::write(fixture.0.join("bad.mika"), source).unwrap();
        let output = fixture.mikasa(&["js-lib", "bad.mika", "--export", exports]);
        assert!(!output.status.success());
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{:?}",
            output
        );
        assert!(!fixture.0.join("dist").exists());
    }
}
