//! Native build entry point shared by the Astra and Mikasa command lines.
#![forbid(unsafe_code)]

mod atomic;
mod csv_text;
mod fs;
mod json;
mod text_data;
mod time;

use crate::native::{self, Target};
use crate::native_lock::{self, Manifest, SourceTrace};
use mikasa_syntax::config::ConfigTarget;
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const TARGETS: [&str; 2] = ["linux-x86_64", "windows-x86_64"];

#[derive(Clone, Copy)]
pub struct SourceLockOptions<'a> {
    /// Project config root when present, otherwise the entry file directory.
    pub root: Option<&'a Path>,
    /// Override the target-specific lockfile path, relative to the caller.
    pub path: Option<&'a Path>,
}

impl SourceLockOptions<'_> {
    fn location<'a>(&'a self, source: &'a Path, target: Target) -> (&'a Path, PathBuf) {
        let root = self.root.unwrap_or_else(|| {
            source
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(Path::new("."))
        });
        let path = self.path.map_or_else(
            || native_lock::default_path(root, target),
            Path::to_path_buf,
        );
        (root, path)
    }
}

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

fn artifact(
    file: &Path,
    target: Target,
    trace: Option<SourceTrace>,
    require_service: bool,
) -> Result<(Vec<u8>, Option<Manifest>), String> {
    let config = config(file, target)?;
    let (mut resolved, manifest) = match trace {
        Some(trace) => {
            let (resolved, trace) =
                crate::loader::resolve_locked_native_source(file, config, trace)?;
            (resolved, Some(trace.finish(target)?))
        }
        None => (crate::loader::resolve_native_source(file, config)?, None),
    };
    if !resolved.rs_imports.is_empty() || !resolved.wasm_modules.is_empty() {
        return Err("Rust and WebAssembly imports are not supported by the native backend".into());
    }
    let native_text = text_data::link(&mut resolved.program, manifest.is_some())?;
    let native_csv = csv_text::link(&mut resolved.program, manifest.is_some())?;
    let native_json = json::link(&mut resolved.program, manifest.is_some())?;
    let native_fs = fs::link(&mut resolved.program, manifest.is_some(), target)?;
    let native_atomic = atomic::link(&mut resolved.program, manifest.is_some())?;
    let native_sync = crate::native_contract::link_sync(&mut resolved.program, manifest.is_some())?;
    let native_time = time::link(&mut resolved.program, manifest.is_some())?;
    let bytes = if native_text
        || native_csv
        || native_json
        || native_fs
        || native_atomic
        || native_sync
        || native_time
    {
        let checked = crate::native_contract::prepare_native_text(resolved.program)?;
        native::compile_checked_requiring_service(&checked, target, require_service)?
    } else {
        native::compile_owned_requiring_service(resolved.program, target, require_service)?
    };
    Ok((bytes, manifest))
}

fn verify(
    file: &Path,
    target: Target,
    lock: Option<SourceLockOptions<'_>>,
) -> Result<Vec<u8>, String> {
    let trace = lock
        .map(|lock| {
            let (root, path) = lock.location(file, target);
            SourceTrace::new(root, Some(Manifest::read(&path, target)?))
        })
        .transpose()?;
    artifact(file, target, trace, false).map(|(bytes, _)| bytes)
}

/// Compile a companion-backed image only if the actual direct native codegen
/// emits the service transport. The trusted result is not inferred from the
/// image's contents or source-controlled magic strings.
pub(crate) fn service_artifact(
    file: &Path,
    target: Target,
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    let (bytes, _) = artifact(file, target, None, true)?;
    if bytes.len() as u64 > max_bytes {
        return Err("native service image exceeds size limit".into());
    }
    Ok(bytes)
}

/// Snapshot all inputs to a checked native build without writing an executable.
pub fn write_lock(
    file: &Path,
    name: Option<&str>,
    lock: SourceLockOptions<'_>,
    update: bool,
) -> Result<PathBuf, String> {
    let target = target(name)?;
    let (root, path) = lock.location(file, target);
    let trace = SourceTrace::new(root, None)?;
    let (_, manifest) = artifact(file, target, Some(trace), false)?;
    manifest
        .expect("native lock requested a trace")
        .write(&path, target, update)?;
    Ok(path)
}

pub fn check(file: &Path, name: Option<&str>) -> Result<(), String> {
    check_with_lock(file, name, None)
}

pub fn check_with_lock(
    file: &Path,
    name: Option<&str>,
    lock: Option<SourceLockOptions<'_>>,
) -> Result<(), String> {
    verify(file, target(name)?, lock).map(|_| ())
}

pub fn build(file: &Path, output: Option<&Path>, name: Option<&str>) -> Result<PathBuf, String> {
    build_with_config(file, output, name, None, None)
}

pub fn build_with_config(
    file: &Path,
    output: Option<&Path>,
    name: Option<&str>,
    configured_output: Option<&Path>,
    lock: Option<SourceLockOptions<'_>>,
) -> Result<PathBuf, String> {
    build_with_size_limit(file, output, name, configured_output, lock, None)
}

/// Refuse an over-budget native artifact before creating any output path.
pub fn build_with_size_limit(
    file: &Path,
    output: Option<&Path>,
    name: Option<&str>,
    configured_output: Option<&Path>,
    lock: Option<SourceLockOptions<'_>>,
    max_bytes: Option<u64>,
) -> Result<PathBuf, String> {
    let target = target(name)?;
    let bytes = verify(file, target, lock)?;
    if let Some(limit) = max_bytes.filter(|limit| bytes.len() as u64 > *limit) {
        return Err(format!(
            "native executable is {} bytes and exceeds the {}-byte limit; no output written",
            bytes.len(),
            limit
        ));
    }
    let file_name = file.with_extension(match target {
        Target::LinuxX64 => "native",
        Target::WindowsX64 => "exe",
    });
    let out = match (output, configured_output) {
        (Some(output), _) => output.to_path_buf(),
        (None, Some(dir)) => {
            let name = file_name
                .file_name()
                .ok_or("could not derive output file name")?;
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("could not create output directory {}: {e}", dir.display()))?;
            dir.join(name)
        }
        (None, None) => file_name,
    };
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
