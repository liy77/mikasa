//! Native derives run actual checked scalar record semantics; Rust owns
//! arbitrary bounds and macros, and ordinary Astra VM rejects explicit derives.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "astra-derive-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn source(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, text).unwrap();
        path
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn astra(args: &[&str], file: &PathBuf) -> Output {
    Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(args)
        .arg(file)
        .output()
        .unwrap()
}
fn reject(out: Output, message: &str) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{out:?}");
    assert!(stderr.contains(message), "{stderr}");
    assert!(out.stdout.is_empty(), "{out:?}");
}
fn success(out: Output) -> Output {
    assert!(out.status.success(), "{out:?}");
    out
}

#[test]
fn ordinary_vm_rejects_even_supported_native_derives() {
    let dir = Scratch::new();
    let path = dir.source(
        "main.mika",
        "#[derive(Default, Debug)]\nstruct S { v: int }\nfunc main() { println(7) }\n",
    );
    for mode in [vec!["run"], vec!["run", "--owned"]] {
        reject(
            astra(&mode, &path),
            "explicit #[derive(...)] is not supported by ordinary Astra VM",
        );
    }
    success(astra(
        &["check", "--native", "--target", "linux-x86_64"],
        &path,
    ));
}

#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
fn run_native(source: &PathBuf) -> Output {
    success(astra(&["check", "--native"], source));
    success(astra(&["build", "--native"], source));
    #[cfg(windows)]
    let image = source.with_extension("exe");
    #[cfg(not(windows))]
    let image = source.with_extension("native");
    success(Command::new(image).env("PATH", "").output().unwrap())
}

#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
#[test]
fn native_default_is_real_and_crosses_the_local_import_boundary() {
    let dir = Scratch::new();
    dir.source(
        "settings.mika",
        "#[derive(Default, Clone, PartialEq, Eq)]\nstruct Settings { retries: int, enabled: bool }\n",
    );
    let source = dir.source(
        "main.mika",
        r#"import("settings.mika")
func main() {
    settings = Settings::default()
    copied = settings.clone()
    println(copied.retries)
    println(copied.enabled)
    println(copied == settings)
}
"#,
    );
    let result = run_native(&source);
    assert_eq!(result.stdout, b"0\nfalse\ntrue\n");
    if cfg!(feature = "jit") {
        assert_eq!(
            success(astra(&["jit"], &source)).stdout,
            b"0\nfalse\ntrue\n"
        );
    }
    reject(
        astra(&["run"], &source),
        "explicit #[derive(...)] is not supported by ordinary Astra VM",
    );
}

#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
#[test]
fn scalar_derives_have_real_value_copy_comparison_hash_and_debug_semantics() {
    let dir = Scratch::new();
    let source = dir.source(
        "records.mika",
        r#"#[derive(Default, Clone, Copy, PartialEq, Eq)]
#[derive(PartialOrd, Ord, Hash, Debug)]
struct Key { value: int, valid: bool }
#[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
struct Entry { key: Key, rank: int }
func Key make(n: int) {
    eprintln("once")
    return Key { value: n, valid: true }
}
func main() {
    a = Key::default()
    mut b = a.clone()
    b.value = -9223372036854775807 - 1
    c = Key { value: 0, valid: true }
    d = Key { value: 9223372036854775807, valid: false }
    println(a.value, b.value)
    println(a == a, b != a, b < a, a < c, d >= c, c <= d)
    println(a.eq(a), a.ne(c), b.cmp(a), a.partial_cmp(c), d.cmp(c))
    println(a.hash(), b.hash(), c.hash(), d.hash())
    entry = Entry::default()
    mut changed = entry.copy()
    changed.rank = -7
    println(entry.key.value, entry.rank, changed.rank)
    println(changed < entry, entry > changed, changed != entry)
    println(entry.hash(), changed.hash(), entry.clone().hash())
    result = dbg(make(42))
    println(result.value)
    dbg(result)
    result.debug()
    entry.debug()
}
"#,
    );
    fn fnv(values: &[i64]) -> i64 {
        let mut hash = 2_166_136_261u32;
        for value in values {
            for byte in value.to_le_bytes() {
                hash = (hash ^ u32::from(byte)).wrapping_mul(16_777_619);
            }
        }
        i64::from(hash)
    }
    let expected = format!(
        "0 -9223372036854775808\ntrue true true true true true\ntrue true -1 -1 1\n{} {} {} {}\n0 0 -7\ntrue true true\n{} {} {}\n42\n",
        fnv(&[0, 0]), fnv(&[i64::MIN, 0]), fnv(&[0, 1]), fnv(&[i64::MAX, 0]),
        fnv(&[0, 0, 0]), fnv(&[0, 0, -7]), fnv(&[0, 0, 0]),
    );
    let result = run_native(&source);
    assert_eq!(String::from_utf8_lossy(&result.stdout), expected);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(stderr.lines().filter(|line| *line == "once").count(), 1);
    assert_eq!(stderr.matches("Key { value: 42, valid: true }").count(), 3);
    assert!(
        stderr.contains("Entry { key: Key { value: 0, valid: false }, rank: 0 }"),
        "{stderr}"
    );
    if cfg!(feature = "jit") {
        let result = success(astra(&["jit"], &source));
        assert_eq!(String::from_utf8_lossy(&result.stdout), expected);
        assert_eq!(
            String::from_utf8_lossy(&result.stderr)
                .matches("Key { value: 42, valid: true }")
                .count(),
            3
        );
    }
}

#[test]
fn native_derives_reject_unsupported_bounds_or_declarations_even_unused() {
    let dir = Scratch::new();
    for (index, declaration) in [
        "#[derive(Default)] struct S { value: float }",
        "#[derive(Clone)] struct S { value: string }",
        "#[derive(PartialEq)] struct S<T> { value: T }",
        "#[derive(Default)] enum S { #[default] A }",
        "#[derive(Default)] #[derive(Default)] struct S { value: int }",
        "#[derive(Default)] struct S { value: int }\nimpl S { func S default() { return S { value: 99 } } }",
        "#[derive(Copy)] struct S { value: int }",
        "#[derive(Eq)] struct S { value: int }",
        "#[derive(PartialOrd)] struct S { value: int }",
        "#[derive(PartialEq, Eq, Ord)] struct S { value: int }",
        "#[derive(serde::Serialize)] struct S { value: int }",
        "#[derive(Clone)] struct Inner { value: int }\n#[derive(Debug)] struct S { value: Inner }",
        "#[derive(Default)] struct S { value: S }",
        "#[derive(PartialEq)] struct S { value: int }\nimpl S { func bool eq(&self, other: S) { return true } }",
    ].iter().enumerate() {
        let path = dir.source(&format!("invalid-{index}.mika"), &format!("{declaration}\nfunc main() {{ println(42) }}"));
        let output = astra(&["check","--native","--target","linux-x86_64"], &path);
        assert!(!output.status.success(), "{declaration}: {output:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("native derive @" ), "{declaration}: {output:?}");
    }
}

#[test]
fn nominal_derive_dispatch_cannot_reinterpret_types_or_infer_missing_traits() {
    let dir = Scratch::new();
    let header = "#[derive(Clone, PartialEq, Debug)] struct A { v:int }\n#[derive(Clone, PartialEq)] struct B { v:int }\n";
    for (index, body) in [
        "a=A {v:1}; b=B {v:1}; println(a==b)",
        "a=A {v:1}; b=B {v:1}; println(a.eq(b))",
        "a=A {v:1}; b=A {v:2}; println(a<b)",
        "a=A {v:1}; println(a.hash())",
        "a=A {v:1}; b:B=dbg(a); println(b.v)",
    ]
    .iter()
    .enumerate()
    {
        let file = dir.source(
            &format!("bad-{index}.mika"),
            &format!("{header}func main() {{ {body} }}"),
        );
        let output = astra(&["check", "--native", "--target", "linux-x86_64"], &file);
        assert!(!output.status.success(), "{body}: {output:?}");
    }
}
