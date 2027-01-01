//! Mikasa language syntax: tokenizer + AST.
//!
//! Shared between `cforge` (the transpiler) and `mikasa-lsp` (the language
//! server). The transpiler ignores `ast` and walks tokens directly; the LSP
//! ignores the transpiler's emit pass and walks the AST.

#![allow(
    clippy::borrow_interior_mutable_const,
    clippy::declare_interior_mutable_const,
    clippy::doc_lazy_continuation,
    clippy::if_same_then_else,
    clippy::manual_strip,
    clippy::module_inception,
    clippy::needless_late_init,
    clippy::redundant_locals,
    clippy::to_string_trait_impl,
    clippy::unnecessary_unwrap,
    clippy::while_let_loop
)]

pub mod analyze;
pub mod ast;
pub mod builtin_catalog;
pub mod builtin_imports;
pub mod capabilities;
pub mod cfg;
pub mod comptime;
pub mod config;
pub mod contracts;
pub mod crate_namespace;
pub mod deprecated;
pub mod derives;
pub mod expr;
pub mod ext;
pub mod file_import;
pub mod import_aliases;
pub mod inheritance;
pub mod invariants;
pub mod labels;
pub mod lexicon;
pub mod link;
pub mod macros;
pub mod module_access;
pub mod named_imports;
pub mod old_names;
pub mod portable_data;
pub mod portable_std;
pub mod program;
pub mod property_wrappers;
pub mod repr;
pub mod rust_forms;
pub mod spelling;
pub mod sugar;
pub mod tokenizer;
pub mod utils;
pub mod visibility;

// Re-exports so existing tokenizer code that wrote `crate::ConsumedTrait`
// (originally from the cforge crate root) keeps compiling.
pub use utils::*;
