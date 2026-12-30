//! Verify generated image pixels and real PDF vector geometry.
#![cfg(all(feature = "image", feature = "pdf"))]
use std::{fs, path::PathBuf, process::Command};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn image_adjustments_and_pdf_shapes_across_astra_routes() {
    let path = std::env::temp_dir().join(format!("astra-app-advanced-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let f = Fixture(path);
    fs::write(
        f.0.join("main.mika"),
        include_str!("../../../examples/native/image_pdf_advanced.mika"),
    )
    .unwrap();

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
            .current_dir(&f.0)
            .args(mode)
            .arg("main.mika")
            .output()
            .unwrap();
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(30),
            "{mode:?}"
        );

        let pixels = image::open(f.0.join("advanced-image.png"))
            .unwrap()
            .into_rgba8();
        assert_eq!(pixels.dimensions(), (2, 1));
        assert_eq!(pixels.as_raw(), &[0, 100, 255, 128, 255, 100, 0, 64]);

        let pdf = lopdf::Document::load(f.0.join("advanced-shapes.pdf")).unwrap();
        let page = pdf.get_pages()[&1];
        let content = pdf.get_and_decode_page_content(page).unwrap();
        let curves: Vec<_> = content
            .operations
            .iter()
            .filter(|o| o.operator == "c")
            .collect();
        assert_eq!(curves.len(), 8);
        for op in ["m", "h", "f", "S"] {
            assert!(content.operations.iter().any(|o| o.operator == op), "{op}");
        }
        let moves: Vec<_> = content
            .operations
            .iter()
            .filter(|o| o.operator == "m")
            .collect();
        assert_eq!(moves[0].operands[0].as_float().unwrap(), 110.0);
        assert_eq!(moves[1].operands[0].as_float().unwrap(), 175.0);
        // Each valid shape starts at cx + rx; rejected operations must not emit
        // additional curves, and the actual PNG must match exact RGBA bytes.
        fs::remove_file(f.0.join("advanced-image.png")).unwrap();
        fs::remove_file(f.0.join("advanced-shapes.pdf")).unwrap();
    }
}
