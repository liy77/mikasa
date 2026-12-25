//! Dependency commands, registry resolution, and project properties.

pub(crate) mod cargo_fetch;
mod commands;
pub(crate) mod kson;
pub(crate) mod presentation;
pub(crate) mod properties;
pub(crate) mod registry;

pub use commands::{init, install, install_all, list, remove};
