#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "astra-managed-io-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn run(&self, source: &str, mode: &[&str]) -> Output {
        fs::write(self.0.join("main.mika"), source).unwrap();
        Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&self.0)
            .args(mode)
            .arg("main.mika")
            .output()
            .unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn modes() -> Vec<Vec<&'static str>> {
    #[allow(unused_mut)]
    let mut modes = vec![
        vec!["run"],
        vec!["run", "--owned"],
        vec!["native-services", "--timeout-seconds", "20"],
    ];
    #[cfg(feature = "jit")]
    modes.push(vec!["jit"]);
    modes
}

#[test]
fn managed_file_process_and_system_objects_use_real_independent_resources() {
    let source = include_str!("../../../examples/native/io_objects.mika");
    for mode in modes() {
        let dir = Scratch::new();
        let out = dir.run(source, &mode);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert_eq!(
            stdout.lines().collect::<Vec<_>>(),
            vec!["true"; 21],
            "{mode:?}: {stdout}"
        );
        assert!(!dir.0.join("managed-file-left.bin").exists());
        assert!(!dir.0.join("managed-file-right.bin").exists());
    }
}

#[test]
fn fs_named_file_object_coexists_with_legacy_bounded_exports() {
    let source = r#"
import { File, join_path } from @fs
func main() {
    result = join_path("root","child","posix")
    match result {
        Ok(path) => println(path),
        Err(code) => println(code),
    }
    missing = File::open_read("managed-missing.txt")
    println(!missing.valid() && missing.status() == -2)
}
"#;
    // The ordinary bounded FS import is deliberately not part of owned VM;
    // this fixture covers the ordinary VM + native service path.
    for mode in [
        vec!["run"],
        vec!["native-services", "--timeout-seconds", "20"],
    ] {
        let dir = Scratch::new();
        let out = dir.run(source, &mode);
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout)
                .unwrap()
                .lines()
                .collect::<Vec<_>>(),
            ["root/child", "true"]
        );
    }
}

#[test]
fn filesystem_facade_round_trips_real_files_and_exclusive_copy() {
    for (source, count) in [
        (include_str!("../../../examples/native/fs_classes.mika"), 13),
        (include_str!("../../../examples/native/fs_bytes.mika"), 8),
    ] {
        for mode in modes() {
            let dir = Scratch::new();
            let out = dir.run(source, &mode);
            assert!(out.status.success(), "{mode:?}: {out:?}");
            assert_eq!(
                String::from_utf8(out.stdout)
                    .unwrap()
                    .lines()
                    .collect::<Vec<_>>(),
                vec!["true"; count],
                "{mode:?}"
            );
            assert!(!dir.0.join("fs-example").exists());
            assert!(!dir.0.join("fs-bytes").exists());
        }
    }
}

#[test]
fn exact_file_records_and_checked_offsets_across_backends() {
    for mode in modes() {
        let dir = Scratch::new();
        let out = dir.run(
            include_str!("../../../examples/native/io_exact.mika"),
            &mode,
        );
        assert!(out.status.success(), "{mode:?}: {out:?}");
        assert_eq!(
            String::from_utf8(out.stdout)
                .unwrap()
                .lines()
                .collect::<Vec<_>>(),
            vec!["true"; 14]
        );
        assert!(!dir.0.join("exact.bin").exists());
    }
}
