#![forbid(unsafe_code)]

pub fn points(n: i64) -> i64 {
    n.saturating_mul(7)
}
