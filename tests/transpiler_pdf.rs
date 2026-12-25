use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn verify_files(root: &Path) {
    for name in ["pdf-fixture.pdf", "pdf-split.pdf", "pdf-merged.pdf"] {
        let data = fs::read(root.join(name)).unwrap();
        assert!(data.starts_with(b"%PDF-1.7") && data.windows(5).any(|w| w == b"%%EOF"));
    }
}
#[test]
fn public_pdf_class_runs_in_rust_and_native() {
    let dir = std::env::temp_dir().join(format!("mikasa-pdf-rust-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let f = Fixture(dir);
    fs::write(
        f.0.join("properties.kson"),
        "name = 'mikasa_pdf_rust'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    fs::write(
        f.0.join("main.mika"),
        include_str!("../examples/native/pdf_documents.mika"),
    )
    .unwrap();
    let cli = env!("CARGO_BIN_EXE_mikasa");
    let out = Command::new(cli)
        .current_dir(&f.0)
        .args(["check", "main.mika"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    fs::write(
        f.0.join("bad.mika"),
        "import { PdfDocumnt } from @pdf\nfunc main() { println(1) }\n",
    )
    .unwrap();
    let out = Command::new(cli)
        .current_dir(&f.0)
        .args(["check", "bad.mika"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .contains("PdfDocument"));
    fs::remove_file(f.0.join("bad.mika")).unwrap();
    #[allow(unused_mut)]
    let mut modes: Vec<&[&str]> = vec![
        &["run", "--backend", "vm"],
        &["run", "--backend", "vm", "--owned"],
    ];
    #[cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
    modes.push(&["run", "--services"]);
    for mode in modes {
        let out = Command::new(cli)
            .current_dir(&f.0)
            .args(mode)
            .arg("main.mika")
            .output()
            .unwrap();
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(31),
            "{mode:?}"
        );
        verify_files(&f.0);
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
    let rust = f.0.join("dist/rust");
    let manifest = fs::read_to_string(rust.join("__mikasa__/std/native_pdf/Cargo.toml")).unwrap();
    assert!(manifest.contains("lopdf") && manifest.contains("0.38.0"));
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
        "true\n".repeat(31)
    );
    verify_files(&rust);
}
