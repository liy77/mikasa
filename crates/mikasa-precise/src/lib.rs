//! Precise Mikasa: a line-oriented Mikasa surface over the full Rust language.
//!
//! `to_rust` translates Mikasa sources for the Rust backend and `from_rust` ports existing Rust
//! code to Mikasa. Both keep comments and layout, and `verify::round_trip` proves a port is
//! lossless by comparing syntax trees.

pub mod desugar;
pub mod lexer;
pub mod port;
pub mod verify;

pub use desugar::to_rust;
pub use port::from_rust;
