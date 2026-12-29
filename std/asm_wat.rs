// Shared by the Astra service, Rust emission and the browser's Wasm bridge.
// Assembly and validation never instantiate, link or run user code.
fn asm_parse_wat(source: &str, component_only: bool) -> Result<Vec<i64>, i64> {
    if source.trim().is_empty() {
        return Err(1);
    }
    let bytes = wat::parse_str(source).map_err(|_| 2)?;
    if component_only && !wasmparser::Parser::is_component(&bytes) {
        return Err(2);
    }
    wasmparser::Validator::new()
        .validate_all(&bytes)
        .map_err(|_| 4)?;
    Ok(bytes.into_iter().map(i64::from).collect())
}

pub fn assemble_wat(source: &str) -> Result<Vec<i64>, i64> {
    asm_parse_wat(source, false)
}

pub fn assemble_component(source: &str) -> Result<Vec<i64>, i64> {
    asm_parse_wat(source, true)
}

pub fn assemble_target(target: &str, source: &str) -> Result<Vec<i64>, i64> {
    use asm_kit::{Arch, AsmError, Assembler, OptLevel};
    let arch = match target {
        "x86" => Arch::X86,
        "x64" | "x86_64" | "x86-64" => Arch::X86_64,
        "arm32" | "arm" => Arch::Arm,
        "thumb" => Arch::Thumb,
        "arm64" | "aarch64" => Arch::Aarch64,
        "rv32" | "riscv32" => Arch::Rv32,
        "rv64" | "riscv64" => Arch::Rv64,
        _ => return Err(2),
    };
    if source.trim().is_empty() {
        return Err(1);
    }
    let mut assembler = Assembler::new(arch);
    assembler.optimize(OptLevel::None);
    let error = |e: AsmError| match e {
        AsmError::ResourceLimitExceeded { .. } => 1,
        AsmError::ImmediateOverflow { .. } => 3,
        AsmError::UndefinedLabel { .. }
        | AsmError::DuplicateLabel { .. }
        | AsmError::BranchOutOfRange { .. }
        | AsmError::MisalignedBranchTarget { .. } => 5,
        _ => 2,
    };
    assembler.emit(source).map_err(error)?;
    let bytes = assembler.finish().map_err(error)?.into_bytes();
    if bytes.is_empty() {
        return Err(1);
    }
    Ok(bytes.into_iter().map(i64::from).collect())
}
