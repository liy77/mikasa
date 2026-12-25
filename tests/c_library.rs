//! Exercise the public command with an actual C consumer, not just text snapshots.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "mikasa-c-lib-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, file: &str, contents: &str) {
        fs::write(self.0.join(file), contents).unwrap();
    }

    fn mikasa(&self, args: &[&str]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mikasa"));
        command.args(args).current_dir(&self.0);
        #[cfg(target_os = "linux")]
        {
            // Run the build with no Cargo or rustfmt on PATH. Resolve rustup
            // first so the only tool the child needs is the actual rustc.
            static RUSTC: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
            let rustc = RUSTC.get_or_init(|| {
                let sysroot = success(
                    Command::new("rustc")
                        .args(["--print", "sysroot"])
                        .output()
                        .unwrap(),
                );
                PathBuf::from(sysroot.trim()).join("bin/rustc")
            });
            command
                .env("RUSTC", rustc)
                .env("PATH", self.0.join("empty-path"));
        }
        command.output().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(result: Output) -> String {
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn publishes_target_selected_scalar_header_and_archive() {
    let fixture = Fixture::new();
    fixture.write(
        "math.mika",
        r#"
#[config(backend = "vm")]
import { missing } from missing

#[config(backend = "rust")]
#[needs()]
func int32 add(x: int32, y: i32) { return x + y }

#[needs()]
func scale(x: f32, y: float32) -> f32 { return x * y }

#[needs()]
func void empty() {}
"#,
    );
    fixture.write(
        "mikasa.toml",
        "[project]\nentry = \"math.mika\"\n[build]\noutput_dir = \"out\"\n",
    );
    let out = success(fixture.mikasa(&["c-lib", "--export", "add,scale,empty"]));
    let dir = fixture.0.join("out/c/math");
    assert!(out.contains("math.h"));
    let header = fs::read_to_string(dir.join("math.h")).unwrap();
    assert!(header.contains("int32_t mika_math_add(int32_t arg0, int32_t arg1);"));
    assert!(header.contains("float mika_math_scale(float arg0, float arg1);"));
    assert!(header.contains("void mika_math_empty(void);"));
    assert!(header.contains("extern \"C\""));
    let archive = dir.join(if cfg!(target_env = "msvc") {
        "math.lib"
    } else {
        "libmath.a"
    });
    assert!(fs::read(archive).unwrap().starts_with(b"!<arch>\n"));
    assert!(dir.join("math.link.txt").is_file());
    assert_eq!(fs::read_dir(dir).unwrap().count(), 3);
}

#[cfg(unix)]
#[test]
fn c_and_cpp_link_and_execute_mikasa_exports() {
    let fixture = Fixture::new();
    fixture.write(
        "counter.mika",
        &format!(
            "{}{}",
            include_str!("../examples/mikasa/c-lib/counter.mika"),
            r#"
#[needs()]
func bool invert(flag: bool) { return !flag }

#[needs()]
func float weighted(x: float, y: float) { return x * y }

#[needs(io)]
func void report(value: uint8) { println(value) }

#[needs()]
func uint32 fixed() { return comptime(4294967294 + 1) }

#[needs()]
func int increment(x: int) { return x + 1 }
"#
        ),
    );
    success(fixture.mikasa(&[
        "c-lib",
        "counter.mika",
        "--name",
        "migrated",
        "--export",
        "triangular,even,invert,weighted,report,fixed,increment",
        "-o",
        "bundle",
    ]));
    let client = r#"
#include <assert.h>
#include <stdint.h>
#include "migrated.h"
#include "migrated.h"

int main(int argc, char **argv) {
    (void)argv;
    if (argc != 1) {
        mika_migrated_increment(INT64_MAX);
        return 0; // An unchecked wrap would reach this.
    }
    assert(mika_migrated_triangular(8) == INT64_C(36));
    assert(mika_migrated_triangular(-5) == 0);
    assert(mika_migrated_even(7) == 0);
    assert(mika_migrated_even(8) == 1);
    assert(mika_migrated_invert(0) == 1);
    assert(mika_migrated_invert(255) == 0);
    assert(mika_migrated_weighted(1.25, 4.0) == 5.0);
    assert(mika_migrated_fixed() == UINT32_C(4294967295));
    assert(mika_migrated_increment(INT64_C(3)) == INT64_C(4));
    mika_migrated_report(42);
    return 0;
}
"#;
    let flags = fs::read_to_string(fixture.0.join("bundle/migrated.link.txt")).unwrap();
    for (compiler, standard, source, app) in [
        ("cc", "-std=c11", "client.c", "client-c"),
        ("c++", "-std=c++17", "client.cc", "client-cpp"),
    ] {
        fixture.write(source, client);
        success(
            Command::new(compiler)
                .args([
                    standard,
                    "-Wall",
                    "-Wextra",
                    "-Werror",
                    "-I",
                    "bundle",
                    source,
                    "bundle/libmigrated.a",
                ])
                .args(flags.split_whitespace())
                .args(["-o", app])
                .current_dir(&fixture.0)
                .output()
                .unwrap(),
        );
        assert_eq!(
            success(Command::new(fixture.0.join(app)).output().unwrap()),
            "42\n"
        );
    }
    // Disable core dumps for this intentionally aborting child only.
    let overflow = Command::new("sh")
        .args(["-c", "ulimit -c 0; exec ./client-c overflow"])
        .current_dir(&fixture.0)
        .output()
        .unwrap();
    assert!(!overflow.status.success());
    assert!(String::from_utf8_lossy(&overflow.stderr).contains("overflow"));
}

#[test]
fn failed_rust_type_check_preserves_previous_artifacts() {
    let fixture = Fixture::new();
    let args = ["c-lib", "math.mika", "--export", "f"];
    fixture.write("math.mika", "#[needs()]\nfunc int f() { return 1 }\n");
    success(fixture.mikasa(&args));
    let output = fixture.0.join("dist/c/math");
    let snapshot = || {
        let mut files: Vec<_> = fs::read_dir(&output)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                (entry.file_name(), fs::read(entry.path()).unwrap())
            })
            .collect();
        files.sort();
        files
    };
    let first = snapshot();
    fixture.write("math.mika", "#[needs()]\nfunc int f() { return true }\n");
    let failure = fixture.mikasa(&args);
    assert!(!failure.status.success(), "{failure:?}");
    assert!(String::from_utf8_lossy(&failure.stderr).contains("mismatched types"));
    assert_eq!(first, snapshot());
    fixture.write("math.mika", "#[needs()]\nfunc bool f() { return true }\n");
    success(fixture.mikasa(&args));
    assert!(fs::read_to_string(output.join("math.h"))
        .unwrap()
        .contains("uint8_t mika_math_f(void);"));
}

#[test]
fn rejects_unsafe_or_unchecked_interfaces_before_publishing() {
    let fixture = Fixture::new();
    for (code, symbol, error) in [
        ("func int f(x: int) { return x }", "f", "explicit #[needs"),
        (
            "#[needs()]\nfunc int f(x: int) { return x }",
            "missing",
            "no top-level function",
        ),
        (
            "#[needs()]\nfunc int f(x: int) { return x }",
            "f,f",
            "duplicate C export",
        ),
        (
            "#[needs()]\nfunc int f(x: int) { return x }",
            "f;injection",
            "invalid C export name",
        ),
        (
            "#[needs()]\nfunc string f() { return \"no\" }",
            "f",
            "unsupported C return type",
        ),
        (
            "#[needs()]\nfunc int f(x: usize) { return 3 }",
            "f",
            "unsupported C parameter type",
        ),
        (
            "#[needs()]\nfunc int f(x: &int) { return 3 }",
            "f",
            "fixed scalar signature",
        ),
        (
            "#[needs()]\nfunc void f() { println(5) }",
            "f",
            "requires capability io",
        ),
        (
            "#[needs()]\nfunc int f() { return unknown() }",
            "f",
            "unknown or opaque call",
        ),
        (
            "#[needs()]\nfunc void f() {}\nunsafe func g() {}",
            "f",
            "only safe top-level functions",
        ),
        (
            "import { external } from foreign\n#[needs()]\nfunc void f() {}",
            "f",
            "imports and other items are not supported",
        ),
    ] {
        fixture.write("math.mika", code);
        let result = fixture.mikasa(&["c-lib", "math.mika", "--export", symbol]);
        assert!(!result.status.success(), "{symbol}: {code}");
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            stderr.contains(error),
            "{code}\nExpected {error:?}: {stderr}"
        );
        assert!(!fixture.0.join("dist").exists(), "{code}");
    }
}

#[test]
fn explicit_c_export_can_wrap_module_private_and_crate_visible_functions() {
    let fixture = Fixture::new();
    fixture.write(
        "visibility.mika",
        r#"
#[needs()]
private func int sum(a:int,b:int){return a+b+helper()}
#[needs()]
pub(crate) func int fortyTwo(){return 42}
#[needs()]
private func int helper(){return 0}
#[needs()]
pub func int notSelected(){return 7}
"#,
    );
    success(fixture.mikasa(&["c-lib", "visibility.mika", "--export", "sum,fortyTwo"]));
    let dir = fixture.0.join("dist/c/visibility");
    let header = fs::read_to_string(dir.join("visibility.h")).unwrap();
    assert!(
        header.contains("mika_visibility_sum(") && header.contains("mika_visibility_fortyTwo(")
    );
    assert!(
        !header.contains("mika_visibility_helper")
            && !header.contains("mika_visibility_notSelected")
    );
    #[cfg(unix)]
    {
        fixture.write("client.c", "#include <assert.h>\n#include \"visibility.h\"\nint main(void){assert(mika_visibility_sum(20,22)==42);assert(mika_visibility_fortyTwo()==42);return 0;}\n");
        let flags = fs::read_to_string(dir.join("visibility.link.txt")).unwrap();
        success(
            Command::new("cc")
                .current_dir(&fixture.0)
                .args([
                    "-std=c11",
                    "-I",
                    "dist/c/visibility",
                    "client.c",
                    "dist/c/visibility/libvisibility.a",
                ])
                .args(flags.split_whitespace())
                .args(["-o", "client"])
                .output()
                .unwrap(),
        );
        success(Command::new(fixture.0.join("client")).output().unwrap());
    }
}
