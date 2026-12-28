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
        ("effect_generic.mika", 23),
        ("effect_escaping.mika", 9),
        ("effect_recursive.mika", 7),
        ("effect_heap.mika", 29),
    ] {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/native")
            .join(file);
        let mut modes: Vec<&[&str]> = vec![&["run"], &["run", "--owned"]];
        if cfg!(all(
            target_arch = "x86_64",
            any(target_os = "windows", target_os = "linux")
        )) {
            // The pure fixtures run as a standalone executable in transpiler_effect.
            if !matches!(
                file,
                "effect_generic.mika" | "effect_escaping.mika" | "effect_recursive.mika"
            ) {
                modes.push(&["native-services"]);
            }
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

#[test]
fn fx_rejects_wrong_closure_types_and_arity() {
    let file = std::env::temp_dir().join(format!("fx-negative-{}.mika", std::process::id()));
    for (expr, reason) in [
        ("Fx::apply::<int,bool>(1, |x| x + 1)", "bool"),
        ("Fx::apply::<int,int>(1, |x,y| x + y)", "parameter"),
        ("Fx::apply::<int>(1, |x| x)", "type argument"),
    ] {
        std::fs::write(
            &file,
            format!("import {{ Fx }} from @effect\nfunc main() {{\n    println({expr})\n}}\n"),
        )
        .unwrap();
        let result = Command::new(env!("CARGO_BIN_EXE_astra"))
            .arg("run")
            .arg(&file)
            .output()
            .unwrap();
        let message = String::from_utf8_lossy(&result.stderr).to_lowercase();
        assert!(
            !result.status.success() && message.contains(reason),
            "{expr}: {message}"
        );
    }
    std::fs::remove_file(file).unwrap();
}
