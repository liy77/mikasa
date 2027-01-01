//! Astra (formerly Alloy): tree-walking interpreter for Mikasa.

pub mod bytecode;
pub use mikasa_tools as cli_tools;
mod cpu_platform;
mod debug_location;
#[path = "../../../std/kv_store.rs"]
mod kv_store;
#[path = "../../../std/native_c_runtime.rs"]
mod native_c_runtime;
mod system_gallery;
mod system_permissions;
mod system_platform;
/// File extensions shared with the rest of the toolchain.
pub use mikasa_syntax::ext as source_ext;
pub mod build_cache;
mod codable;
pub mod env;
pub mod error;
mod generics;
pub mod guarded_http;
pub mod hosted_file;
pub mod hosted_json;
pub mod hosted_native_services;
#[cfg(feature = "crypto")]
pub mod hosted_pqc;
pub mod interp;
pub mod intrinsics;
#[cfg(feature = "jit")]
pub mod jit;
mod lifetimes;
pub mod loader;
pub mod named_tests;
pub mod native;
pub mod native_arm64;
pub mod native_cli;
pub mod native_contract;
mod native_derives;
mod native_ir;
mod native_lock;
pub mod native_rust_import;
mod native_services;
mod native_shared;
mod native_sync;
mod native_time;
mod owned_artifact;
pub mod packaged;
mod portable_host;
#[cfg(feature = "jit")]
#[cfg(feature = "crypto")]
pub mod pqc_jit;
#[cfg(feature = "crypto")]
mod pqc_profile;
pub mod project_config;
pub mod reflect;
mod run_cache;
mod rust_only_concurrency;
pub mod script_args;
pub mod service_host;
pub mod source_packages;
mod stdin_peek;
pub mod stdlib;
mod stdlib_data;
pub mod stdlib_ext;
#[cfg_attr(not(feature = "crypto"), path = "stdlib_pqc_off.rs")]
mod stdlib_pqc;
mod stdlib_text_data;
pub mod terminal;
pub mod test_services;
#[path = "../../../std/text_data.rs"]
mod text_data;
pub mod value;
pub mod wasm;
pub mod watch;
#[path = "../../../std/zlib_bytes.rs"]
mod zlib_bytes;
