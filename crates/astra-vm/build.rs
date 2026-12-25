#[path = "../../build_support/windows_stack.rs"]
mod windows_stack;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../build_support/windows_stack.rs");
    windows_stack::configure_windows_cli_stack();
}
