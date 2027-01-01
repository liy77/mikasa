//! The choice between the static and the dynamic native compiler.

use super::*;
use crate::interp::compiled::{self, Access, Image};
use mikasa_syntax::program::{ImportKind, Item, Program};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Only the static compiler.
    Strict,
    /// The static compiler, then the dynamic one for what it cannot compile.
    Auto,
    /// Only the dynamic compiler.
    Dynamic,
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub mode: Mode,
    /// Grants the host services of the native gateway.
    pub services: bool,
    pub gui: bool,
}

const NEEDS_SERVICES: &str = "this program uses the network and requires --services";

fn debug() -> bool {
    std::env::var_os("MIKASA_DEBUG_VALUES").is_some()
}

thread_local! {
    /// Every refusal of the static checkers on this thread.
    static SEEN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(super) fn remember(refused: &str) {
    SEEN.with(|seen| seen.borrow_mut().push(refused.to_owned()));
}

fn forget() {
    SEEN.with(|seen| seen.borrow_mut().clear());
}

/// Whether a refusal names a mistake that dynamic code would hide or only
/// find when it runs.
fn is_fault(refused: &str) -> bool {
    const FAULTS: &[&str] = &[
        "cannot assign to immutable `",
        "duplicate parameter",
        "unknown local `",
        "unknown record field",
        "duplicate record field",
        "incomplete record initializer",
        "unknown enum variant",
        "` has no field `",
        "` has no variant `",
        "missing field `",
        "can perform IO",
        "forbidden in native mode",
        "break/continue outside a loop",
    ];
    if FAULTS.iter().any(|f| refused.contains(f))
        || (refused.contains("duplicate function") && !refused.contains("reserved or"))
    {
        return true;
    }
    const PLACES: &[&str] = &[
        "function argument",
        "return value",
        "condition",
        "logical operator",
        "logical negation",
        "unary minus",
        "range start",
        "range end",
    ];
    let scalar = |t: &str| matches!(t, "Int" | "Bool" | "Str");
    refused
        .rsplit_once(" requires ")
        .is_some_and(|(place, types)| {
            PLACES.iter().any(|p| place.ends_with(p))
                && types
                    .split_once(", got ")
                    .is_some_and(|(want, got)| scalar(want) && scalar(got))
        })
}

fn has_entry(program: &Program) -> bool {
    program.items.iter().any(|item| match item {
        Item::Stmt(_) => true,
        Item::Function { name, .. } => name == "main",
        _ => false,
    })
}

fn prepare(file: &Path, access: Access, refused: Option<&str>) -> Result<Image, String> {
    check_source_path(file)?;
    if !compiled::supported() {
        return Err("dynamic native code requires x86-64 on Windows or Linux".into());
    }
    let resolved = crate::loader::resolve_runnable_wasm(file)?;
    let program = &resolved.program;
    let guarded = program.items.iter().any(|item| {
        matches!(item, Item::Import { path, kind, .. }
            if !matches!(kind, ImportKind::File) && path.trim_matches(['\'', '"']) == "http_guarded")
    });
    if guarded {
        return Err("@http_guarded needs --guarded-http".into());
    }
    let mut wasm = resolved.wasm_modules.clone();
    if let Some(refused) = refused {
        let mut seen = SEEN.with(|seen| std::mem::take(&mut *seen.borrow_mut()));
        seen.push(refused.to_owned());
        if seen
            .iter()
            .any(|r| is_fault(r) || keeps_refusal(r, program))
        {
            return Err("the static checker found a fault".into());
        }
        if !has_entry(program) {
            return Err("no main function or top-level statements".into());
        }

        if !resolved.rs_imports.is_empty() || !wasm.is_empty() {
            return Err("Rust imports need --trust or --dynamic".into());
        }
        crate::bytecode::check_portable_imports(&program.items)?;
        let network = program.items.iter().any(|item| {
            matches!(item, Item::Import { path, kind: ImportKind::Items(_), .. }
                if matches!(path.trim_matches(['\'', '"']), "net" | "ws" | "http"))
        });
        if network && access != Access::Host {
            return Err(NEEDS_SERVICES.into());
        }
    }
    for import in &resolved.rs_imports {
        wasm.push(crate::bytecode::WasmModule {
            names: import.names.clone(),
            bytes: import.compile_wasm()?,
        });
    }
    let image = compiled::compile(program, wasm, access)?;
    if refused.is_some() {
        if let Some(fault) = image.faults().first() {
            return Err(fault.clone());
        }
    }
    Ok(image)
}

/// The dynamic image for a refused program, or the refusal.
fn instead(
    file: &Path,
    options: Options,
    access: Access,
    refused: String,
) -> Result<Image, String> {
    if options.mode == Mode::Strict {
        return Err(refused);
    }
    match prepare(file, access, Some(&refused)) {
        Ok(image) => {
            if debug() {
                eprintln!("dynamic native code: {refused}");
            }
            Ok(image)
        }
        Err(why) if why == NEEDS_SERVICES => Err(why),
        Err(why) => {
            if debug() {
                eprintln!("dynamic native code refused: {why}");
            }
            Err(refused)
        }
    }
}

/// `mikasa run` on this computer.
pub fn run(
    file: &Path,
    name: Option<&str>,
    working_dir: &Path,
    args: &[String],
    local_libraries: bool,
    timeout: u64,
    options: Options,
) -> Result<i32, String> {
    if options.services && !compiled::supported() {
        return Err("native services requires Windows x64 or Linux x86-64".into());
    }
    if super::apple::host() && name.is_none() && options.mode != Mode::Dynamic {
        return super::apple::run(file, working_dir, args);
    }
    let host = target(None)?;
    if target(name)? != host {
        return Err("cannot run a cross-target executable; use mikasa build --target".into());
    }
    forget();
    let access = match (options.services, local_libraries) {
        (true, _) => Access::Host,
        (false, true) => Access::Local,
        (false, false) => Access::None,
    };
    let image = if options.mode == Mode::Dynamic {
        prepare(file, access, None)?
    } else if options.services {
        if file.extension().and_then(OsStr::to_str) != Some("mika") || !file.is_file() {
            return Err(
                "native-services requires an explicit .mika source, not a prebuilt binary".into(),
            );
        }
        if timeout > 3600 {
            return Err("native service timeout must be 0 (none) or 1..3600 seconds".into());
        }
        match service_artifact(file, host, crate::hosted_native_services::MAX_IMAGE) {
            Ok(bytes) => {
                return crate::hosted_native_services::run_image(bytes, host, false, timeout)
                    .map(i32::from)
            }
            Err(refused) => instead(file, options, access, refused)?,
        }
    } else {
        match kept_artifact(file, host, false) {
            Ok(artifact) => {
                return launch(artifact, host, None, working_dir, args, local_libraries)
            }
            Err(refused) => instead(file, options, access, refused)?,
        }
    };
    std::env::set_current_dir(working_dir)
        .map_err(|e| format!("{}: {e}", working_dir.display()))?;
    compiled::run(
        image,
        args.to_vec(),
        if options.services { timeout } else { 0 },
    )
}

/// `mikasa build` without a lock. With `services` the executable carries
/// the host of its services.
pub fn build(
    file: &Path,
    output: Option<&Path>,
    name: Option<&str>,
    configured_output: Option<&Path>,
    max_bytes: Option<u64>,
    options: Options,
) -> Result<PathBuf, String> {
    let host = target(None).ok().filter(|_| compiled::supported());
    let selected = target(name).ok();
    let own = options.services || options.gui || options.mode == Mode::Dynamic;
    let Some(host) = host.filter(|h| Some(*h) == selected) else {
        if own {
            return Err(
                "--dynamic, --services and --gui build only for the x86-64 host of this computer"
                    .into(),
            );
        }
        return build_with_size_limit(file, output, name, configured_output, None, max_bytes);
    };
    let extension = match host {
        Target::LinuxX64 => "native",
        Target::WindowsX64 => "exe",
    };
    let write =
        |bytes: &[u8]| write_image(file, output, configured_output, max_bytes, bytes, extension);
    forget();
    let access = if options.services {
        Access::Host
    } else {
        Access::Local
    };
    if options.mode == Mode::Dynamic {
        crate::bytecode::check_portable_imports(
            &crate::loader::resolve_runnable_wasm(file)?.program.items,
        )?;
        return write(&prepare(file, access, None)?.executable(options.gui)?);
    }
    let made = if options.services {
        match service_artifact(file, host, crate::hosted_native_services::MAX_IMAGE) {
            Ok(bytes) => return write(&compiled::hosted_executable(&bytes, options.gui)?),
            Err(refused) if refused.contains("does not use the native service gateway") => {
                verify(file, host, None)
            }
            // A program with no services builds like any other.
            Err(refused) => verify(file, host, None).map_err(|_| refused),
        }
    } else {
        verify(file, host, None)
    };
    match made {
        Ok(mut artifact) => {
            if options.gui {
                if !native::pe::without_console(&mut artifact.bytes) {
                    return Err("--gui requires a Windows executable".into());
                }
                native::pe::seal(&mut artifact.bytes);
            }
            write(&artifact.bytes)
        }
        Err(refused) => write(&instead(file, options, access, refused)?.executable(options.gui)?),
    }
}
