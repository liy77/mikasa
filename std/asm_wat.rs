// The same native parser and validator back Astra, Rust emission and the web lab.
// Input is text only. No imports are resolved and no guest code is executed.
pub fn assemble_wat(source: &str) -> Result<Vec<i64>, i64> {
    if source.is_empty() || source.len() > 65536 {
        return Err(1);
    }
    let bytes = wat::parse_str(source).map_err(|_| 2)?;
    if bytes.len() > 65536 {
        return Err(1);
    }
    if !wasmparser::Parser::is_core_wasm(&bytes) {
        return Err(2);
    }
    wasmparser::Validator::new()
        .validate_all(&bytes)
        .map_err(|_| 4)?;
    Ok(bytes.into_iter().map(i64::from).collect())
}
