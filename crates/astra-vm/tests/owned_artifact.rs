//! Source packages are not proof objects, and never replay from the disk.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const HEADER: usize = 48;
const HEAP: &str = include_str!("../../../examples/mikasa/owned-vec.mika");

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-owned-package-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, body: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, body).unwrap();
        path
    }

    fn astra(&self, args: &[&str], file: &Path) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_astra"));
        cmd.current_dir(&self.0)
            .env("PATH", self.0.join("no-tools"))
            .env_remove("CARGO")
            .env_remove("RUSTC")
            .args(args)
            .arg(file);
        cmd.output().unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ok(out: Output) -> String {
    assert!(
        out.status.success(),
        "status {}, stdout {}, stderr {}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
    String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n")
}

fn rejected(out: Output, diagnostic: &str) {
    assert!(!out.status.success(), "{out:?}");
    assert!(out.stdout.is_empty(), "{out:?}");
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(
        error.contains(diagnostic),
        "expected {diagnostic:?}: {error}"
    );
}

fn rewrite(bytes: &[u8], edit: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut payload: Value = serde_json::from_slice(&bytes[HEADER..]).unwrap();
    edit(&mut payload);
    let payload = serde_json::to_vec(&payload).unwrap();
    let mut package = bytes[..16].to_vec();
    package.extend_from_slice(&Sha256::digest(&payload));
    package.extend(payload);
    package
}

fn edit_entry(payload: &mut Value, text: &str) {
    let entry = payload["entry"].as_str().unwrap().to_owned();
    let file = payload["files"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|file| file["path"] == entry)
        .unwrap();
    file["text"] = text.into();
}

#[test]
fn packages_original_sources_and_replays_heap_with_no_host_toolchain() {
    let d = Scratch::new();
    let entry = d.write(
        "main.mika",
        r#"
#[config(backend = "vm")]
import("./lib/math.mika")
#[config(not(backend = "vm"))]
import("./not-present.mika")
func main() {
    mut values: Vec<int> = [triple(4)]
    values.push(20)
    next = values
    println(next[0], next[1])
    drop(next)
}
"#,
    );
    let helper = d.write(
        "lib/math.mika",
        "#[needs()]\nfunc int triple(n: int) { return n * 3 }",
    );
    ok(d.astra(&["build", "--owned"], &entry));
    let artifact = entry.with_extension("ast");
    let bytes = fs::read(&artifact).unwrap();
    assert_eq!(&bytes[..8], b"ASTRABC\0");
    assert_eq!(&bytes[8..10], &3u16.to_le_bytes());
    let payload: Value = serde_json::from_slice(&bytes[HEADER..]).unwrap();
    assert_eq!(payload["entry"], "main.mika");
    assert_eq!(payload["os"], std::env::consts::OS);
    assert_eq!(payload["arch"], std::env::consts::ARCH);
    assert_eq!(payload["files"][0]["path"], "lib/math.mika");
    assert!(!std::str::from_utf8(&bytes[HEADER..])
        .unwrap()
        .contains("__astra_vec_"));
    fs::remove_file(entry).unwrap();
    fs::remove_file(helper).unwrap();
    assert_eq!(ok(d.astra(&["run", "--owned"], &artifact)), "12 20\n");

    // Neither a decoy on the disk nor the package's own SHA-256 can satisfy a
    // missing source snapshot.
    d.write(
        "lib/math.mika",
        "func int triple(n: int) { println(\"disk decoy\"); return 0 }",
    );
    assert_eq!(ok(d.astra(&["run", "--owned"], &artifact)), "12 20\n");
    let missing = rewrite(&bytes, |bundle| {
        bundle["files"].as_array_mut().unwrap().remove(0);
    });
    let missing = d.write("missing.ast", missing);
    rejected(d.astra(&["run", "--owned"], &missing), "file not found");
}

#[test]
fn tampered_and_downgraded_packages_cannot_enter_unchecked_modes() {
    let d = Scratch::new();
    let entry = d.write("main.mika", HEAP);
    ok(d.astra(&["build", "--owned"], &entry));
    let output = entry.with_extension("ast");
    let good = fs::read(&output).unwrap();
    rejected(d.astra(&["run"], &output), "requires 'run --owned'");
    assert!(ok(d.astra(&["run", "--owned"], &output)).contains("10 30"));

    let mut bad_sum = good.clone();
    bad_sum[HEADER] ^= 1;
    let bad_sum = d.write("bad-sum.ast", bad_sum);
    rejected(d.astra(&["run", "--owned"], &bad_sum), "checksum mismatch");
    for version in [1_u16, 2] {
        let mut downgrade = good.clone();
        downgrade[8..10].copy_from_slice(&version.to_le_bytes());
        let downgrade = d.write("downgraded.ast", downgrade);
        rejected(d.astra(&["run"], &downgrade), "requires 'run --owned'");
        rejected(
            d.astra(&["run", "--owned"], &downgrade),
            "checked ownership bytecode artifact",
        );
    }
    let no_magic = d.write("no-magic.ast", "func main() { println(62) }");
    rejected(d.astra(&["run", "--owned"], &no_magic), "magic missing");

    for (program, error) in [
        (
            "func main() { v: Vec<int> = [1]; w = v; println(v.len()); drop(w) }",
            "moved",
        ),
        (
            "func main() { v: Vec<int> = [1]; println(__astra_vec_get(1, 0)); drop(v) }",
            "reserved compiler vector operation",
        ),
        (
            "#[needs()]\nfunc main() { println(7) }",
            "requires capability io",
        ),
    ] {
        let forged = rewrite(&good, |payload| edit_entry(payload, program));
        let forged = d.write("rehashed.ast", forged);
        rejected(d.astra(&["run", "--owned"], &forged), error);
        rejected(d.astra(&["check", "--owned"], &forged), error);
    }
    let malformed = rewrite(&good, |payload| {
        payload["files"][0]["path"] = "../escape.mika".into();
    });
    let malformed = d.write("path-traversal.ast", malformed);
    rejected(
        d.astra(&["run", "--owned"], &malformed),
        "relative .mika/.crs",
    );
    let deep = format!(
        "func main() {{ println({}1{}) }}",
        "(".repeat(66),
        ")".repeat(66)
    );
    let forged = rewrite(&good, |payload| edit_entry(payload, &deep));
    let forged = d.write("deep.ast", forged);
    rejected(d.astra(&["run", "--owned"], &forged), "source nesting");
}

#[test]
fn building_invalid_ownership_leaves_previous_output_and_plain_ast_works() {
    let d = Scratch::new();
    let source = d.write(
        "broken.mika",
        "func main() { v: Vec<int> = [1]; next = v; v.len(); drop(next) }",
    );
    let prior = d.write("broken.ast", b"previous output");
    rejected(d.astra(&["build", "--owned"], &source), "moved");
    assert_eq!(fs::read(prior).unwrap(), b"previous output");

    let plain = d.write("ordinary.mika", "func main() { println(42) }");
    ok(d.astra(&["build"], &plain));
    let artifact = plain.with_extension("ast");
    assert_eq!(ok(d.astra(&["run"], &artifact)), "42\n");
    rejected(
        d.astra(&["run", "--owned"], &artifact),
        "checked ownership bytecode artifact",
    );
}

#[test]
fn check_owned_verifies_source_and_package_but_never_executes_them() {
    let d = Scratch::new();
    let source = d.write(
        "check.mika",
        r#"func main() { v: Vec<int> = [1]; println("executed"); println(v[-1]) }"#,
    );
    let result = ok(d.astra(&["check", "--owned"], &source));
    assert!(result.contains("checked ownership:"));
    assert!(!result.contains("executed"));
    ok(d.astra(&["build", "--owned"], &source));
    let package = source.with_extension("ast");
    fs::remove_file(source).unwrap();
    let result = ok(d.astra(&["check", "--owned"], &package));
    assert!(result.contains("checked ownership:"));
    assert!(!result.contains("executed"));
    let executed = d.astra(&["run", "--owned"], &package);
    assert!(!executed.status.success());
    assert!(String::from_utf8_lossy(&executed.stdout).contains("executed"));
    assert!(String::from_utf8_lossy(&executed.stderr).contains("vector index out of bounds"));

    let plain = d.write("plain.mika", "func main() {}");
    ok(d.astra(&["build"], &plain));
    rejected(
        d.astra(&["check", "--owned"], &plain.with_extension("ast")),
        "checked ownership bytecode artifact",
    );
    for flags in [
        &["check", "--owned", "--native"][..],
        &["check", "--owned", "--target", "linux-x86_64"][..],
        &["check", "--owned", "--no-miri"][..],
        &["check", "--owned", "--locked"][..],
    ] {
        rejected(d.astra(flags, &plain), "cannot be used with");
    }
    let weak = d.write(
        "moved.mika",
        "func main() { v: Vec<int> = [1]; next = v; println(v[0]); drop(next) }",
    );
    rejected(d.astra(&["check", "--owned"], &weak), "moved");
}
