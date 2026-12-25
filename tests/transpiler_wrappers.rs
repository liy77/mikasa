use std::{fs, path::PathBuf, process::Command};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn rust_wrapper_storage_and_transform_are_real() {
    let dir = std::env::temp_dir().join(format!("mikasa-wrappers-rust-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let f = Fixture(dir);
    fs::write(
        f.0.join("properties.kson"),
        "name = 'mikasa_wrappers_rust'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/native/property_wrappers.mika"),
    )
    .unwrap();
    let cli = env!("CARGO_BIN_EXE_mikasa");
    let out = Command::new(cli)
        .current_dir(&f.0)
        .args(["check", "main.mika"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let out = Command::new(cli)
        .current_dir(&f.0)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let rust = f.0.join("dist/rust");
    let out = Command::new("cargo")
        .current_dir(&rust)
        .args(["run", "--offline", "--quiet"])
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_TARGET_DIR", f.0.join("cargo-target"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        "true\n".repeat(15)
    );
    for (bad,reason) in [("struct T { @Clmped(0,2) value: int }\nfunc main() {}", "did you mean"),("@propertyWrapper(class) func int Only(value: int) { return value }\nstruct T { @Only value: int }\nfunc main() {}", "cannot target"),("struct T { @Clamped(0,2) value: int }\nfunc main() {\n t = T { value: 1 }\n x = &mut t.value\n}", "reference")]{fs::write(f.0.join("bad.mika"),bad).unwrap();let out=Command::new(cli).current_dir(&f.0).args(["check","bad.mika"]).output().unwrap();assert!(!out.status.success(),"{out:?}");let diag=format!("{}{}",String::from_utf8_lossy(&out.stdout),String::from_utf8_lossy(&out.stderr));assert!(diag.contains(reason),"{diag}");}
}
