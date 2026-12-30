#![cfg(feature = "pdf")]
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astra-pdf-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("main.mika"),
            include_str!("../../../examples/native/pdf_documents.mika"),
        )
        .unwrap();
        Self(dir)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn verify(path: &Path, pages: usize) {
    let bytes = fs::read(path).unwrap();
    assert!(bytes.starts_with(b"%PDF-1.7"));
    assert!(bytes.windows(5).any(|w| w == b"%%EOF"));
    let pdf = lopdf::Document::load_mem(&bytes).unwrap();
    assert_eq!(pdf.get_pages().len(), pages);
    if pages == 2 {
        let page = pdf.get_pages()[&1];
        let content = pdf.get_and_decode_page_content(page).unwrap();
        let operators: Vec<_> = content
            .operations
            .iter()
            .map(|o| o.operator.as_str())
            .collect();
        for op in ["BT", "Tj", "l", "re", "f", "Do"] {
            assert!(operators.contains(&op), "{operators:?}");
        }
        let image = pdf
            .objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .find(|s| {
                s.dict.get(b"Subtype").and_then(lopdf::Object::as_name).ok() == Some(&b"Image"[..])
            })
            .unwrap();
        assert_eq!(image.dict.get(b"Width").unwrap().as_i64().unwrap(), 2);
        assert_eq!(image.dict.get(b"Height").unwrap().as_i64().unwrap(), 2);
        let data = image
            .decompressed_content()
            .unwrap_or_else(|_| image.content.clone());
        assert_eq!(data, [255, 0, 0].repeat(4));
    }
}
#[test]
fn real_pdf_documents_in_all_astra_modes() {
    let fixture = Fixture::new();
    #[allow(unused_mut)]
    let mut modes: Vec<&[&str]> = vec![&["run"], &["run", "--owned"]];
    #[cfg(all(
        feature = "jit",
        target_arch = "x86_64",
        any(target_os = "linux", windows)
    ))]
    modes.push(&["jit"]);
    #[cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
    modes.push(&["native-services"]);
    for mode in modes {
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&fixture.0)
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
        for (name, n) in [
            ("pdf-fixture.pdf", 2),
            ("pdf-split.pdf", 1),
            ("pdf-merged.pdf", 3),
        ] {
            let p = fixture.0.join(name);
            verify(&p, n);
            fs::remove_file(p).unwrap();
        }
    }
}
