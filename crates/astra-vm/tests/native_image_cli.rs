use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new(source: &str) -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "astra-image-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("main.mika"), source).unwrap();
        Self(dir)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn run(source: &str, checks: usize, files: bool) {
    let f = Fixture::new(source);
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
        let output = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&f.0)
            .args(mode)
            .arg("main.mika")
            .output()
            .unwrap();
        assert!(output.status.success(), "{mode:?}: {output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"),
            "true\n".repeat(checks),
            "{mode:?}"
        );
        if files {
            let png = fs::read(f.0.join("mikasa-image-fixture.png")).unwrap();
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
            let jpg = fs::read(f.0.join("mikasa-image-fixture.jpg")).unwrap();
            assert!(jpg.starts_with(&[255, 216]));
            fs::remove_file(f.0.join("mikasa-image-fixture.png")).unwrap();
            fs::remove_file(f.0.join("mikasa-image-fixture.jpg")).unwrap();
        }
    }
}
#[test]
fn portable_image_transforms_and_real_files() {
    run(
        include_str!("../../../examples/native/image_manipulation.mika"),
        21,
        true,
    );
}
#[test]
fn checked_image_buffer_round_trip() {
    run(
        include_str!("../../../examples/native/image_buffers.mika"),
        10,
        false,
    );
}
