// Same source, actual VM/owned/AOT/JIT/generated Rust entry points with a bounded
// native host protocol test double. This is not a visual renderer assertion.
#[path = "common/hosted_native.rs"]
mod hosted_native;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn test_run(root: &Path, binary: &Path, mode: &str, source: &str, expected: usize) {
    let folder = root.join(mode);
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("main.mika"), source).unwrap();
    fs::write(
        folder.join("named.mui"),
        "mut count = signal(4)\nmut caption = signal(\"hello\")\n",
    )
    .unwrap();
    fs::write(
        folder.join("properties.kson"),
        "name='mikasa_uikit_signal_portable_fixture'\nversion='0.1.0'\nedition=2021\n",
    )
    .unwrap();
    for args in [
        vec!["run", "--backend", "vm"],
        vec!["run", "--backend", "vm", "--owned"],
        vec!["run", "--services"],
        vec!["build", "--backend", "rust"],
        #[cfg(feature = "jit")]
        vec!["jit"],
    ] {
        let configure = |c: &mut Command| {
            c.current_dir(&folder)
                .env_remove("CFORGE_TARGET")
                .env_remove("CARGO_BUILD_TARGET")
                .env("CARGO_NET_OFFLINE", "true")
                .env("MUI_SIGNAL_HOST_BIN", binary)
                .env("MIKASA_SIGNAL_TEST_PROTOCOL", mode);
        };
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mikasa"));
        configure(&mut cmd);
        let mut out = cmd.args(&args).arg("main.mika").output().unwrap();
        if args.as_slice() == ["run", "--services"] && !hosted_native::supported() {
            hosted_native::assert_unavailable(&out);
            continue;
        }
        if args[0] == "build" && out.status.success() {
            let mut c = Command::new("cargo");
            configure(&mut c);
            out = c
                .args([
                    "run",
                    "--manifest-path",
                    "dist/rust/Cargo.toml",
                    "--offline",
                    "--quiet",
                ])
                .env("CARGO_TARGET_DIR", root.join("cargo-target"))
                .output()
                .unwrap();
        }
        assert!(out.status.success(), "{mode} {args:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(expected),
            "{mode} {args:?}"
        );
    }
}
#[test]
fn normal_signal_bridge_uses_same_source_on_backends() {
    let root =
        Scratch(env::temp_dir().join(format!("uikit-signal-cross-backend-{}", std::process::id())));
    fs::create_dir(&root.0).unwrap();
    let source = root.0.join("host.rs");
    let binary = root.0.join(format!("host{}", env::consts::EXE_SUFFIX));
    fs::write(
        &source,
        include_str!("../crates/astra-vm/tests/fixtures/uikit_signal_fixture.rs"),
    )
    .unwrap();
    let out = Command::new("rustc")
        .args(["--edition=2021"])
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    test_run(
        &root.0,
        &binary,
        "numeric",
        include_str!("fixtures/uikit_signal_portable.mika"),
        29,
    );
    let named = include_str!("fixtures/uikit_named_signal_portable.mika")
        .replace("LONG_PAYLOAD", &"a".repeat(4096));
    test_run(&root.0, &binary, "named", &named, 26);
    // Old renderer announces v1 but cannot acknowledge requested string or
    // named-string capabilities. A strict show() must fail, no fallback.
    for (mode, source, expected) in [
        (
            "no-string",
            r#"import { Window } from @uikit
func main() {
    w=Window::new("Signal transport",400,300)
    w.signal_slider(1,-8,8,4)
    w.signal_int(2,-2147483648)
    w.signal_string(4,"é")
    println(w.show()<0)
    w.close()
    return
}"#,
            1,
        ),
        (
            "named-int-only",
            r#"import { Window } from @uikit
func main() {
    w=Window::open_mui("named.mui")
    println(w.show()<0)
    w.close()
    return
}"#,
            1,
        ),
    ] {
        test_run(&root.0, &binary, mode, source, expected);
    }
}
