use std::{fs, path::PathBuf, process::Command};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
#[cfg(target_arch = "x86_64")]
fn repr_layout_matches_actual_rust_size_alignment_and_offsets() {
    let dir = std::env::temp_dir().join(format!("mikasa-repr-rust-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let f = Fixture(dir);
    fs::write(
        f.0.join("properties.kson"),
        "name = 'mikasa_repr_fixture'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    let source = format!(
        "#[repr(u8)] enum State {{ Ready = 7, Running = 200 }}\n#[repr(C)] struct Narrow {{ a:u8, b:u32 }}\n{}",
        include_str!("../examples/native/repr_layout.mika")
    );
    fs::write(f.0.join("main.mika"), source).unwrap();
    let cli = env!("CARGO_BIN_EXE_mikasa");
    let out = Command::new(cli)
        .current_dir(&f.0)
        .args(["check", "main.mika"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let out = Command::new(cli)
        .current_dir(&f.0)
        .args(["build", "--backend", "rust", "main.mika"])
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let rust = f.0.join("dist/rust");
    let path = rust.join("src/main.rs");
    let mut emitted = fs::read_to_string(&path).unwrap();
    assert!(
        emitted.contains("#[repr(C)]") && emitted.contains("#[repr(u8)]"),
        "{emitted}"
    );
    // Independently ask Rust's real compiler for layout, including padding and
    // actual enum discriminants rather than comparing two generated constants.
    emitted.push_str(
        r#"
#[test]
fn actual_rust_layout() {
    use std::mem::{size_of, align_of, offset_of};
    assert_eq!(size_of::<Header>(), 24);
    assert_eq!(align_of::<Header>(), 8);
    assert_eq!(offset_of!(Header, count), 8);
    assert_eq!(offset_of!(Header, done), 16);
    assert_eq!(size_of::<Packed>(), 10);
    assert_eq!(align_of::<Packed>(), 1);
    assert_eq!(offset_of!(Packed, count), 1);
    assert_eq!(size_of::<Aligned>(), 32);
    assert_eq!(align_of::<Aligned>(), 32);
    assert_eq!(size_of::<Wrapped>(), 8);
    assert_eq!(align_of::<Wrapped>(), 8);
    assert_eq!(size_of::<Sample>(), 16);
    assert_eq!(offset_of!(Sample, second), 8);
    assert_eq!(size_of::<Narrow>(), 8);
    assert_eq!(align_of::<Narrow>(), 4);
    assert_eq!(offset_of!(Narrow, b), 4);
    assert_eq!(size_of::<State>(), 1);
    assert_eq!(State::Ready as u8, 7);
    assert_eq!(State::Running as u8, 200);
}
"#,
    );
    fs::write(&path, emitted).unwrap();
    for action in ["run", "test"] {
        let out = Command::new("cargo")
            .current_dir(&rust)
            .args([action, "--offline", "--quiet"])
            .env_remove("CARGO_BUILD_TARGET")
            .env("CARGO_TARGET_DIR", f.0.join("cargo-target"))
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        if action == "run" {
            assert_eq!(
                String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
                "true\n".repeat(13)
            );
        }
    }
    fs::write(
        f.0.join("bad.mika"),
        "#[repr(C, align(3))]\nstruct Bad { n:int }\nfunc main() { println(1) }",
    )
    .unwrap();
    let out = Command::new(cli)
        .current_dir(&f.0)
        .args(["check", "bad.mika"])
        .output()
        .unwrap();
    assert!(!out.status.success(), "{out:?}");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("power of two"), "{text}");
}
