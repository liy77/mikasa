use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn tools_do_not_require_a_compiler_core() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = Scratch(
        std::env::temp_dir().join(format!("mikasa-frontend-{}-{nonce}", std::process::id())),
    );
    fs::create_dir(&root.0).unwrap();
    let frontend = root.0.join(if cfg!(windows) {
        "mikasa.exe"
    } else {
        "mikasa"
    });
    fs::copy(env!("CARGO_BIN_EXE_mikasa-frontend"), &frontend).unwrap();
    let mut child = Command::new(&frontend)
        .args(["grep", "-F", "WARN"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"no\nWARN ok\r\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(output.stdout, b"WARN ok\n");
    let help = Command::new(&frontend)
        .args(["grep", "--help"])
        .output()
        .unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("Search text in files"));
    let missing = Command::new(&frontend).arg("--version").output().unwrap();
    assert_eq!(missing.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("SDK core missing"));
}
