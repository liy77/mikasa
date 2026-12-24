//! Host-independent comparison and checked arithmetic modules.
pub const CMP: &str = "cmp";
pub const NUM: &str = "num";
pub const CMP_SOURCE: &str = include_str!("../../../std/cmp.mika");
pub const NUM_SOURCE: &str = include_str!("../../../std/num.mika");
pub const CMP_EXPORTS: &[&str] = &["min", "max", "compare", "clamp"];
pub const NUM_EXPORTS: &[&str] = &[
    "checked_add",
    "checked_sub",
    "checked_mul",
    "checked_div",
    "checked_rem",
    "checked_neg",
    "checked_abs",
    "checked_pow",
    "saturating_add",
    "saturating_sub",
    "saturating_mul",
    "saturating_neg",
    "saturating_abs",
];
pub const NUM_PRIVATE_HELPERS: &[&str] = &["num_mul_overflows"];

pub fn module(name: &str) -> Option<(&'static str, &'static [&'static str])> {
    match name {
        CMP => Some((CMP_SOURCE, CMP_EXPORTS)),
        NUM => Some((NUM_SOURCE, NUM_EXPORTS)),
        _ => None,
    }
}
