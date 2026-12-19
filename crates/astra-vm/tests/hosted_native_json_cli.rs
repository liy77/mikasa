fn check_hosted_json(wsl: bool, route: &str) {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_astra"));
    command.args([
        "native-hosted-json",
        "tests/fixtures/hosted_json_main.mika",
        "--trace",
    ]);
    if wsl {
        command.arg("--wsl");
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
    assert!(diagnostics.contains(route));
    assert!(diagnostics.contains("broker=json-scalar requests=10"));
}

#[test]
fn hosted_json_uses_the_host_native_executable_and_only_calls_reached_slots() {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        check_hosted_json(false, "target=linux-x86_64 execution=elf-child");
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        check_hosted_json(false, "target=windows-x86_64 execution=pe-child");
    }
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
#[test]
fn hosted_json_wsl_remains_an_explicit_linux_elf_route() {
    if std::env::var_os("MIKASA_TEST_WSL").as_deref() == Some(std::ffi::OsStr::new("1")) {
        check_hosted_json(true, "target=linux-x86_64 execution=elf-child");
    }
}
