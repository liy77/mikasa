// A Wasm symbol export is an ABI boundary; both function bodies are safe Rust.

#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn score(n: i64) -> i64 {
    score_core::points(n)
}

#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn total(a: i64, b: i64) -> i64 {
    score_core::points(a).saturating_add(score_core::points(b))
}
