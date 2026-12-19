//! Public surface and source for the host-independent data module.

pub const NAME: &str = "portable_data";
pub const SOURCE: &str = include_str!("../../../std/portable_data.mika");
pub const EXPORTS: &[&str] = &[
    "portable_scalar_count",
    "portable_utf8_to_bytes",
    "portable_scalar_slice_bytes",
    "portable_csv_row_count",
    "portable_relative_segments",
];

/// Unexported definitions required by the flat Astra AST resolver.
pub const PRIVATE_HELPERS: &[&str] = &["portable_path_sep"];
