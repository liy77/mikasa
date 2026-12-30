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
/// Drives package resolution on one runtime that starts on first use. The
/// rest of the CLI stays outside it, so the VM, JIT and HTTP clients can run
/// their own event loops. The runtime lives for the whole process because the
/// shared registry client keeps connections on it.
pub(crate) fn block_on<F: std::future::Future>(future: F) -> F::Output {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        return tokio::task::block_in_place(|| handle.block_on(future));
    }
    static RUNTIME: Lazy<tokio::runtime::Runtime> = Lazy::new(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("mikasa-packages")
            .enable_all()
            .build()
            .expect("failed to start the package runtime")
    });
    RUNTIME.block_on(future)
}

static MIKASA_PATH: Lazy<String> = Lazy::new(|| std::env::var("MIKASA_PATH").unwrap());
