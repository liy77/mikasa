use std::{fs, path::PathBuf, process::Command};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn portable_image_fixture_runs_with_real_rust_codecs() {
    let dir = std::env::temp_dir().join(format!("mikasa-image-rust-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let f = Fixture(dir);
    fs::write(
        f.0.join("properties.kson"),
        "name = 'mikasa_image_rust'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/native/image_manipulation.mika"),
    )
    .unwrap();
    let cli = env!("CARGO_BIN_EXE_mikasa");
    let checked = Command::new(cli)
        .current_dir(&f.0)
        .args(["check", "main.mika"])
        .output()
        .unwrap();
    assert!(checked.status.success(), "{checked:?}");
    fs::write(
        f.0.join("bad.mika"),
        "import { Iamge } from @image\nfunc main() { println(1) }\n",
    )
    .unwrap();
    let checked = Command::new(cli)
        .current_dir(&f.0)
        .args(["check", "bad.mika"])
        .output()
        .unwrap();
    assert!(!checked.status.success(), "{checked:?}");
    let diagnostics = format!(
        "{}{}",
        String::from_utf8_lossy(&checked.stdout),
        String::from_utf8_lossy(&checked.stderr)
    );
    assert!(
        diagnostics.contains("did you mean") && diagnostics.contains("Image"),
        "{diagnostics}"
    );
    fs::remove_file(f.0.join("bad.mika")).unwrap();
    // The explicit Rust backend is required by the native-first CLI.
    let out = Command::new(cli)
        .args(["build", "--help"])
        .output()
        .unwrap();
    let mut args = vec!["build"];
    if String::from_utf8_lossy(&out.stdout).contains("--backend") {
        args.extend(["--backend", "rust"]);
    }
    args.push("main.mika");
    let out = Command::new(cli)
        .current_dir(&f.0)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let rust = f.0.join("dist/rust");
    let manifest = fs::read_to_string(rust.join("__mikasa__/std/native_image/Cargo.toml")).unwrap();
    assert!(
        manifest.contains("image")
            && manifest.contains("jpeg")
            && manifest.contains("png")
            && manifest.contains("bmp")
            && manifest.contains("webp")
            && manifest.contains("gif"),
        "{manifest}"
    );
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
        "true\n".repeat(21)
    );
    assert!(fs::read(rust.join("mikasa-image-fixture.png"))
        .unwrap()
        .starts_with(b"\x89PNG\r\n\x1a\n"));
    assert!(fs::read(rust.join("mikasa-image-fixture.jpg"))
        .unwrap()
        .starts_with(&[255, 216]));
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/native/image_advanced.mika"),
    )
    .unwrap();
    let checked = Command::new(cli)
        .current_dir(&f.0)
        .args(["check", "main.mika"])
        .output()
        .unwrap();
    assert!(checked.status.success(), "{checked:?}");
    #[allow(unused_mut)]
    let mut modes: Vec<&[&str]> = vec![
        &["run", "--backend", "vm", "main.mika"],
        &["run", "--backend", "vm", "--owned", "main.mika"],
    ];
    #[cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
    modes.push(&["run", "--services", "main.mika"]);
    for mode in modes {
        let out = Command::new(cli)
            .current_dir(&f.0)
            .args(mode)
            .output()
            .unwrap();
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(30),
            "{mode:?}"
        );
        for (name, sig) in [
            ("image-advanced.bmp", &b"BM"[..]),
            ("image-advanced.webp", &b"RIFF"[..]),
            ("image-advanced.gif", &b"GIF"[..]),
        ] {
            let path = f.0.join(name);
            assert!(fs::read(&path).unwrap().starts_with(sig));
            fs::remove_file(path).unwrap();
        }
    }
    let out = Command::new(cli)
        .current_dir(&f.0)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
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
        "true\n".repeat(30)
    );
    for (name, sig) in [
        ("image-advanced.bmp", &b"BM"[..]),
        ("image-advanced.webp", &b"RIFF"[..]),
        ("image-advanced.gif", &b"GIF"[..]),
    ] {
        assert!(fs::read(rust.join(name)).unwrap().starts_with(sig));
    }
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/native/image_codecs.mika"),
    )
    .unwrap();
    let out = Command::new(cli)
        .current_dir(&f.0)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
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
        "true\n".repeat(25)
    );
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/native/image_bitmap.mika"),
    )
    .unwrap();
    let out = Command::new(cli)
        .current_dir(&f.0)
        .env("CARGO_NET_OFFLINE", "true")
        .env_remove("CFORGE_TARGET")
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--backend", "rust", "main.mika"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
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
        "true\n".repeat(30)
    );
    assert!(fs::read(rust.join("bitmap-fixture.bmp"))
        .unwrap()
        .starts_with(b"BM"));
    assert!(fs::read(rust.join("bitmap-fixture.png"))
        .unwrap()
        .starts_with(b"\x89PNG\r\n\x1a\n"));
}
