use std::{path::Path, process::Command};
#[test]
fn native_schema_and_effect_api() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native/schema_effect.mika");
    let mut modes: Vec<&[&str]> = vec![&["run"], &["run", "--owned"]];
    if cfg!(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    )) {
        modes.push(&["native-services"]);
        if cfg!(feature = "jit") {
            modes.push(&["jit"]);
        }
    }
    for args in modes {
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(args)
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(27),
            "{args:?}"
        );
    }
}
#[test]
fn advanced_effect_plans_real_tasks_and_ordered_collection() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native/effect_advanced.mika");
    let mut modes: Vec<&[&str]> = vec![&["run"], &["run", "--owned"]];
    if cfg!(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    )) {
        modes.push(&["native-services"]);
        if cfg!(feature = "jit") {
            modes.push(&["jit"]);
        }
    }
    for args in modes {
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(args)
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(40),
            "{args:?}"
        );
    }
}

#[test]
fn effect_collection_capacity_and_closed_handles_are_checked() {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native/effect_bounds.mika");
    let mut modes: Vec<&[&str]> = vec![&["run"], &["run", "--owned"]];
    if cfg!(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    )) {
        modes.push(&["native-services"]);
        if cfg!(feature = "jit") {
            modes.push(&["jit"]);
        }
    }
    for args in modes {
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(args)
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"),
            "true\n".repeat(5),
            "{args:?}"
        );
    }
}

#[test]
fn retry_policy_respects_one_global_budget() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/native/effect_retry_budget.mika");
    let mut modes: Vec<&[&str]> = vec![&["run"], &["run", "--owned"]];
    if cfg!(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    )) {
        modes.push(&["native-services"]);
        if cfg!(feature = "jit") {
            modes.push(&["jit"]);
        }
    }
    for args in modes {
        let out = Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(args)
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            "true\n".repeat(8),
            "{args:?}"
        );
    }
}

#[test]
fn effect_composition_and_races_preserve_outcomes_and_ownership() {
    for (file, count) in [
        ("effect_race.mika", 31),
        ("effect_operators.mika", 27),
        ("effect_runtime.mika", 28),
    ] {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/native")
            .join(file);
        let mut modes: Vec<&[&str]> = vec![&["run"], &["run", "--owned"]];
        if cfg!(all(
            target_arch = "x86_64",
            any(target_os = "windows", target_os = "linux")
        )) {
            modes.push(&["native-services"]);
            if cfg!(feature = "jit") {
                modes.push(&["jit"]);
            }
        }
        for args in modes {
            let out = Command::new(env!("CARGO_BIN_EXE_astra"))
                .args(args)
                .arg(&source)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert_eq!(
                String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
                "true\n".repeat(count),
                "{args:?}"
            );
        }
    }
}
