//! Assert the explicit capability boundary without dropping other backends.
use std::process::Output;
pub fn supported() -> bool {
    cfg!(all(
        target_arch = "x86_64",
        any(target_os = "linux", target_os = "windows")
    ))
}
pub fn assert_unavailable(output: &Output) {
    assert!(
        !output.status.success(),
        "unsupported host accepted native services: {output:?}"
    );
    assert!(
        output.stdout.is_empty(),
        "unsupported host executed guest: {output:?}"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("native services requires Windows x64 or Linux x86-64"),
        "wrong capability error: {output:?}"
    );
}
