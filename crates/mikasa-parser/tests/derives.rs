//! Exercise real Rust trait implementations, not just their emitted spelling.
use std::{fs, process::Command};

fn transpile(source: &str) -> String {
    mikasa_parser::transpile_source(source)
}

fn compile_and_run(source: &str, label: &str, probe: &str) {
    let generated = transpile(source);
    let dir = std::env::temp_dir().join(format!("mikasa-derive-{}-{label}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let rust = dir.join("main.rs");
    let exe = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    fs::write(&rust, format!("{generated}\n{probe}")).unwrap();
    let compile = Command::new("rustc")
        .args(["--edition", "2021", "--test"])
        .arg(&rust)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}\n{generated}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let result = Command::new(&exe).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    let compile = Command::new("rustc")
        .args(["--edition", "2021"])
        .arg(&rust)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{generated}\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let result = Command::new(&exe).output().unwrap();
    assert!(result.status.success(), "{result:?}");
    if label == "key" {
        assert_eq!(result.stdout, b"0\n");
    }
    for file in [rust, exe, dir.join("probe.pdb")] {
        let _ = fs::remove_file(file);
    }
    fs::remove_dir(&dir).unwrap();
}

#[test]
fn ordinary_public_struct_has_real_builtin_trait_implementations() {
    compile_and_run(
        "#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]\n\
         pub struct Key { value: int }\n\
         func main() {\n\
             key = Key::default()\n\
             copy = key.clone()\n\
             println(copy.value)\n\
         }",
        "key",
        r#"#[test] fn real_traits() {
            use std::collections::{HashSet, BTreeSet};
            let one = Key { value: 1 };
            let two = Key { value: 2 };
            let copied = one;
            assert_eq!(one, copied.clone());
            assert!(one < two);
            assert_eq!(Key::default().value, 0);
            assert_eq!(format!("{:?}", one), "Key { value: 1 }");
            let hashed = HashSet::from([one, two, copied]);
            assert_eq!(hashed.len(), 2);
            let sorted = BTreeSet::from([two, one]);
            assert_eq!(sorted.into_iter().next(), Some(one));
        }"#,
    );
}

#[test]
fn generic_struct_enum_and_inline_class_derive_real_traits() {
    compile_and_run(
        r#"#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Generic<T> { value: T }
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Event<T> { Item(T), Empty }
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
enum Signal { #[default] Idle, Ready(int) }
#[derive(Debug, Clone, PartialEq, Eq, Default)]
class Boxed {
    value: int
    Boxed(value: int) { self.value = value }
    int get(self) { return self.value }
}
func main() {}"#,
        "shapes",
        r#"#[test] fn real_traits() {
            let g = Generic { value: String::from("value") };
            assert_eq!(g.clone(), g);
            let e = Event::Item(String::from("owned"));
            assert_eq!(e.clone(), e);
            let mut set = std::collections::HashSet::new();
            assert!(set.insert(e.clone()));
            assert!(!set.insert(e));
            assert_eq!(Signal::default(), Signal::Idle);
            assert!(Signal::Idle < Signal::Ready(42));
            let v = Boxed::new(3);
            assert_eq!(v.clone(), v);
            assert_eq!(Boxed::default().get(), 0);
        }"#,
    );
}

#[test]
fn precise_derive_detection_and_codable_serde_composition() {
    let ordinary = transpile("#[doc = \"derive docs\"]\nstruct Thing { value: int }\n");
    assert!(
        ordinary.contains("#[derive(Clone, Copy, Debug, PartialEq)]"),
        "{ordinary}"
    );
    let value = transpile("#[derive(Debug, Clone)]\npub codable struct User { name: string }\n");
    // rustfmt may merge adjacent derive attributes, so assert the
    // implementations requested on the actual declaration, not its layout.
    let explicit: Vec<_> = value
        .lines()
        .filter_map(|line| mikasa_syntax::derives::names(line.trim()))
        .flat_map(|parsed| parsed.unwrap())
        .collect();
    assert_eq!(
        explicit,
        ["Debug", "Clone", "Serialize", "Deserialize"],
        "{value}"
    );
    let partial =
        transpile("#[derive(serde::Serialize, Debug)]\ncodable struct User { name: string }\n");
    let explicit: Vec<_> = partial
        .lines()
        .filter_map(|line| mikasa_syntax::derives::names(line.trim()))
        .flat_map(|parsed| parsed.unwrap())
        .collect();
    assert_eq!(
        explicit,
        ["serde::Serialize", "Debug", "Deserialize"],
        "{partial}"
    );
}

#[test]
fn rust_rejects_invalid_trait_bounds() {
    let generated =
        transpile("#[derive(Debug, Clone, Copy)]\nstruct Owned { value: string }\nfunc main() {}");
    let dir = std::env::temp_dir().join(format!("mikasa-derive-{}-negative", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let rust = dir.join("main.rs");
    fs::write(&rust, generated).unwrap();
    let result = Command::new("rustc")
        .args(["--edition", "2021", "--emit=metadata"])
        .arg(&rust)
        .arg("-o")
        .arg(dir.join("out.rmeta"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success(), "an owned String may not be Copy");
    assert!(
        stderr.contains("Copy") && stderr.contains("E0204"),
        "{stderr}"
    );
    fs::remove_file(rust).unwrap();
    let _ = fs::remove_file(dir.join("out.rmeta"));
    fs::remove_dir(dir).unwrap();
}
