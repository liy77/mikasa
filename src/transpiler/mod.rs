//! Rust transpiler and its supporting CLI features. Astra's native/VM pipeline
//! lives in the separate `astra-vm` crate.

pub mod build;
pub(crate) mod c_library;
pub mod cache;
pub mod diagnostics;
pub(crate) mod node_library;
pub mod packages;
pub mod source;
pub mod ui;
pub mod update;

use once_cell::sync::Lazy;

const VERSION: &str = env!("CFORGE_VERSION");
const MIKASA_VERSION: &str = env!("MIKASA_VERSION");
static MIKASA_PATH: Lazy<String> = Lazy::new(|| std::env::var("MIKASA_PATH").unwrap());
