//! `@http_guarded` needs an origin granted by a host, and no compiled program has one.
use super::{err_str, V};

pub fn get(_: &[V]) -> V {
    err_str("http_denied")
}
