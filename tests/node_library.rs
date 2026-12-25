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
        include_str!("../examples/mikasa/js-lib/math.mika").replace("#[js.export]\n", ""),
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

#[test]
fn annotated_exports_build_automatically_and_preserve_aliases() {
    let fixture = Fixture::new();
    fs::write(
        fixture.0.join("annotated.mika"),
        r#"
#[js.export]
#[needs()]
func int add(a:int,b:int){return a+b}
#[needs()]
#[js.export("greet")]
func string say(name:string){return "Hello ${name}"}
#[needs()]
func int extra(){return 42}
#[needs()]
func int private_fn(){return 7}
"#,
    )
    .unwrap();
    success(fixture.mikasa(&["check", "annotated.mika"]));
    let output = success(fixture.mikasa(&["js-lib", "annotated.mika"]));
    assert!(output.contains("annotated.node"));
    let dir = fixture.0.join("dist/js/annotated");
    let module = fs::read_to_string(dir.join("annotated.mjs")).unwrap();
    assert!(module.contains(" as add") && module.contains(" as greet"));
    assert!(
        !module.contains(" as say")
            && !module.contains(" as extra")
            && !module.contains(" as private_fn")
    );
    success(fixture.mikasa(&["build", "annotated.mika", "-o", "automatic"]));
    success(fixture.mikasa(&[
        "build",
        "annotated.mika",
        "--target",
        "napi",
        "-o",
        "explicit_target",
    ]));
    success(fixture.mikasa(&[
        "js-lib",
        "annotated.mika",
        "--export",
        "say,extra",
        "-o",
        "combined",
    ]));
    let combined = fixture.0.join("combined");
    let module = fs::read_to_string(combined.join("annotated.mjs")).unwrap();
    assert!(
        module.contains(" as greet") && module.contains(" as extra") && !module.contains(" as say")
    );
    fs::write(combined.join("check.cjs"), "const a=require('./annotated.node'); if(a.add(20,22)!==42 || a.greet('Mikasa')!=='Hello Mikasa' || a.extra()!==42 || 'say' in a || 'private_fn' in a) throw Error('bad exports'); console.log('alias checks passed');").unwrap();
    for runtime in ["node", "bun", "deno"] {
        if installed(runtime) {
            assert!(run(runtime, &combined, "check.cjs").contains("alias checks passed"));
        }
    }
    fs::write(fixture.0.join("ordinary.mika"), "#[js.export]\n#[needs()]\nfunc int add(a:int,b:int){return a+b}\nfunc main(){println(add(20,22))}").unwrap();
    // A normal entry point should execute rather than emit a Node addon.
    // The ordinary native executable backend currently targets Linux/Windows x86-64.
    // Other hosts can execute the exact same source using the explicit VM.
    let output = if cfg!(all(
        target_arch = "x86_64",
        any(target_os = "linux", windows)
    )) {
        success(fixture.mikasa(&["run", "ordinary.mika"]))
    } else {
        success(fixture.mikasa(&["run", "--backend", "vm", "ordinary.mika"]))
    };
    assert!(output.contains("42"));
}

#[test]
fn invalid_export_annotations_fail_check_and_build() {
    let fixture = Fixture::new();
    for (source, expected) in [
        ("#[js.export(123)]\n#[needs()]\nfunc int f(){return 1}", "expected #[js.export]"),
        ("#[js.export]\nfunc int f(){return 1}", "explicit #[needs"),
        ("#[js.export]\n#[js.export(\"a\")]\n#[needs()]\nfunc int f(){return 1}", "only one"),
        ("#[js.export(\"a\")]\n#[needs()]\nfunc int f(){return 1}\n#[js.export(\"a\")]\n#[needs()]\nfunc int g(){return 1}", "duplicate JavaScript export name"),
        ("#[js.export(\"default\")]\n#[needs()]\nfunc int f(){return 1}", "reserved"),
        ("#[js.export]\n#[needs()]\nfunc int f(x:&int){return 1}", "fixed scalar signature"),
        ("func main(){\n#[js.export]\nfunc int f(){return 1}\n}", "top-level function"),
    ] {
        fs::write(fixture.0.join("invalid.mika"), source).unwrap();
        for command in ["check","js-lib"] {
            let output = fixture.mikasa(&[command,"invalid.mika"]);
            let combined = format!("{} {}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
            assert!(!output.status.success() && combined.contains(expected), "{command}: {combined}");
        }
    }
    fs::write(fixture.0.join("invalid.mika"), "#[js.export(\"extra\")]\n#[needs()]\nfunc int f(){return 1}\n#[needs()]\nfunc int extra(){return 2}").unwrap();
    let output = fixture.mikasa(&["js-lib", "invalid.mika", "--export", "extra"]);
    assert!(
        !output.status.success() && String::from_utf8_lossy(&output.stderr).contains("duplicate")
    );
    assert!(!fixture.0.join("dist").exists());
}

#[test]
fn explicit_js_exports_can_wrap_restricted_module_visibility_without_exporting_helpers() {
    let fixture = Fixture::new();
    fs::write(
        fixture.0.join("visibility.mika"),
        r#"#[js.export("sum")]
#[needs()]
private func int add(a:int,b:int){return a+b+helper()}
#[js.export]
#[needs()]
pub(crate) func int fortyTwo(){return 42}
#[needs()]
private func int helper(){return 0}
#[needs()]
pub func int notSelected(){return 7}
"#,
    )
    .unwrap();
    success(fixture.mikasa(&["check", "visibility.mika"]));
    success(fixture.mikasa(&["js-lib", "visibility.mika"]));
    let dir = fixture.0.join("dist/js/visibility");
    let module = fs::read_to_string(dir.join("visibility.mjs")).unwrap();
    assert!(module.contains(" as sum") && module.contains(" as fortyTwo"));
    assert!(
        !module.contains(" as add")
            && !module.contains(" as helper")
            && !module.contains(" as notSelected")
    );
    if installed("node") {
        fs::write(dir.join("verify.cjs"),"const a=require('./visibility.node'); if(a.sum(20,22)!==42 || a.fortyTwo()!==42 || Object.keys(a).sort().join(',')!=='fortyTwo,sum') throw Error('wrong exports'); console.log('42');").unwrap();
        assert_eq!(run("node", &dir, "verify.cjs"), "42\n");
    }
}
