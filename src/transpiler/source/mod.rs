//! Entry points for transpiling standalone sources and Mikasa packages.

mod files;
pub(crate) mod interop;
mod project;

pub use files::compile;
pub use project::{transpile_crs_project, transpile_crs_project_to};

use std::{path, process::Command};

/// True when `project_dir` looks like a Mikasa lib/bin package.
pub fn is_mikasa_package(project_dir: &path::Path) -> bool {
    project::is_mikasa_package(project_dir)
}

pub fn ensure_mikasa_dep_built(pkg_dir: &path::Path) -> Result<(), String> {
    if is_mikasa_package(pkg_dir) {
        return transpile_crs_project(pkg_dir).map(|_| ()).map_err(|e| {
            format!(
                "could not transpile Mikasa package {}: {e}",
                pkg_dir.display()
            )
        });
    }
    let dist_cargo = pkg_dir.join("dist/rust/Cargo.toml");
    if dist_cargo.is_file() {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let status = Command::new(exe)
        .args(["-c", "-i", "."])
        .current_dir(pkg_dir)
        .status()
        .map_err(|e| format!("could not transpile {}: {e}", pkg_dir.display()))?;
    if status.success() && dist_cargo.is_file() {
        Ok(())
    } else {
        Err(format!(
            "could not transpile Mikasa package {}",
            pkg_dir.display()
        ))
    }
}
