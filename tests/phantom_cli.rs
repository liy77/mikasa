//! Real compiler parity for nominal, storage-free phantom markers.
#![forbid(unsafe_code)]
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Fixture(PathBuf);
impl Fixture {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "mikasa-phantom-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        fs::write(p.join("main.mika"), source).unwrap();
        fs::write(
            p.join("properties.kson"),
            "name='phantom_fixture'\nversion='0.1.0'\nedition=2021\n",
        )
        .unwrap();
        Self(p)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&self.0)
            .env_remove("CFORGE_TARGET")
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_NET_OFFLINE", "true")
            .args(args)
            .output()
            .unwrap()
    }
    fn rust(&self, command: &str) -> Output {
        Command::new("cargo")
            .current_dir(self.0.join("dist/rust"))
            .args([command, "--offline", "--quiet"])
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_TARGET_DIR", self.0.join("target-rust"))
            .output()
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn stdout(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}
fn execute(path: &Path) -> Output {
    Command::new(path).output().unwrap()
}

#[test]
fn phantom_markers_are_real_nominal_types_in_vm_native_and_rust() {
    let f = Fixture::new(include_str!("../examples/mikasa/phantom_native.mika"));
    let expected = "42\n9\n7\n2\n";
    assert_eq!(
        stdout(f.run(&["run", "--backend", "vm", "main.mika"])),
        expected
    );
    assert_eq!(
        stdout(f.run(&["run", "--backend", "vm", "--owned", "main.mika"])),
        expected
    );
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    {
        let out = f.run(&["build", "--backend", "native", "main.mika"]);
        assert!(out.status.success(), "{out:?}");
        let executable = if cfg!(windows) {
            "dist/main.exe"
        } else {
            "dist/main.native"
        };
        assert_eq!(stdout(execute(&f.0.join(executable))), expected);
    }
    let emit = f.run(&["build", "--backend", "rust", "main.mika"]);
    assert!(emit.status.success(), "{emit:?}");
    let rust = fs::read_to_string(f.0.join("dist/rust/src/main.rs")).unwrap();
    assert!(rust.contains("PhantomData"), "{rust}");
    assert_eq!(stdout(f.rust("run")), expected);
}

#[test]
fn different_markers_are_rejected() {
    let f = Fixture::new(
        r#"struct User {}
struct Order {}
struct Id<Tag> {
    phantom Tag
    value: int
}
func int read_user(id: Id<User>) {
    return id.value
}
func main() {
    order = Id::<Order> { value: 7 }
    println(read_user(order))
}
"#,
    );
    for mode in [
        &["run", "--backend", "vm", "main.mika"][..],
        &["run", "--backend", "vm", "--owned", "main.mika"][..],
        &["check", "--backend", "native", "main.mika"][..],
    ] {
        let out = f.run(mode);
        assert!(
            !out.status.success(),
            "accepted mixed tags: {mode:?} {out:?}"
        );
        assert!(out.stdout.is_empty(), "{mode:?}: {out:?}");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!stderr.is_empty(), "{mode:?}: no diagnostic");
    }
    let emit = f.run(&["build", "--backend", "rust", "main.mika"]);
    assert!(emit.status.success(), "{emit:?}");
    let rust = f.rust("check");
    assert!(!rust.status.success(), "{rust:?}");
    assert!(
        String::from_utf8_lossy(&rust.stderr).contains("mismatched types"),
        "{rust:?}"
    );
}

#[test]
fn marker_mismatch_is_not_a_cast_or_mutable_retyping() {
    const DECL: &str =
        "struct User {}\nstruct Order {}\nstruct Id<Tag> { phantom Tag; value: int }\n";
    for body in [
        "mut id = Id::<User> { value: 3 }; id = Id::<Order> { value: 4 }; println(id.value)",
        "id: Id<User> = Id::<Order> { value: 9 }; println(id.value)",
        "raw = Id::<Order> { value: 7 }; id = raw as Id<User>; println(id.value)",
        "id = Id::<User> { value: true }; println(id.value)",
        "id = Id::<User> { value: 1 }; id.value = true; println(id.value)",
    ] {
        let f = Fixture::new(&format!("{DECL}func main() {{ {body} }}"));
        for mode in [
            &["run", "--backend", "vm", "main.mika"][..],
            &["run", "--backend", "vm", "--owned", "main.mika"][..],
            &["check", "--backend", "native", "main.mika"][..],
        ] {
            let out = f.run(mode);
            assert!(!out.status.success(), "accepted {body}: {mode:?} {out:?}");
            assert!(out.stdout.is_empty(), "{body} {mode:?}: {out:?}");
        }
    }
}

#[test]
fn ordinary_vm_does_not_accept_unresolved_generic_literals() {
    let f = Fixture::new("func main() { id = Unknown::<int> { value: 1 }; println(id.value) }");
    let out = f.run(&["run", "--backend", "vm", "main.mika"]);
    assert!(!out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("unresolved generic record literal"),
        "{out:?}"
    );
}
