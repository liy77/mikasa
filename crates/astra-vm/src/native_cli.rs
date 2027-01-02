//! Native build entry point shared by the Astra and Mikasa command lines.
#![forbid(unsafe_code)]

mod apple;
mod atomic;
mod csv_text;
pub mod dynamic;
pub(crate) mod extended;
mod fs;
mod json;
pub(crate) mod library;
mod text_data;
#[cfg(feature = "jit")]
pub(crate) use text_data::link_jit_buffer;
pub(crate) mod time;

use crate::native::{self, NativeArtifact, Target};
use crate::native_arm64 as object;
use crate::native_lock::{self, Manifest, SourceTrace};
use mikasa_syntax::config::ConfigTarget;
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Targets that produce an executable without any other tool.
pub const TARGETS: [&str; 2] = ["linux-x86_64", "windows-x86_64"];
/// Every target of `build` and `check`: executables, then arm64 objects for a platform linker.
pub const BUILD_TARGETS: [&str; 10] = [
    TARGETS[0],
    TARGETS[1],
    object::TARGETS[0],
    object::TARGETS[1],
    object::TARGETS[2],
    object::TARGETS[3],
    object::TARGETS[4],
    object::TARGETS[5],
    object::TARGETS[6],
    object::TARGETS[7],
];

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
        Some("linux-x86_64" | "linux") => Ok(Target::LinuxX64),
        Some("windows-x86_64" | "windows") => Ok(Target::WindowsX64),
        Some(other) if object::Target::named(other).is_some() => Err(format!(
            "{other} makes an object file for a platform linker: use mikasa build or check, \
             without a lock"
        )),
        Some(other) => Err(format!("unsupported native target: {other}")),
        None if cfg!(all(target_os = "linux", target_arch = "x86_64")) => Ok(Target::LinuxX64),
        None if cfg!(all(target_os = "windows", target_arch = "x86_64")) => Ok(Target::WindowsX64),
        None => Err("no native backend for this host; choose --target explicitly".into()),
    }
}

pub(crate) fn check_source_path(file: &Path) -> Result<(), String> {
    if !matches!(
        file.extension().and_then(OsStr::to_str),
        Some("mika" | "crs")
    ) {
        return Err("native compilation expects .mika (or legacy .crs) source".into());
    }
    Ok(())
}

pub(crate) fn config(file: &Path, target: Target) -> Result<ConfigTarget<'static>, String> {
    check_source_path(file)?;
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
) -> Result<(NativeArtifact, Option<Manifest>), String> {
    if trace.is_none() {
        return match plain_artifact(file, target, None, require_service) {
            Err(refused) => {
                extended_artifact(file, target, require_service, refused).map(|made| (made, None))
            }
            done => done,
        };
    }
    plain_artifact(file, target, trace, require_service)
}

/// A second attempt, for refused programs only, with the extended lowering.
fn extended_artifact(
    file: &Path,
    target: Target,
    require_service: bool,
    refused: String,
) -> Result<NativeArtifact, String> {
    let Ok(source) = std::fs::read_to_string(file) else {
        return Err(refused);
    };
    if !extended::candidate(&source) {
        return Err(refused);
    }
    let config = config(file, target)?;
    let once = |hosted: bool| {
        let resolved = match extended::enabled(|| {
            crate::loader::resolve_direct_source(file, config, hosted)
        }) {
            Ok(resolved) => resolved,
            Err(e) => return (false, Err(e)),
        };
        if !extended::marked(&resolved.program) {
            return (false, Err(refused.clone()));
        }
        let codecs = library::has_codecs(&resolved.program);
        (codecs, compile(resolved, target, false, require_service))
    };
    let attempt = match once(require_service) {
        (true, Err(first)) => once(true).1.map_err(|_| first),
        (_, done) => done,
    };
    attempt.map_err(|e| {
        if e.contains(extended::DIAGNOSTIC) {
            e
        } else {
            refused
        }
    })
}

fn plain_artifact(
    file: &Path,
    target: Target,
    trace: Option<SourceTrace>,
    require_service: bool,
) -> Result<(NativeArtifact, Option<Manifest>), String> {
    let config = config(file, target)?;
    let (resolved, manifest) = match trace {
        Some(trace) => {
            let (resolved, trace) =
                crate::loader::resolve_locked_native_source(file, config, trace)?;
            (resolved, Some(trace.finish(target)?))
        }
        None => (
            crate::loader::resolve_direct_source(file, config, require_service)?,
            None,
        ),
    };
    let bytes = compile_direct(resolved, file, target, manifest.is_some(), require_service)?;
    Ok((bytes, manifest))
}

/// [`compile`], keeping the hosted `@crypto` when the standalone codecs do not fit.
fn compile_direct(
    resolved: crate::loader::Resolved,
    file: &Path,
    target: Target,
    locked: bool,
    require_service: bool,
) -> Result<NativeArtifact, String> {
    let codecs = library::has_codecs(&resolved.program);
    match compile(resolved, target, locked, require_service) {
        Err(refused) if codecs => {
            let hosted = crate::loader::resolve_direct_source(file, config(file, target)?, true)?;
            compile(hosted, target, locked, require_service).map_err(|_| refused)
        }
        done => done,
    }
}

/// What `artifact` makes without a lock, from the kept image when nothing changed.
fn kept_artifact(
    file: &Path,
    target: Target,
    require_service: bool,
) -> Result<NativeArtifact, String> {
    let place = crate::run_cache::Place::of(file, target, require_service);
    if let Some(kept) = place.as_ref().and_then(crate::run_cache::Place::load) {
        return Ok(kept);
    }
    let Some(place) = place else {
        return artifact(file, target, None, require_service).map(|(bytes, _)| bytes);
    };
    let config = config(file, target)?;
    let (resolved, seen) =
        match crate::loader::resolve_kept_native_source(file, config, require_service) {
            Ok(found) => found,
            Err(refused) => return extended_artifact(file, target, require_service, refused),
        };
    let made = match compile_direct(resolved, file, target, false, require_service) {
        Ok(made) => made,
        Err(refused) => return extended_artifact(file, target, require_service, refused),
    };
    if let Some(inputs) = seen.inputs() {
        place.store(&inputs, &made);
    }
    Ok(made)
}

/// What the last attempt for a refused program starts from.
type LastTry = Option<(mikasa_syntax::program::Program, library::Claimed)>;

fn last_try(program: &mikasa_syntax::program::Program, claimed: &library::Claimed) -> LastTry {
    library::may_lower_values(program).then(|| (program.clone(), claimed.clone()))
}

/// A program that the established checker found at fault stays refused: the
/// broader lowering copies vectors and would hide the fault.
fn keeps_refusal(refused: &str, program: &mikasa_syntax::program::Program) -> bool {
    const FAULTS: &[&str] = &[
        "use of moved or dropped vector",
        "a loop backedge must preserve which outer vectors are live",
        "cannot change immutable vector",
        "cannot replace an immutable vector",
        "only a mutable vector may be replaced",
        "cannot change a shared vector parameter",
        "while evaluating its operands",
        "cannot write through a read-only slice",
        "an exclusive vector parameter needs &mut owner",
        "use of dropped",
        "resource is already dropped",
        "conflicting loan of",
        "while borrowed by",
        "while reborrowed by",
        "cannot write through shared loan",
        "cannot mutably borrow immutable",
        "cannot mutably reborrow shared loan",
        "loan outlives its owner",
    ];
    if refused.contains("inside a checked value block")
        || refused.contains("inside a native value block")
    {
        // `match` arms and `while let` bodies may leave; operands may not.
        return crate::native_contract::values::leaves_operand(program);
    }
    if refused.contains("function tail requires") && refused.ends_with("got Unit") {
        return true;
    }
    // The first name quoted is the variable at fault.
    let name = refused.split('`').nth(1).unwrap_or("");
    if refused.contains("use of moved or dropped vector")
        && crate::native_contract::values::walks(program, name)
    {
        // `for` reads the elements and leaves the vector in place.
        return false;
    }
    FAULTS.iter().any(|fault| refused.contains(fault))
}

/// Programs the established paths accept keep their exact output. A refused
/// one is tried once more with the broader lowering of values.
fn or_values<T>(
    done: Result<T, String>,
    last: LastTry,
    target: Target,
    hosted: bool,
    compile: impl Fn(mikasa_syntax::program::Program) -> Result<T, String>,
) -> Result<T, String> {
    let refused = match done {
        Ok(image) => return Ok(image),
        Err(refused) => refused,
    };
    dynamic::remember(&refused);
    let Some((mut program, claimed)) = last else {
        return Err(refused);
    };
    if keeps_refusal(&refused, &program) {
        return Err(refused);
    }
    let again = (!hosted).then(|| (program.clone(), claimed.clone()));
    let mut attempt = library::lower_values(&mut program, claimed, target, hosted)
        .and_then(|()| compile(program));
    if let (Err(e), Some((mut program, claimed))) = (&attempt, again) {
        // The program turned out to use the service gateway.
        if e.contains("cannot coexist with the native service gateway") {
            attempt = library::lower_values(&mut program, claimed, target, true)
                .and_then(|()| compile(program));
        }
    }
    attempt.map_err(|e| {
        dynamic::remember(&e);
        if refused.starts_with(library::NEEDS_VALUES)
            || std::env::var_os("MIKASA_DEBUG_VALUES").is_some()
        {
            e
        } else {
            refused
        }
    })
}

fn compile(
    mut resolved: crate::loader::Resolved,
    target: Target,
    locked: bool,
    require_service: bool,
) -> Result<NativeArtifact, String> {
    if !resolved.rs_imports.is_empty() || !resolved.wasm_modules.is_empty() {
        return Err("Rust and WebAssembly imports are not supported by the native backend".into());
    }
    let shared = resolved.program.items.iter().any(|item| {
        matches!(item, mikasa_syntax::program::Item::Function { name, .. } if name == "mika_shared_state__")
    });
    if shared {
        let why = "actors share their state, which the static native backend cannot do yet";
        dynamic::remember(why);
        return Err(why.into());
    }
    crate::native_shared::refuse(&resolved.program).inspect_err(|e| dynamic::remember(e))?;
    let extended = extended::lower(&mut resolved.program)?;
    let claimed = library::claim(&mut resolved.program, locked)?;
    let native_text = text_data::link(&mut resolved.program, locked)?;
    let native_csv = csv_text::link(&mut resolved.program, locked)?;
    let native_json = json::link(&mut resolved.program, locked, claimed.json)?;
    let native_fs = fs::link(&mut resolved.program, locked, target)?;
    let native_atomic = atomic::link(&mut resolved.program, locked)?;
    let native_sync = crate::native_contract::link_sync(&mut resolved.program, locked)?;
    let native_time = time::link(&mut resolved.program, locked)?;
    let linked = extended
        || native_text
        || native_csv
        || native_json
        || native_fs
        || native_atomic
        || native_sync
        || native_time;
    let last = if locked || extended {
        None
    } else {
        last_try(&resolved.program, &claimed)
    };
    let done = compile_linked(
        resolved,
        claimed,
        target,
        locked,
        require_service,
        extended,
        linked,
    );
    or_values(done, last, target, require_service, |program| {
        let checked = crate::native_contract::prepare_native_text(program)?;
        native::compile_checked_requiring_service(&checked, target, require_service)
    })
}

fn compile_linked(
    mut resolved: crate::loader::Resolved,
    claimed: library::Claimed,
    target: Target,
    locked: bool,
    require_service: bool,
    extended: bool,
    linked: bool,
) -> Result<NativeArtifact, String> {
    let native_library = library::link(&mut resolved.program, claimed, target)?;
    if extended && !native_library {
        library::extend_fully(&mut resolved.program, target)?;
    }
    let text = |program| {
        let checked = crate::native_contract::prepare_native_text(program)?;
        native::compile_checked_requiring_service(&checked, target, require_service)
    };
    if native_library {
        return text(resolved.program);
    }
    let direct = |program| {
        let checked = crate::native_contract::prepare_direct_text(program)?;
        native::compile_checked_requiring_service(&checked, target, require_service)
    };
    // Programs the established paths accept keep their exact output. Only a
    // refused program is tried again with the text operations of direct codegen.
    let retry =
        (!locked && library::may_extend(&resolved.program)).then(|| resolved.program.clone());
    let refused = if linked {
        match text(resolved.program) {
            Ok(image) => return Ok(image),
            Err(refused) => refused,
        }
    } else {
        let plain_retry = (!locked).then(|| resolved.program.clone());
        match native::compile_owned_requiring_service(resolved.program, target, require_service) {
            Ok(image) => return Ok(image),
            Err(plain) if plain.contains("need direct native codegen") => match plain_retry {
                Some(program) => match direct(program) {
                    Ok(image) => return Ok(image),
                    Err(refused) => refused,
                },
                None => plain,
            },
            Err(plain) => plain,
        }
    };
    let Some(mut retry) = retry else {
        return Err(refused);
    };
    let vectors = library::extend(&mut retry, target)?;
    match if linked { text(retry) } else { direct(retry) } {
        Ok(image) => Ok(image),
        Err(extended) if vectors => Err(extended),
        Err(_) => Err(refused),
    }
}

/// An arm64 object of one program, for the linker of the platform.
fn object_file(file: &Path, target: object::Target) -> Result<Vec<u8>, String> {
    check_source_path(file)?;
    let resolved = crate::loader::resolve_direct_source(file, target.config(), false)?;
    let codecs = library::has_codecs(&resolved.program);
    match object_of(resolved, target) {
        Err(refused) if codecs => {
            let hosted = crate::loader::resolve_direct_source(file, target.config(), true)?;
            object_of(hosted, target).map_err(|_| refused)
        }
        done => done,
    }
}

fn object_of(
    mut resolved: crate::loader::Resolved,
    target: object::Target,
) -> Result<Vec<u8>, String> {
    if !resolved.rs_imports.is_empty() || !resolved.wasm_modules.is_empty() {
        return Err("Rust and WebAssembly imports are not supported by the native backend".into());
    }
    let program = &mut resolved.program;
    let claimed = library::claim(program, false)?;
    text_data::link(program, false)?;
    csv_text::link(program, false)?;
    json::link(program, false, claimed.json)?;
    // Only the path separator depends on this target, and Apple's is the one of Linux.
    fs::link(program, false, Target::LinuxX64)?;
    atomic::link(program, false)?;
    crate::native_contract::link_sync(program, false)?;
    time::link(program, false)?;
    let compile = |program| {
        let checked = crate::native_contract::prepare_native_text(program)?;
        object::compile(&checked, target)
    };
    let last = last_try(program, &claimed);
    let done = object_linked(resolved.program, claimed, &compile);
    or_values(done, last, Target::LinuxX64, false, compile)
}

fn object_linked(
    mut program: mikasa_syntax::program::Program,
    claimed: library::Claimed,
    compile: &dyn Fn(mikasa_syntax::program::Program) -> Result<Vec<u8>, String>,
) -> Result<Vec<u8>, String> {
    if library::link(&mut program, claimed, Target::LinuxX64)? || !library::may_extend(&program) {
        return compile(program);
    }
    let mut retry = program.clone();
    let refused = match compile(program) {
        Ok(image) => return Ok(image),
        Err(refused) => refused,
    };
    let vectors = library::extend(&mut retry, Target::LinuxX64)?;
    match compile(retry) {
        Ok(image) => Ok(image),
        Err(extended) if vectors => Err(extended),
        Err(_) => Err(refused),
    }
}

fn verify(
    file: &Path,
    target: Target,
    lock: Option<SourceLockOptions<'_>>,
) -> Result<NativeArtifact, String> {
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
    let bytes = kept_artifact(file, target, true)?.bytes;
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
    if let (Some(target), None) = (name.and_then(object::Target::named), &lock) {
        return object_file(file, target).map(|_| ());
    }
    if apple::host() && name.is_none() && lock.is_none() {
        return object_file(file, object::Target::Macos).map(|_| ());
    }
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
    let object = name
        .and_then(object::Target::named)
        .filter(|_| lock.is_none());
    let (bytes, extension) = match object {
        Some(target) => (object_file(file, target)?, "o"),
        None if apple::host() && name.is_none() && lock.is_none() => {
            let linked = apple::link(file)?;
            let bytes = std::fs::read(linked.executable()).map_err(|e| e.to_string())?;
            (bytes, "native")
        }
        None => {
            let target = target(name)?;
            let extension = match target {
                Target::LinuxX64 => "native",
                Target::WindowsX64 => "exe",
            };
            (verify(file, target, lock)?.bytes, extension)
        }
    };
    let out = write_image(
        file,
        output,
        configured_output,
        max_bytes,
        &bytes,
        extension,
    )?;
    if object.is_some() {
        write_object_runtime(&out)?;
    }
    Ok(out)
}

/// Writes the image of a closed hosted profile that the caller authorized.
/// `make` receives the selected target and returns the checked image.
pub fn build_closed(
    file: &Path,
    output: Option<&Path>,
    name: Option<&str>,
    configured_output: Option<&Path>,
    max_bytes: Option<u64>,
    make: impl FnOnce(Target) -> Result<Vec<u8>, String>,
) -> Result<PathBuf, String> {
    check_source_path(file)?;
    let target = target(name)?;
    let bytes = make(target)?;
    let extension = match target {
        Target::LinuxX64 => "native",
        Target::WindowsX64 => "exe",
    };
    write_image(
        file,
        output,
        configured_output,
        max_bytes,
        &bytes,
        extension,
    )
}

/// The first Rust or Cargo adapter that `file` still needs, and whether it
/// uses any adapter. Nothing is compiled or executed here.
pub fn missing_adapter(
    file: &Path,
    name: Option<&str>,
) -> Result<(Option<crate::native_rust_import::Missing>, bool), String> {
    let config = config(file, target(name)?)?;
    Ok(crate::native_rust_import::watch(|| {
        let _ = crate::loader::resolve_direct_source(file, config, false);
    }))
}

fn write_image(
    file: &Path,
    output: Option<&Path>,
    configured_output: Option<&Path>,
    max_bytes: Option<u64>,
    bytes: &[u8],
    extension: &str,
) -> Result<PathBuf, String> {
    if let Some(limit) = max_bytes.filter(|limit| bytes.len() as u64 > *limit) {
        return Err(format!(
            "native output is {} bytes and exceeds the {}-byte limit; no output written",
            bytes.len(),
            limit
        ));
    }
    let file_name = file.with_extension(extension);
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
    // An earlier build is replaced; anything else that exists (sources, data,
    // links) is preserved by the exclusive creation below.
    if replaceable(&out) {
        replace(&out, bytes)?;
        return Ok(out);
    }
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
    if let Err(e) = handle.write_all(bytes).and_then(|_| handle.flush()) {
        drop(handle);
        let _ = std::fs::remove_file(&out);
        return Err(format!("cannot write {}: {e}", out.display()));
    }
    Ok(out)
}

/// Installs a cached build at `output`, replacing only an earlier executable.
/// A failed install leaves a prior file unchanged.
pub(crate) fn install_output(artifact: &Path, output: &Path) -> bool {
    if !output.exists() {
        return std::fs::copy(artifact, output).is_ok();
    }
    if !replaceable(output) {
        return false;
    }
    let name = output.file_name().unwrap_or_default().to_string_lossy();
    let temp = output.with_file_name(format!(".{name}.{}.inst", std::process::id()));
    match std::fs::copy(artifact, &temp).and_then(|_| std::fs::rename(&temp, output)) {
        Ok(()) => true,
        Err(_) => {
            let _ = std::fs::remove_file(&temp);
            false
        }
    }
}

/// Whether `path` is a regular file holding a native executable (PE, ELF or Mach-O).
pub(crate) fn replaceable(path: &Path) -> bool {
    let mut magic = [0u8; 4];
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
        && std::fs::File::open(path)
            .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic))
            .is_ok()
        && (magic.starts_with(b"MZ") || magic == *b"\x7fELF" || magic == [0xcf, 0xfa, 0xed, 0xfe])
}

/// Writes beside `out` and renames over it, so a failed write keeps the old
/// executable and hard links to it are not truncated.
fn replace(out: &Path, bytes: &[u8]) -> Result<(), String> {
    let name = out.file_name().unwrap_or_default().to_string_lossy();
    let temp = out.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o755);
    }
    let mut handle = options
        .open(&temp)
        .map_err(|e| format!("cannot create {}: {e}", temp.display()))?;
    let written = handle.write_all(bytes).and_then(|_| handle.flush());
    drop(handle);
    written
        .and_then(|_| std::fs::rename(&temp, out))
        .map_err(|e| {
            let _ = std::fs::remove_file(&temp);
            format!("cannot replace {} (is it running?): {e}", out.display())
        })
}

/// Puts the support library next to an object, replacing only an earlier copy of it.
fn write_object_runtime(object: &Path) -> Result<(), String> {
    let path = object.with_file_name("mikasa_aot_rt.c");
    let heading = object::RUNTIME.lines().nth(1).unwrap_or_default();
    match std::fs::read_to_string(&path) {
        Ok(text) if text == object::RUNTIME => return Ok(()),
        Ok(text) if text.lines().nth(1) != Some(heading) => {
            return Err(format!(
                "{} is not Mikasa's runtime; move it to build here",
                path.display()
            ))
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("cannot read {}: {e}", path.display()))
        }
        _ => {}
    }
    std::fs::write(&path, object::RUNTIME)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Run one checked host-native executable with inherited stdio. Temporary
/// output is exclusive and private; no Cargo, VM or PATH-based executable is
/// used. Services remain explicit host authority via the companion command.
pub fn run_source(
    file: &Path,
    name: Option<&str>,
    lock: Option<SourceLockOptions<'_>>,
    working_dir: &Path,
    args: &[String],
) -> Result<i32, String> {
    run_source_with_libraries(file, name, lock, working_dir, args, false)
}

/// Allow the Native launcher to link local computation without granting external services.
pub fn run_source_with_libraries(
    file: &Path,
    name: Option<&str>,
    lock: Option<SourceLockOptions<'_>>,
    working_dir: &Path,
    args: &[String],
    local_libraries: bool,
) -> Result<i32, String> {
    if apple::host() && name.is_none() && lock.is_none() {
        return apple::run(file, working_dir, args);
    }
    let host = target(None)?;
    let selected = target(name)?;
    if selected != host {
        return Err("cannot run a cross-target executable; use mikasa build --target".into());
    }
    let artifact = match lock {
        Some(_) => verify(file, selected, lock)?,
        None => kept_artifact(file, selected, false)?,
    };
    launch(artifact, selected, lock, working_dir, args, local_libraries)
}

fn launch(
    artifact: NativeArtifact,
    selected: Target,
    lock: Option<SourceLockOptions<'_>>,
    working_dir: &Path,
    args: &[String],
    local_libraries: bool,
) -> Result<i32, String> {
    if artifact.has_service {
        if local_libraries && args.is_empty() && lock.is_none() {
            return crate::hosted_native_services::run_local(artifact.bytes, selected)
                .map(i32::from);
        }
        return Err(
            "this program requires the native service companion; use mikasa run --services FILE"
                .into(),
        );
    }

    struct Scratch {
        dir: PathBuf,
        image: PathBuf,
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.image);
            let _ = std::fs::remove_dir(&self.dir);
        }
    }
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let scratch = (0..64)
        .find_map(|_| {
            let dir = std::env::temp_dir().join(format!(
                "mikasa-run-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            #[cfg(unix)]
            let created = {
                use std::os::unix::fs::DirBuilderExt;
                std::fs::DirBuilder::new().mode(0o700).create(&dir)
            };
            #[cfg(not(unix))]
            let created = std::fs::create_dir(&dir);
            match created {
                Ok(()) => {
                    let filename = if selected == Target::WindowsX64 {
                        "program.exe"
                    } else {
                        "program.native"
                    };
                    Some(Ok(Scratch {
                        image: dir.join(filename),
                        dir,
                    }))
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(error) => Some(Err(format!(
                    "native run: cannot create temporary directory: {error}"
                ))),
            }
        })
        .transpose()?
        .ok_or("native run: cannot allocate temporary directory")?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o700);
    }
    options
        .open(&scratch.image)
        .and_then(|mut file| file.write_all(&artifact.bytes))
        .map_err(|error| format!("native run: cannot write executable: {error}"))?;
    let status = std::process::Command::new(&scratch.image)
        .current_dir(working_dir)
        .args(args)
        .status()
        .map_err(|error| format!("native run: launch failed: {error}"))?;
    Ok(status.code().unwrap_or(1))
}

#[cfg(test)]
mod installer_tests {
    use super::*;

    #[test]
    fn install_output_refuses_non_executable() {
        let dir = std::env::temp_dir().join(format!("mikasa-install-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let artifact = dir.join("artifact.bin");
        let output = dir.join("data.txt");
        std::fs::write(&artifact, b"new").unwrap();
        std::fs::write(&output, b"old").unwrap();
        assert!(!install_output(&artifact, &output));
        assert_eq!(std::fs::read(&output).unwrap(), b"old");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_output_keeps_old_executable_when_install_fails() {
        let dir = std::env::temp_dir().join(format!("mikasa-install-fail-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let artifact = dir.join("artifact.bin");
        let output = dir.join("app");
        std::fs::write(&artifact, b"\x7fELFnew").unwrap();
        std::fs::write(&output, b"\x7fELFold").unwrap();
        assert!(!install_output(Path::new("/nonexistent/volume/artifact"), &output));
        assert_eq!(std::fs::read(&output).unwrap(), b"\x7fELFold");
        assert!(install_output(&artifact, &output));
        assert_eq!(std::fs::read(&output).unwrap(), b"\x7fELFnew");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn installer_source_emits_real_service_images_for_both_targets() {
        let source =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../installer-gui/installer.mika");
        for (target, magic) in [
            (Target::LinuxX64, b"\x7fELF".as_slice()),
            (Target::WindowsX64, b"MZ".as_slice()),
        ] {
            let bytes = service_artifact(&source, target, 64 * 1024 * 1024).unwrap();
            assert!(bytes.starts_with(magic));
            // The service_artifact call itself requires generated broker
            // instructions; a freestanding image cannot pass this test.
            assert!(bytes.len() > 1024);
        }
    }
}
