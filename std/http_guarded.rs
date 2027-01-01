// `@http_guarded` on the Rust backend. This backend has no grant option, so the
// policy is the one every backend starts with: no origin, every request denied.
pub struct HttpTextResponse {
    pub status: i64,
    pub body: String,
}

pub fn get_text(url: &str, timeout_ms: i64, max_bytes: i64) -> Result<HttpTextResponse, String> {
    let _ = url;
    if !(1..=30_000).contains(&timeout_ms) || !(0..=1_048_576).contains(&max_bytes) {
        return Err("http_invalid_limits".to_string());
    }
    Err("http_denied".to_string())
}
