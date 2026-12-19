//! Checked code generation for the bounded guarded HTTP worker only.
#![forbid(unsafe_code)]

use super::PrintPart;
use crate::native::{self, Target};
use std::fmt::Write as _;

/// Compile only the caller's checked output projection, never arbitrary source.
/// The child cannot use sockets or choose the request; the embedding host
/// must run it with the guarded broker and enforce the request grant.
pub fn compile_guest(
    success: &[PrintPart],
    failure: &[PrintPart],
    target: Target,
) -> Result<Vec<u8>, String> {
    for (parts, ok) in [(success, true), (failure, false)] {
        if parts.len() > 16
            || parts
                .iter()
                .filter(|part| matches!(part, PrintPart::Body))
                .count()
                > 1
            || parts.iter().any(|part| match part {
                PrintPart::Literal(text) => text.len() > 256,
                PrintPart::Error => ok,
                PrintPart::Status | PrintPart::Success | PrintPart::Body => !ok,
            })
        {
            return Err("invalid guarded native output projection".into());
        }
    }
    let program = mikasa_syntax::program::parse_program(&aot_source(success, failure));
    let image = native::compile_hosted_stream(program, target)?;
    let expected: &[u8] = match target {
        Target::LinuxX64 => b"\x7fELF\x02\x01",
        Target::WindowsX64 => b"MZ",
    };
    if !image.starts_with(expected) {
        return Err("guarded native compiler emitted the wrong image format".into());
    }
    Ok(image)
}

fn emit(parts: &[PrintPart], out: &mut String) {
    for part in parts {
        match part {
            PrintPart::Literal(text) => {
                // No untrusted literal in the generated language source.
                for byte in text.bytes() {
                    let _ = write!(out, "    guarded_emit_byte({byte})\n");
                }
            }
            PrintPart::Status => out.push_str("    print(status)\n"),
            PrintPart::Success => out.push_str("    if status >= 200 && status < 300 { print(\"true\") } else { print(\"false\") }\n"),
            PrintPart::Body | PrintPart::Error => out.push_str("    native_write(0, received)\n"),
        }
    }
    out.push_str("    println(\"\")\n");
}

fn aot_source(success: &[PrintPart], failure: &[PrintPart]) -> String {
    let mut source = String::from(PRELUDE);
    emit(success, &mut source);
    source.push_str("  } else {\n");
    emit(failure, &mut source);
    source.push_str("  }\n}\n");
    source
}

const PRELUDE: &str = r#"
func int fill_frame(size: int) {
    mut received = 0
    while received < size {
        mut next = native_read(received, size - received)
        if next == 0 { break }
        received += next
    }
    return received
}
func guarded_emit_byte(value: int) {
    saved = native_byte_get(1048575)
    native_byte_set(1048575, value)
    native_write(1048575, 1)
    native_byte_set(1048575, saved)
}
func main() {
    print("MIKAHTTP")
    if fill_frame(3) != 3 { native_exit(3) }
    tag = native_byte_get(0)
    if tag != 0 && tag != 1 { native_exit(3) }
    status = native_byte_get(1) + native_byte_get(2) * 256
    received = fill_frame(1048576)
    if received == 1048576 && native_read(0, 1) != 0 { native_exit(3) }
    if tag == 0 {
"#;
