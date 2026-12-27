//! `mikasa FILE` is native AOT, and `--jit` before the file is the JIT.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]
use std::process::Command;

#[test]
fn a_file_runs_without_a_subcommand_and_with_the_jit() {
    let file = std::env::temp_dir().join(format!("mikasa-short-{}.mika", std::process::id()));
    std::fs::write(&file, "func main() { println(40+2) }\n").unwrap();
    for flags in [&[][..], &["--jit"], &["run"], &["run", "--jit"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .args(flags)
            .arg(&file)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(out.status.success(), "{flags:?}: {out:?}");
        assert_eq!(text.trim(), "42", "{flags:?}");
    }
    std::fs::remove_file(&file).unwrap();
}
