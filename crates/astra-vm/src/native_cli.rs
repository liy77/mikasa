//! Native build entry point shared by the Astra and Mikasa command lines.
#![forbid(unsafe_code)]

use crate::native::{self, Target};
use mikasa_syntax::config::ConfigTarget;
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const TARGETS: [&str; 2] = ["linux-x86_64", "windows-x86_64"];

pub(crate) fn target(name: Option<&str>) -> Result<Target, String> {
    match name {
        Some("linux-x86_64") => Ok(Target::LinuxX64),
        Some("windows-x86_64") => Ok(Target::WindowsX64),
        Some(other) => Err(format!("unsupported native target: {other}")),
        None if cfg!(all(target_os = "linux", target_arch = "x86_64")) => Ok(Target::LinuxX64),
        None if cfg!(all(target_os = "windows", target_arch = "x86_64")) => Ok(Target::WindowsX64),
        None => Err("no native backend for this host; choose --target explicitly".into()),
    }
}

pub(crate) fn config(file: &Path, target: Target) -> Result<ConfigTarget<'static>, String> {
    if !matches!(
        file.extension().and_then(OsStr::to_str),
        Some("mika" | "crs")
    ) {
        return Err("native compilation expects .mika (or legacy .crs) source".into());
    }
    Ok(match target {
        Target::LinuxX64 => ConfigTarget::new("linux", "x86_64", "unix", "native"),
        Target::WindowsX64 => ConfigTarget::new("windows", "x86_64", "windows", "native"),
    })
}

fn artifact(file: &Path, target: Target) -> Result<Vec<u8>, String> {
    let config = config(file, target)?;
    let resolved = crate::loader::resolve_native_source(file, config)?;
    if !resolved.rs_imports.is_empty() || !resolved.wasm_modules.is_empty() {
        return Err("Rust and WebAssembly imports are not supported by the native backend".into());
    }
    native::compile_owned(resolved.program, target)
}

pub fn check(file: &Path, name: Option<&str>) -> Result<(), String> {
    artifact(file, target(name)?).map(|_| ())
}

pub fn build(file: &Path, output: Option<&Path>, name: Option<&str>) -> Result<PathBuf, String> {
    let target = target(name)?;
    let out = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| match target {
            Target::LinuxX64 => file.with_extension("native"),
            Target::WindowsX64 => file.with_extension("exe"),
        });
    let bytes = artifact(file, target)?;
    if out == file || (out.exists() && out.canonicalize().ok() == file.canonicalize().ok()) {
        return Err("refusing to overwrite the input source".into());
    }
    // Exclusive creation avoids truncated executables on symlinks, preserves
    // existing files (including imports), and is consistent across hosts.
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o755);
    }
    let mut handle = options
        .open(&out)
        .map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    if let Err(e) = handle.write_all(&bytes).and_then(|_| handle.flush()) {
        drop(handle);
        let _ = std::fs::remove_file(&out);
        return Err(format!("cannot write {}: {e}", out.display()));
    }
    Ok(out)
}
