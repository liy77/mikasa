#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
use std::{
    fs,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[test]
fn document_libraries_match_across_backends() {
    let root = std::env::temp_dir().join(format!("astra-formats-parity-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    struct Clean(std::path::PathBuf);
    impl Drop for Clean {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _clean = Clean(root.clone());
    fs::write(
        root.join("main.mika"),
        include_str!("../../../examples/native/document_composition.mika"),
    )
    .unwrap();
    #[allow(unused_mut)]
    let mut modes = vec![
        vec!["run"],
        vec!["run", "--owned"],
        vec!["native-services", "--timeout-seconds", "25"],
    ];
    #[cfg(feature = "jit")]
    modes.push(vec!["jit"]);
    for mode in modes {
        let output = root.join("stdout");
        let error = root.join("stderr");
        let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
            .current_dir(&root)
            .args(&mode)
            .arg("main.mika")
            .stdin(Stdio::null())
            .stdout(fs::File::create(&output).unwrap())
            .stderr(fs::File::create(&error).unwrap())
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("timeout {mode:?}")
            }
            thread::sleep(Duration::from_millis(10));
        };
        let stdout = fs::read_to_string(&output).unwrap().replace("\r\n", "\n");
        let stderr = fs::read_to_string(&error).unwrap();
        assert!(
            status.success(),
            "mode={mode:?}, stdout={stdout:?}, stderr={stderr:?}"
        );
        assert_eq!(
            stdout,
            "true\n".repeat(15),
            "mode={mode:?}, stderr={stderr:?}"
        );
    }
}
