//! Public surface and source for the host-independent data module.

pub const NAME: &str = "portable_data";
pub const SOURCE: &str = include_str!("../../../std/portable_data.mika");
pub const EXPORTS: &[&str] = &[
    "portable_scalar_count",
    "portable_utf8_to_bytes",
    "portable_scalar_slice_bytes",
    "portable_csv_row_count",
    "portable_relative_segments",
    "portable_utf8_to_scalars",
    "portable_scalars_to_utf8",
    "portable_utf8_to_utf16",
    "portable_utf16_to_scalars",
    "portable_utf16_to_utf8",
    "portable_csv_column_counts",
    "portable_csv_is_rectangular",
];

/// Unexported definitions required by the flat Astra AST resolver.
pub const PRIVATE_HELPERS: &[&str] = &["portable_path_sep", "portable_csv_validated_counts"];
