use colored::Colorize;
use std::process::Command;

use crate::transpiler::{MIKASA_PATH, MIKASA_VERSION, VERSION};

pub fn is_verbose() -> bool {
    std::env::var_os("CFORGE_VERBOSE").is_some_and(|value| value == "1")
}

#[macro_export]
macro_rules! vprint {
    ($($arg:tt)*) => {
        if $crate::transpiler::diagnostics::verbose::is_verbose() {
            println!($($arg)*);
        }
    };
}

pub fn print_toolchain() {
    // The path probes only feed verbose output, so skip two subprocesses
    // on every normal transpile/check/run.
    if !is_verbose() {
        return;
    }
    vprint!("📂 Mikasa path: {}", (*MIKASA_PATH).blue());
    let cargo_output = if cfg!(windows) {
        Command::new("where")
            .arg("cargo")
            .output()
            .unwrap_or_else(|_| panic!("Failed to execute 'where cargo'"))
    } else {
        Command::new("which")
            .arg("cargo")
            .output()
            .unwrap_or_else(|_| panic!("Failed to execute 'which cargo'"))
    };

    let cargo_path = String::from_utf8_lossy(&cargo_output.stdout);

    vprint!("📦 Cargo found at: {}", cargo_path.trim().blue());

    let rustc_output = if cfg!(windows) {
        Command::new("where")
            .arg("rustc")
            .output()
            .unwrap_or_else(|_| panic!("Failed to execute 'where rustc'"))
    } else {
        Command::new("which")
            .arg("rustc")
            .output()
            .unwrap_or_else(|_| panic!("Failed to execute 'which rustc'"))
    };

    let rustc_path = String::from_utf8_lossy(&rustc_output.stdout);

    vprint!("🦀 Rustc found at: {}", rustc_path.trim().blue());
    vprint!("Mikasa transpiler v{}", VERSION);
    vprint!("Using Mikasa v{}", MIKASA_VERSION);
}
