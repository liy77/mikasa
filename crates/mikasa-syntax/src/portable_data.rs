//! Public surface and source for the host-independent data module.

pub const NAME: &str = "portable_data";
pub const SOURCE: &str = include_str!("../../../std/portable_data.mika");
pub const EXPORTS: &[&str] = &[
    "portable_scalar_count",
    "portable_csv_row_count",
    "portable_relative_segments",
];
