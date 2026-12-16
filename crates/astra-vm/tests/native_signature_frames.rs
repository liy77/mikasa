//! Regression coverage for packed signatures and reused compiler frames.
use astra_vm::native::{compile_owned, Target};
use mikasa_syntax::program::parse_program;

fn source() -> String {
    let mut src = String::from(
        r#"
func main() {
    println(pack(3, yes(), inner("m"), zero(), 9))
    println(frame(4))
    println(last(true))
}
func int pack(a: int, ok: bool, s: string, z: int, tail: int) {
    if ok { println(s) }
    return a + z + tail
}
func bool yes() { return true }
func string inner(s: string) { return s }
func int zero() { return 0 }
func int frame(x: int) {
    mut total = 0
"#,
    );
    // Keep many locals live across two scopes with the same loop variable.
    for i in 0..13 {
        src.push_str(&format!("    v{i} = {i}\n"));
    }
    src.push_str(
        r#"
    for x in 101..102 {
        total += x
        for x in 9..10 {
            total += x
        }
        total += x
    }
    return x + total
}
func bool last(x: bool) { return x }
"#,
    );
    src
}

#[test]
fn function_frames_can_be_reused_across_different_layouts() {
    let source = source();
    // Both output containers use the same checked native compiler. Neither
    // compile-time identifiers nor the signature-table iteration order becomes bytes.
    for target in [Target::LinuxX64, Target::WindowsX64] {
        let compile = || compile_owned(parse_program(&source), target).unwrap();
        assert_eq!(compile(), compile());
    }
}

#[test]
#[cfg(all(
    target_arch = "x86_64",
    any(target_os = "linux", target_os = "windows")
))]
fn real_output_preserves_overlapping_call_ranges_and_shadowed_bindings() {
    let target = if cfg!(windows) {
        Target::WindowsX64
    } else {
        Target::LinuxX64
    };
    let executable = compile_owned(parse_program(&source()), target).unwrap();
    let dir = std::env::temp_dir().join(format!("astra-native-signatures-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("signature-test.exe");
    std::fs::write(&file, executable).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let result = std::process::Command::new(file)
        .env("PATH", "")
        .output()
        .unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert!(result.status.success(), "{:?}", result.stderr);
    assert_eq!(result.stdout, b"m\n12\n215\ntrue\n");
}
