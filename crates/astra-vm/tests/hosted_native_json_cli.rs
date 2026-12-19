fn check_hosted_json(wsl: bool, route: &str, fixture: &str, expected: &str, trace: &str) {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_astra"));
    command.args(["native-hosted-json", fixture, "--trace"]);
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
        expected.replace("\r\n", "\n"),
    );
    assert!(diagnostics.contains(route));
    assert!(diagnostics.contains(trace), "{diagnostics}");
}

fn check_scalar(wsl: bool, route: &str) {
    check_hosted_json(
        wsl,
        route,
        "tests/fixtures/hosted_json_main.mika",
        include_str!("../../../tests/fixtures/hosted_json.expected"),
        "broker=json-scalar requests=10",
    );
}

fn check_objects(wsl: bool, route: &str) {
    check_hosted_json(
        wsl,
        route,
        "tests/fixtures/hosted_json_objects.mika",
        include_str!("../../../tests/fixtures/hosted_json_objects.expected"),
        "broker=json-typed requests=14",
    );
}

#[test]
fn hosted_json_uses_the_host_native_executable_and_only_calls_reached_slots() {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        check_scalar(false, "target=linux-x86_64 execution=elf-child");
        check_objects(false, "target=linux-x86_64 execution=elf-child");
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        check_scalar(false, "target=windows-x86_64 execution=pe-child");
        check_objects(false, "target=windows-x86_64 execution=pe-child");
    }
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
#[test]
fn hosted_json_wsl_remains_an_explicit_linux_elf_route() {
    if std::env::var_os("MIKASA_TEST_WSL").as_deref() == Some(std::ffi::OsStr::new("1")) {
        check_scalar(true, "target=linux-x86_64 execution=elf-child");
        check_objects(true, "target=linux-x86_64 execution=elf-child");
    }
}
