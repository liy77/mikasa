#[test]
fn hosted_json_executes_checked_elf_and_only_calls_reached_slots() {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_astra"));
    command.args([
        "native-hosted-json",
        "tests/fixtures/hosted_json_main.mika",
        "--trace",
    ]);
    if cfg!(all(target_os = "windows", target_arch = "x86_64"))
        && std::env::var_os("MIKASA_TEST_WSL").as_deref() == Some(std::ffi::OsStr::new("1"))
    {
        command.arg("--wsl");
    } else if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return;
    }
    command.current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    let output = command.output().expect("invoke hosted JSON CLI");
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{diagnostics}");
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        include_str!("../../../tests/fixtures/hosted_json.expected").replace("\r\n", "\n"),
    );
    assert!(diagnostics.contains("target=linux-x86_64 execution=elf-child"));
    assert!(diagnostics.contains("broker=json-scalar requests=10"));
}
