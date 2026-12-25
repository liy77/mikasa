use std::{
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};
struct Fixture(PathBuf);
impl Fixture {
    fn new(source: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mikasa-repr-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("main.mika"), source).unwrap();
        Self(dir)
    }
    fn run(&self, args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn repr_byte_boundary_is_real_and_portable() {
    let f = Fixture::new(include_str!("../../../examples/native/repr_layout.mika"));
    for mode in [
        &["run", "main.mika"][..],
        &["run", "--owned", "main.mika"][..],
    ] {
        let out = f.run(mode);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(13),
            "{mode:?}"
        );
    }
    #[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
    {
        #[cfg(windows)]
        let filename = "repr.exe";
        #[cfg(not(windows))]
        let filename = "repr.native";
        let out = f.run(&["native", "main.mika", "-o", filename]);
        assert!(out.status.success(), "{out:?}");
        let out = Command::new(f.0.join(filename)).output().unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(13)
        );
        // Freestanding byte layout; no hosted service is needed.
    }
    #[cfg(all(
        feature = "jit",
        target_arch = "x86_64",
        any(windows, target_os = "linux")
    ))]
    {
        let out = f.run(&["jit", "main.mika"]);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(13)
        );
    }
}
#[test]
fn unsupported_repr_profiles_fail_instead_of_erasing_attributes() {
    for source in [
        "#[repr(u8)] enum State { Ready, Run }\nfunc main() { println(42) }",
        "#[repr(C)] struct Heap { name: string }\nfunc main() { println(42) }",
        "#[repr(Rust)] struct Plain { n:int }\nfunc main() { println(42) }",
        "#[repr(C, packed(3))] struct Bad { n:int }\nfunc main() { println(42) }",
    ] {
        let f = Fixture::new(source);
        for mode in [
            &["run", "main.mika"][..],
            &["run", "--owned", "main.mika"][..],
        ] {
            let out = f.run(mode);
            assert!(!out.status.success(), "{mode:?}: {out:?}");
            assert!(
                String::from_utf8_lossy(&out.stderr).contains("repr"),
                "{out:?}"
            );
            assert!(
                !String::from_utf8_lossy(&out.stdout).contains("42"),
                "{out:?}"
            );
        }
        #[cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
        {
            let out = f.run(&["native", "main.mika", "-o", "rejected"]);
            assert!(!out.status.success(), "{source}: {out:?}");
            assert!(!f.0.join("rejected").exists());
        }
    }
}
