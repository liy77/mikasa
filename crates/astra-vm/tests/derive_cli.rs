//! The native backend synthesizes only checked scalar Default. Rust owns
//! the broader trait system; unsupported Astra derives are never ignored.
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
fn astra_rejects_other_derives_explicitly() {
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
    for mode in [vec!["check", "--native"], vec!["build", "--native"]] {
        reject(
            astra(&mode, &path),
            "Astra native supports only #[derive(Default)]",
        );
    }
    if cfg!(feature = "jit") {
        reject(
            astra(&["jit"], &path),
            "Astra native supports only #[derive(Default)]",
        );
    }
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
        "#[derive(Default)]\nstruct Settings { retries: int, enabled: bool }\n",
    );
    let source = dir.source(
        "main.mika",
        r#"import("settings.mika")
func main() {
    settings = Settings::default()
    println(settings.retries)
    println(settings.enabled)
}
"#,
    );
    success(astra(&["check", "--native"], &source));
    success(astra(&["build", "--native"], &source));
    #[cfg(windows)]
    let image = source.with_extension("exe");
    #[cfg(not(windows))]
    let image = source.with_extension("native");
    let result = success(Command::new(image).output().unwrap());
    assert_eq!(result.stdout, b"0\nfalse\n");
    if cfg!(feature = "jit") {
        assert_eq!(success(astra(&["jit"], &source)).stdout, b"0\nfalse\n");
    }
    reject(
        astra(&["run"], &source),
        "explicit #[derive(...)] is not supported by ordinary Astra VM",
    );
}

#[test]
fn native_default_rejects_unsupported_or_conflicting_declarations_even_unused() {
    let dir = Scratch::new();
    for (index, declaration) in [
        "#[derive(Default)] struct S { value: float }",
        "#[derive(Default)] struct S { value: string }",
        "#[derive(Default)] struct S<T> { value: T }",
        "#[derive(Default)] enum S { #[default] A }",
        "#[derive(Default)] #[derive(Default)] struct S { value: int }",
        "#[derive(Default)] struct S { value: int }\nimpl S { func S default() { return S { value: 99 } } }",
    ].iter().enumerate() {
        let path = dir.source(&format!("invalid-{index}.mika"), &format!("{declaration}\nfunc main() {{ println(42) }}"));
        let output = astra(&["check","--native"], &path);
        assert!(!output.status.success(), "{declaration}: {output:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("native derive @" ), "{declaration}: {output:?}");
    }
}
