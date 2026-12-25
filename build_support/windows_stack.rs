// Windows defaults executable stacks to 1 MiB. The AST interpreter and
// compiler have nested Rust frames (especially in unoptimized builds),
// while Unix hosts normally provide several MiB to the main thread.
// Reserve 8 MiB of virtual address space for the CLI main thread. Windows
// still commits pages on demand and retains the normal stack guard.
pub fn configure_windows_cli_stack() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
        Ok("msvc") => println!("cargo:rustc-link-arg-bins=/STACK:8388608"),
        Ok("gnu") => println!("cargo:rustc-link-arg-bins=-Wl,--stack,8388608"),
        _ => {}
    }
}
