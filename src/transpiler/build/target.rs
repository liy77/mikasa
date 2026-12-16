//! Compile generated Rust for an explicit build target.

use std::{fs, path, process::Command};

use super::{cargo_progress::cargo_with_spinner, manifest::get_toml_package_name};
use crate::transpiler::diagnostics::pretty;

/// Resolve a user-friendly target name to the canonical Rust triple.
/// Pass-through for anything that's already a triple (contains `-`).
pub fn resolve_target(name: &str) -> &str {
    match name {
        "windows" | "win" | "win64" => "x86_64-pc-windows-msvc",
        "windows-gnu" | "win-gnu" => "x86_64-pc-windows-gnu",
        "linux" | "linux64" => "x86_64-unknown-linux-gnu",
        "linux-musl" => "x86_64-unknown-linux-musl",
        "macos" | "mac" | "darwin" | "osx" => "x86_64-apple-darwin",
        "macos-arm" | "mac-arm" | "m1" | "m2" => "aarch64-apple-darwin",
        "linux-arm" | "linux-aarch64" => "aarch64-unknown-linux-gnu",
        "wasm" | "wasm32" => "wasm32-unknown-unknown",
        // Already a full triple or unknown alias — pass through (Cargo will validate).
        _ => name,
    }
}

fn target_os_label(triple: &str) -> &'static str {
    if triple.contains("windows") {
        "windows"
    } else if triple.contains("apple") {
        "macos"
    } else if triple.contains("wasm") {
        "wasm"
    } else if triple.contains("linux") {
        "linux"
    } else {
        "native"
    }
}

fn target_exe_ext(triple: &str) -> &'static str {
    if triple.contains("windows") {
        ".exe"
    } else {
        ""
    }
}

/// Ensure the rustup target toolchain is installed, silently skipping if
/// rustup is not available (the user may be using a custom toolchain).
fn ensure_target_installed(triple: &str) {
    let already_installed = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .map(|o| {
            let out = String::from_utf8_lossy(&o.stdout).to_string();
            out.lines().any(|l| l.trim() == triple)
        })
        .unwrap_or(false);

    if already_installed {
        return;
    }

    pretty::step(&format!("rustup target add {triple}"));
    let ok = Command::new("rustup")
        .args(["target", "add", triple])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if !ok {
        pretty::warn(&format!(
            "Could not add {triple} via rustup. \
             If you need a cross-linker, try `cargo install cross` \
             and run `cross build --target {triple}` in dist/rust/ manually."
        ));
    }
}

/// Cargo-build the dist project for a specific Rust triple and copy the
/// resulting binary to `dist/<name>-<os>[.exe]`.
///
/// Returns the path to the output binary, or `None` on build failure.
pub fn build_for_target(triple: &str, release: bool, output: &path::Path) -> Option<path::PathBuf> {
    ensure_target_installed(triple);
    let build_dir = output.join("rust");

    let label = target_os_label(triple);
    let profile = if release { "release" } else { "debug" };

    let mut cmd = Command::new("cargo");
    cmd.arg("build").arg("--target").arg(triple);
    if release {
        cmd.arg("--release");
    }
    cmd.current_dir(&build_dir);

    let ok = cargo_with_spinner(
        cmd,
        &format!("compiling for {label}"),
        &format!("Built for {label}"),
    );
    if !ok {
        pretty::fail(&format!(
            "Build failed for target {triple}. \
             Cross-compiling requires a compatible linker on this host. \
             Alternative: `cargo install cross` then `cross build --target {triple}` in dist/rust/."
        ));
        return None;
    }

    let name = get_toml_package_name(&build_dir);
    let ext = target_exe_ext(triple);
    let src = build_dir.join(format!("target/{triple}/{profile}/{name}{ext}"));

    let dest = output.join(format!("{name}-{label}{ext}"));

    match fs::copy(&src, &dest) {
        Ok(_) => {
            pretty::ok(&format!("→  {}", dest.display()));
            Some(dest)
        }
        Err(e) => {
            pretty::warn(&format!(
                "Compiled OK but could not copy to dist/: {e}\n  Binary at: {}",
                src.display()
            ));
            Some(src)
        }
    }
}
