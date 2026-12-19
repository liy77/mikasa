//! JIT adapter for the shared closed hosted data profile; no guest FS imports.
#![forbid(unsafe_code)]
use super::{
    bounded_payload, prepare_ast, read_source_text, shape, Profile, Query, Result, OUTPUT_LIMIT,
    SOURCE_LIMIT,
};
use mikasa_syntax::{
    expr::{ExprKind, Literal, Stmt, StrPart},
    program::{self, Item},
};
use std::{
    io::{self, Write},
    path::Path,
};

const ADAPTER: &str = r#"
func string __astra_file_packet() { return "placeholder" }
func int __astra_file_receive(limit: int) {
    packet = __astra_file_packet()
    return packet.byte_at(0)
}
func int __astra_file_size() {
    packet = __astra_file_packet()
    return packet.byte_len() - 1
}
func int __astra_file_byte_at(index: int) {
    if index < 0 || index >= __astra_file_size() { return -1 }
    packet = __astra_file_packet()
    return packet.byte_at(index + 1)
}
func int __astra_file_scalar_count() {
    packet = __astra_file_packet()
    size = packet.byte_len()
    mut i = 1
    mut count = 0
    while i < size {
        byte = packet.byte_at(i)
        if byte < 128 || byte >= 192 { count += 1 }
        i += 1
    }
    return count
}
func bool __astra_file_matches(text: &str) {
    if __astra_file_size() != text.byte_len() { return false }
    packet = __astra_file_packet()
    mut i = 0
    while i < text.byte_len() {
        if packet.byte_at(i + 1) != text.byte_at(i) { return false }
        i += 1
    }
    return true
}
"#;

pub fn run(source: &Path, file: &Path, trace: bool) -> Result<()> {
    if !cfg!(all(
        target_arch = "x86_64",
        any(target_os = "windows", target_os = "linux")
    )) {
        return Err("hosted file JIT currently requires Windows or Linux x86-64".into());
    }
    let (mut program, query) = prepare_ast(&read_source_text(source)?, Profile::File)?;
    let Query::File { limit } = query else {
        return Err(shape());
    };
    let mut adapter = program::parse_program(ADAPTER);
    if !adapter.errors.is_empty() {
        return Err("invalid internal hosted file JIT adapter".into());
    }
    // Longer than the whole permitted source; the source cannot supply a
    // literal that aliases this reserved host-only slot.
    let sentinel = "$".repeat(SOURCE_LIMIT as usize + 1);
    let Some(Item::Function { body, .. }) = adapter.items.first_mut() else {
        return Err("missing internal hosted file JIT adapter".into());
    };
    let [Stmt::Return {
        value: Some(value), ..
    }] = body.stmts.as_mut_slice()
    else {
        return Err("invalid internal hosted file JIT return".into());
    };
    let ExprKind::Literal(Literal::Str(text)) = &mut value.kind else {
        return Err("invalid internal hosted file JIT literal".into());
    };
    text.parts = vec![StrPart::Lit(sentinel.clone())];
    program.items.append(&mut adapter.items);
    let output =
        crate::jit::execute_hosted_snapshot(program, &sentinel, OUTPUT_LIMIT as usize, || {
            // Never capture the path in Wasm or touch it until native JIT
            // compilation of the bounded source profile has succeeded.
            let snapshot = match bounded_payload(file, limit) {
                Ok(mut bytes) => {
                    bytes.insert(0, 0);
                    bytes
                }
                Err(error) => vec![error as u8],
            };
            String::from_utf8(snapshot).map_err(|_| "invalid internal UTF-8 snapshot".into())
        })?;
    if trace {
        eprintln!("astra jit-hosted-file: execution=cranelift access=single-read");
    }
    io::stdout()
        .write_all(&output)
        .map_err(|_| "could not deliver hosted file JIT output".into())
}
