//! Cargo-backed build and run entry points.

mod cargo_progress;
pub mod configuration;
mod manifest;
mod refinements;
mod target;

pub(crate) use cargo_progress::cargo_with_spinner;
pub use manifest::generate_toml;
pub use target::{build_for_target, resolve_target};

use std::{path, process::Command};

use crate::transpiler::diagnostics::{pretty, verbose};
use manifest::{get_toml_package_name, get_toml_package_version};

pub fn run(output: &path::Path) -> i32 {
    run_with_args(output, &[])
}

pub fn run_with_args(output: &path::Path, args: &[String]) -> i32 {
    pretty::head("Building and running project");
    let build_dir = output.join("rust");

    let target = std::env::var("CFORGE_TARGET").ok();
    let release = std::env::var("CFORGE_RELEASE")
        .map(|v| v == "1")
        .unwrap_or(false);

    // Cross-compile: produce the binary for the target OS but don't try to
    // execute it — you can't run a foreign binary on this host.
    if let Some(ref triple) = target {
        return i32::from(build_for_target(triple, release, output).is_none());
    }

    // Cargo run already builds and supplies the platform loader/runner
    // environment. The normal path must not start a second build just to
    // show progress. Keep structured progress for explicit verbose sessions.
    if verbose::is_verbose() && pretty::is_tty() {
        let mut build_cmd = Command::new("cargo");
        build_cmd.arg("build");
        if release {
            build_cmd.arg("--release");
        }
        build_cmd.current_dir(&build_dir);
        let ok = cargo_with_spinner(build_cmd, "compiling (cargo build)", "Build successful");
        if !ok {
            return 1;
        }
    }

    println!(
        "{} {} v{}:\n",
        pretty::arrow(),
        pretty::emphasis(&get_toml_package_name(&build_dir)),
        pretty::emphasis(&get_toml_package_version(&build_dir)),
    );

    // Run. Inherit stdio so interactive programs (input(), prompts, ...) work.
    let mut run_cmd = Command::new("cargo");
    run_cmd.arg("run").arg("--quiet");
    if !pretty::stderr_color() {
        run_cmd.arg("--color=never");
    }
    if release {
        run_cmd.arg("--release");
    }
    // The program runs where it was invoked, so relative paths mean the same as
    // on the other backends; only Cargo is pointed at the generated manifest.
    match std::env::current_dir() {
        Ok(root) if root.is_absolute() && root.is_dir() => {
            run_cmd.env("MIKASA_RUN_ROOT", &root);
            run_cmd
                .arg("--manifest-path")
                .arg(root.join(&build_dir).join("Cargo.toml"));
        }
        _ => {
            run_cmd.current_dir(&build_dir);
        }
    }
    if !args.is_empty() {
        run_cmd.arg("--").args(args);
    }
    run_cmd.stdin(std::process::Stdio::inherit());
    run_cmd.stdout(std::process::Stdio::inherit());
    run_cmd.stderr(std::process::Stdio::inherit());
    match run_cmd.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            pretty::fail(&format!("failed to execute cargo run: {e}"));
            1
        }
    }
}
