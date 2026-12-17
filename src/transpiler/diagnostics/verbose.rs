use colored::Colorize;

use crate::transpiler::{MIKASA_PATH, MIKASA_VERSION, VERSION};

#[path = "../../../std/path_lookup.rs"]
mod path_lookup;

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
    if !is_verbose() {
        return;
    }
    vprint!("📂 Mikasa path: {}", (*MIKASA_PATH).blue());
    for (program, label, glyph) in [("cargo", "Cargo", "📦"), ("rustc", "Rustc", "🦀")] {
        let path = path_lookup::lookup_path_program(program);
        if path.is_empty() {
            vprint!("{glyph} {label} not found on PATH");
        } else {
            vprint!("{glyph} {label} found at: {}", path.blue());
        }
    }
    vprint!("Mikasa transpiler v{}", VERSION);
    vprint!("Using Mikasa v{}", MIKASA_VERSION);
}
