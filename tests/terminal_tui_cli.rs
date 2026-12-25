use std::{
    fs,
    path::Path,
    process::{Command, Output},
};
fn verify(output: Output) {
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n");
    assert!(!text.contains('\x1b'), "{text}");
    assert!(text.contains("paint\ntrue\n"), "{text}");
    assert!(
        text.contains("┌──────────┐\n│ Hello    │\n└──────────┘\n"),
        "{text}"
    );
    assert!(
        text.contains("+---+---+\n|A  |B  |\n+---+---+\n|1  |2  |\n+---+---+\n"),
        "{text}"
    );
    assert!(text.contains("[===---] 50%\n"), "{text}");
    assert_eq!(
        text.lines().filter(|line| *line == "true").count(),
        15,
        "{text}"
    );
}
#[test]
fn terminal_tui_three_backends_preserve_plain_redirected_output() {
    let dir = std::env::temp_dir().join(format!("mikasa-tui-cli-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(dir.clone());
    fs::write(
        dir.join("main.mika"),
        include_str!("fixtures/terminal_tui.mika"),
    )
    .unwrap();
    fs::write(
        dir.join("properties.kson"),
        "name = 'mika_tui_test'\nversion = '0.1.0'\nedition = 2021\n",
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_mikasa"))
            .current_dir(&dir)
            .args(args)
            .env("NO_COLOR", "1")
            .env("CARGO_NET_OFFLINE", "true")
            .output()
            .unwrap()
    };
    verify(run(&["run", "--backend", "vm", "main.mika"]));
    #[cfg(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))]
    verify(run(&["run", "--services", "main.mika"]));
    let build = run(&["build", "--backend", "rust", "main.mika"]);
    assert!(build.status.success(), "{build:?}");
    let rust = dir.join(Path::new("dist/rust"));
    let output = Command::new("cargo")
        .current_dir(rust)
        .args(["run", "--offline", "--quiet"])
        .env("CARGO_TARGET_DIR", dir.join("cargo-target"))
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    verify(output);
}
