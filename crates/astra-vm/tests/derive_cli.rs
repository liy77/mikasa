//! Source admission must reject explicit trait derives rather than pretending
//! that the AST's ordinary struct/enum semantics implement Rust traits.
use std::process::Command;

#[test]
fn astra_vm_and_aot_reject_explicit_derives() {
    let path = std::env::temp_dir().join(format!("astra-derive-{}.mika", std::process::id()));
    std::fs::write(
        &path,
        "#[derive(Default, Debug)]\nstruct S { v: int }\nfunc main() { println(7) }\n",
    )
    .unwrap();
    let mut modes: Vec<Vec<&str>> = vec![
        vec!["run"],
        vec!["run", "--owned"],
        vec!["check", "--native"],
        vec!["build", "--native"],
    ];
    if cfg!(feature = "jit") {
        modes.push(vec!["jit"]);
    }
    for mode in modes {
        let result = Command::new(env!("CARGO_BIN_EXE_astra"))
            .args(&mode)
            .arg(&path)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(!result.status.success(), "{result:?}");
        assert!(
            stderr.contains("explicit #[derive(...)] is not supported by Astra"),
            "{mode:?}: {stderr}"
        );
        assert!(result.stdout.is_empty());
    }
    std::fs::remove_file(path).unwrap();
}
