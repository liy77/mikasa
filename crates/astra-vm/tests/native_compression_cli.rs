#![cfg(all(target_arch = "x86_64", any(windows, target_os = "linux")))]
use std::{
    fs,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
#[test]
fn compression_zip_public_imports_on_all_backends() {
    let dir = std::env::temp_dir().join(format!("mikasa-compression-zip-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    let source = include_str!("../../../examples/native/compression_zip.mika");
    fs::write(dir.join("main.mika"), source).unwrap();
    #[allow(unused_mut)]
    let mut modes = vec![
        vec!["run"],
        vec!["run", "--owned"],
        vec!["native-services", "--timeout-seconds", "15"],
    ];
    #[cfg(feature = "jit")]
    modes.push(vec!["jit"]);
    for mode in modes {
        let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&dir)
            .args(&mode)
            .arg("main.mika")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() > until {
                let _ = child.kill();
                let _ = child.wait();
                panic!("timed out {mode:?}")
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{mode:?}: {:?}", out);
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(17),
            "{mode:?}: {:?}",
            out
        );
    }
}
