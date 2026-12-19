use std::process::{Command, Output};

fn transpile(src: &str) -> String {
    mikasa_parser::transpile_source(src)
}

const HEADER: &str = include_str!("../../../examples/mikasa/type_invariants.mika");

fn optimized(rust: &str, suffix: &str) -> (Output, Option<Output>) {
    let tmp =
        std::env::temp_dir().join(format!("mikasa-invariant-{}-{suffix}", std::process::id()));
    std::fs::create_dir(&tmp).unwrap();
    let src = tmp.join("case.rs");
    let exe = tmp.join(format!("case{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&src, rust).unwrap();
    let compile = Command::new("rustc")
        .args(["--edition", "2021", "-O", "-C", "overflow-checks=off", "-o"])
        .arg(&exe)
        .arg(&src)
        .output()
        .unwrap();
    let run = compile
        .status
        .success()
        .then(|| Command::new(&exe).output().unwrap());
    for name in [src, exe, tmp.join("case.pdb")] {
        let _ = std::fs::remove_file(name);
    }
    std::fs::remove_dir(tmp).unwrap();
    (compile, run)
}

#[test]
fn validates_native_construction_and_mutation_before_commit() {
    let rust = transpile(HEADER);
    let (compile, run) = optimized(&rust, "valid");
    assert!(
        compile.status.success(),
        "{}\n---\n{rust}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = run.unwrap();
    assert!(run.status.success(), "{run:?}");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout)
            .lines()
            .collect::<Vec<_>>(),
        ["false", "3", "4", "99"]
    );
    let constructor = transpile(&HEADER.replace(
        "Inventory { quantity: 3, capacity: 5 }",
        "Inventory::new(3, 5)",
    ));
    let (compile, run) = optimized(&constructor, "constructor");
    assert!(
        compile.status.success(),
        "{}\n{constructor}",
        String::from_utf8_lossy(&compile.stderr)
    );
    assert!(run.unwrap().status.success());
}

#[test]
fn fails_on_invalid_native_construction_in_release() {
    let rust = transpile(&HEADER.replace("quantity: 3", "quantity: -3"));
    let (compile, run) = optimized(&rust, "invalid");
    assert!(
        compile.status.success(),
        "{}\n{rust}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = run.unwrap();
    assert!(!run.status.success());
    assert!(String::from_utf8_lossy(&run.stderr).contains("type invariant failed for Inventory"));
}

#[test]
fn rejects_escaping_mutable_field_reference() {
    let rust = transpile(&HEADER.replace(
        "inventory.quantity = 4",
        "mut escaped = &mut inventory.quantity",
    ));
    let (compile, run) = optimized(&rust, "alias");
    assert!(run.is_none(), "{rust}");
    assert!(
        String::from_utf8_lossy(&compile.stderr).contains("DerefMut"),
        "{}\n{rust}",
        String::from_utf8_lossy(&compile.stderr)
    );
}
