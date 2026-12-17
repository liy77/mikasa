//! Astra CLI: tree-walking interpreter for Mikasa.
//!
//! * `astra run <file>` — runs instantly (node/python style): interprets a
//!   `.crs` directly (no compilation step), merges local `.crs` imports,
//!   or executes a `.loy`. Imported Rust (`.rs`) runs via embedded wasm
//!   (compiled once + cached); non-exported `.rs` falls back to `cforge`.
//! * `astra build <file.crs>` — compiles to a portable `.loy` artifact
//!   (serialized AST + any imported `.rs` compiled to embedded wasm, so the
//!   artifact runs on any `astra` without rustc).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::rc::Rc;
use std::time::Duration;

use astra_vm::interp::Interpreter;
use astra_vm::project_config::{discover, ProjectConfig};
use astra_vm::test_services::TestServices;
use astra_vm::{loader, native_cli};
use clap::{Args, Parser, Subcommand};
mod astra_tools;
#[path = "astra_commands/fs_tools.rs"]
mod fs_tools;

#[derive(Parser)]
#[command(
    name = "astra",
    about = "Astra interpreter and native compiler for Mikasa"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Args)]
struct LockedBuild {
    /// Require unchanged inputs from the target's native source lock.
    #[arg(long)]
    locked: bool,
    /// Override the default astra.<target>.lock path.
    #[arg(long, requires = "locked", value_name = "FILE")]
    lockfile: Option<PathBuf>,
}

impl LockedBuild {
    fn options<'a>(
        &'a self,
        project: &'a ProjectInput,
    ) -> Option<native_cli::SourceLockOptions<'a>> {
        self.locked.then_some(native_cli::SourceLockOptions {
            root: project.config.as_ref().map(|config| config.root.as_path()),
            path: self.lockfile.as_deref(),
        })
    }
}

#[derive(Subcommand)]
enum Cmd {
    /// Find regular files by literal name in a directory tree.
    Fd(fs_tools::Fd),
    /// Measure the size of regular files in a directory tree.
    Du(fs_tools::Du),
    /// Select values from JSON files or stdin without an external jq.
    Jq(astra_tools::Jq),
    /// Interprets a `.crs` / `.mika` (instantly) or executes a `.loy` / `.ast`.
    ///
    /// Extra args after the file are forwarded to the program (`import { args } from mika`).
    /// Use 'astra run -- ARGS' to pass arguments when omitting FILE.
    Run {
        /// Check local heap ownership from source or a checked source package.
        #[arg(long)]
        owned: bool,
        /// Source or .ast artifact (defaults to the configured entry or main.mika).
        file: Option<PathBuf>,
        /// Arguments for the Mikasa program (after `--` or trailing).
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Compile and execute checked scalar Mikasa in process with Cranelift.
    Jit {
        /// Source file (default: configured entry or main.mika).
        file: Option<PathBuf>,
        /// Reuse compiled machine code for this many executions.
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=10000))]
        repeat: u32,
        /// WebAssembly execution fuel, reset before each execution.
        #[arg(long, default_value_t = 5_000_000_000, value_parser = clap::value_parser!(u64).range(1..))]
        fuel: u64,
        /// Report compilation and total execution time on stderr.
        #[arg(long)]
        timings: bool,
    },
    /// Recheck native Mikasa on source changes, reusing verified contracts.
    Watch {
        /// Source file (defaults to the configured entry or main.mika).
        file: Option<PathBuf>,
        #[arg(long, value_parser = clap::builder::PossibleValuesParser::new(native_cli::TARGETS))]
        target: Option<String>,
        /// Milliseconds between source checks (default: configuration or 250).
        #[arg(long, value_parser = clap::value_parser!(u64).range(25..=60000))]
        interval_ms: Option<u64>,
        /// Perform one check and exit (useful in CI).
        #[arg(long)]
        once: bool,
    },
    /// Run a test program in the VM with in-memory files and a deterministic clock.
    Test {
        /// Source or .ast artifact (defaults to the configured entry or main.mika).
        file: Option<PathBuf>,
        /// Initial Unix epoch in milliseconds.
        #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
        time_ms: i64,
        /// Import a host fixture as a virtual file: VIRTUAL_PATH=HOST_SOURCE.
        #[arg(long = "file", value_name = "VIRTUAL_PATH=HOST_SOURCE")]
        fixtures: Vec<String>,
    },
    /// Builds portable .ast bytecode or, with --native, an executable.
    Build {
        /// Source file (defaults to the configured entry or main.mika).
        file: Option<PathBuf>,
        /// Output file (default: same name with the matching extension).
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Emit a native executable instead of .ast bytecode.
        #[arg(long)]
        native: bool,
        /// Verify and package source for 'astra run --owned'.
        #[arg(long, conflicts_with = "native")]
        owned: bool,
        /// Native target (defaults to configuration or host).
        #[arg(long, requires = "native", value_parser = clap::builder::PossibleValuesParser::new(native_cli::TARGETS))]
        target: Option<String>,
        #[command(flatten)]
        lock: LockedBuild,
    },
    /// Build a standalone executable. Short for 'astra build --native'.
    Native {
        /// Source file (defaults to the configured entry or main.mika).
        file: Option<PathBuf>,
        /// Output executable path.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Native target (defaults to configuration or host).
        #[arg(long, value_parser = clap::builder::PossibleValuesParser::new(native_cli::TARGETS))]
        target: Option<String>,
        #[command(flatten)]
        lock: LockedBuild,
    },
    /// Record exact project-local inputs for a direct native build.
    Lock {
        /// Source file (defaults to the configured entry or main.mika).
        file: Option<PathBuf>,
        /// Lockfile path (default: astra.<target>.lock in the project root).
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Update an existing lock for the same target.
        #[arg(long)]
        update: bool,
        /// Native target (defaults to configuration or host).
        #[arg(long, value_parser = clap::builder::PossibleValuesParser::new(native_cli::TARGETS))]
        target: Option<String>,
    },
    /// List the native targets and the host default.
    Targets,
    /// Check source with Mikasa, or use --owned or --native to check an Astra subset.
    Check {
        /// Source file or checked source package (defaults to the configured entry or main.mika).
        file: Option<PathBuf>,
        /// Type + borrow check only (cargo check), without running Miri.
        #[arg(long = "no-miri", conflicts_with = "native")]
        no_miri: bool,
        /// Check the native subset without calling Mikasa, Cargo, or rustc.
        #[arg(long)]
        native: bool,
        /// Verify VM ownership without running a source or checked source package.
        #[arg(long, conflicts_with_all = ["native", "target", "no_miri", "locked", "lockfile"])]
        owned: bool,
        /// Native target (defaults to configuration or host).
        #[arg(long, requires = "native", value_parser = clap::builder::PossibleValuesParser::new(native_cli::TARGETS))]
        target: Option<String>,
        #[command(flatten)]
        lock: LockedBuild,
    },
}

struct ProjectInput {
    file: PathBuf,
    config: Option<ProjectConfig>,
}

impl ProjectInput {
    fn resolve(file: Option<PathBuf>) -> Result<Self, String> {
        // Explicit files use the project that contains them, not a possibly
        // unrelated configuration in the caller's working directory.
        let start = file
            .as_deref()
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let config = discover(start)?;
        let file = match file {
            Some(explicit) => explicit,
            None => match config.as_ref().and_then(|p| p.entry.as_ref()) {
                Some(entry) if entry.is_file() => entry.clone(),
                Some(entry) => {
                    return Err(format!(
                        "configured entry {} is not a file; set a valid entry or pass FILE",
                        entry.display()
                    ));
                }
                None => {
                    let local = PathBuf::from("main.mika");
                    if local.is_file() {
                        local
                    } else if let Some(entry) = config
                        .as_ref()
                        .map(|p| p.root.join("main.mika"))
                        .filter(|p| p.is_file())
                    {
                        entry
                    } else {
                        return Err(
                            "no entry file; pass FILE, set a project entry, or add main.mika"
                                .into(),
                        );
                    }
                }
            },
        };
        Ok(Self { file, config })
    }

    fn native_target<'a>(&'a self, explicit: Option<&'a str>) -> Option<&'a str> {
        explicit.or_else(|| {
            self.config
                .as_ref()
                .and_then(|p| p.native_target.as_deref())
        })
    }

    fn output(
        &self,
        explicit: Option<PathBuf>,
        extension: &str,
    ) -> Result<Option<PathBuf>, String> {
        if let Some(output) = explicit {
            return Ok(Some(output));
        }
        let Some(dir) = self.config.as_ref().and_then(|p| p.output_dir.as_ref()) else {
            return Ok(None);
        };
        let name = self.file.with_extension(extension);
        let name = name
            .file_name()
            .ok_or("could not derive output file name")?;
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("could not create output directory {}: {e}", dir.display()))?;
        Ok(Some(dir.join(name)))
    }

    fn watch_interval(&self, explicit: Option<u64>) -> Duration {
        Duration::from_millis(
            explicit
                .or_else(|| self.config.as_ref().and_then(|p| p.watch_interval_ms))
                .unwrap_or(250),
        )
    }
}

fn with_project(file: Option<PathBuf>, action: impl FnOnce(ProjectInput) -> ExitCode) -> ExitCode {
    match ProjectInput::resolve(file) {
        Ok(project) => action(project),
        Err(error) => {
            eprintln!("astra: {error}");
            ExitCode::FAILURE
        }
    }
}

fn with_entry(file: Option<PathBuf>, action: impl FnOnce(&Path) -> ExitCode) -> ExitCode {
    // With FILE supplied, run/test need no project defaults. This keeps a
    // portable artifact runnable independently from surrounding config.
    match file {
        Some(file) => action(&file),
        None => with_project(None, |project| action(&project.file)),
    }
}

fn parse_cli() -> Cli {
    // Clap cannot express both an optional first positional and a trailing
    // args vector without treating the last explicit FILE as an argument
    // when allow_missing_positional is enabled. Only intercept the deliberate
    // no-FILE spelling; let Clap handle all ordinary positional invocations.
    let mut raw = std::env::args_os();
    let executable = raw.next();
    let command = raw.next();
    let first = raw.next();
    if command.as_deref().is_some_and(|arg| arg == "run")
        && first.as_deref().is_some_and(|arg| arg == "--")
    {
        let args = raw
            .map(|arg| {
                arg.into_string().unwrap_or_else(|_| {
                    clap::Error::raw(
                        clap::error::ErrorKind::InvalidUtf8,
                        "Mikasa program arguments must be valid UTF-8",
                    )
                    .exit()
                })
            })
            .collect();
        Cli {
            cmd: Cmd::Run {
                file: None,
                args,
                owned: false,
            },
        }
    } else {
        Cli::parse_from(
            executable
                .into_iter()
                .chain(command)
                .chain(first)
                .chain(raw),
        )
    }
}

fn main() -> ExitCode {
    match parse_cli().cmd {
        Cmd::Fd(args) => args.run(),
        Cmd::Du(args) => args.run(),
        Cmd::Jq(args) => args.run(),
        Cmd::Run { file, args, owned } => with_entry(file, |file| {
            astra_vm::script_args::set(args);
            run(file, None, owned)
        }),
        #[cfg(feature = "jit")]
        Cmd::Jit {
            file,
            repeat,
            fuel,
            timings,
        } => with_entry(file, |path| {
            match astra_vm::jit::run(path, repeat, fuel, timings) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("astra jit: {error}");
                    ExitCode::FAILURE
                }
            }
        }),
        #[cfg(not(feature = "jit"))]
        Cmd::Jit { .. } => {
            eprintln!("astra jit: this binary was built without JIT support; rebuild with cargo build --release -p astra-vm --features jit");
            ExitCode::FAILURE
        }
        Cmd::Watch {
            file,
            target,
            interval_ms,
            once,
        } => with_project(file, |p| {
            report_native(astra_vm::watch::run(
                &p.file,
                p.native_target(target.as_deref()),
                p.watch_interval(interval_ms),
                once,
            ))
        }),
        Cmd::Test {
            file,
            time_ms,
            fixtures,
        } => with_entry(file, |file| match test_services(time_ms, &fixtures) {
            Ok(services) => {
                astra_vm::script_args::set(Vec::new());
                run(file, Some(services), false)
            }
            Err(error) => {
                eprintln!("astra test: {error}");
                ExitCode::FAILURE
            }
        }),
        Cmd::Build {
            file,
            output,
            native: false,
            owned,
            lock,
            ..
        } if !lock.locked => with_project(file, |p| {
            match p.output(output, astra_vm::source_ext::ARTIFACT) {
                Ok(output) if owned => {
                    match loader::build_owned_artifact(&p.file, output.as_deref()) {
                        Ok(path) => {
                            println!("compiled checked sources: {}", path.display());
                            ExitCode::SUCCESS
                        }
                        Err(error) => {
                            eprintln!("astra build --owned: {error}");
                            ExitCode::FAILURE
                        }
                    }
                }
                Ok(output) => build(&p.file, output.as_deref()),
                Err(error) => {
                    eprintln!("astra build: {error}");
                    ExitCode::FAILURE
                }
            }
        }),
        Cmd::Build {
            file,
            output,
            native: true,
            target,
            lock,
            ..
        }
        | Cmd::Native {
            file,
            output,
            target,
            lock,
        } => with_project(file, |p| {
            report_native(
                native_cli::build_with_config(
                    &p.file,
                    output.as_deref(),
                    p.native_target(target.as_deref()),
                    p.config
                        .as_ref()
                        .and_then(|config| config.output_dir.as_deref()),
                    lock.options(&p),
                )
                .map(|out| println!("compiled: {}", out.display())),
            )
        }),
        Cmd::Lock {
            file,
            output,
            update,
            target,
        } => with_project(file, |p| {
            report_native(
                native_cli::write_lock(
                    &p.file,
                    p.native_target(target.as_deref()),
                    native_cli::SourceLockOptions {
                        root: p.config.as_ref().map(|config| config.root.as_path()),
                        path: output.as_deref(),
                    },
                    update,
                )
                .map(|out| println!("locked: {}", out.display())),
            )
        }),
        Cmd::Check {
            file, owned: true, ..
        } => with_entry(file, |file| match loader::check_owned_input(file) {
            Ok(()) => {
                println!("checked ownership: {}", file.display());
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("astra check --owned: {error}");
                ExitCode::FAILURE
            }
        }),
        Cmd::Check {
            file,
            no_miri,
            native: false,
            lock,
            ..
        } if !lock.locked => with_project(file, |p| check(&p.file, no_miri)),
        Cmd::Check {
            file,
            native: true,
            target,
            lock,
            ..
        } => with_project(file, |p| {
            report_native(native_cli::check_with_lock(
                &p.file,
                p.native_target(target.as_deref()),
                lock.options(&p),
            ))
        }),
        Cmd::Build { .. } | Cmd::Check { .. } => {
            report_native(Err("--locked requires --native".into()))
        }
        Cmd::Targets => {
            print_targets();
            ExitCode::SUCCESS
        }
    }
}

fn print_targets() {
    let host = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    println!("Native executable targets (use --target NAME):");
    for target in native_cli::TARGETS {
        let format = match target {
            "linux-x86_64" => "Linux ELF (.native)",
            "windows-x86_64" => "Windows PE (.exe)",
            _ => "native executable",
        };
        let default = if target == host {
            " [host default]"
        } else {
            ""
        };
        println!("  {target:<16} {format}{default}");
    }
    if !native_cli::TARGETS.contains(&host.as_str()) {
        println!("This host requires an explicit native target.");
    }
    println!("Plain 'astra build' emits portable .ast bytecode instead.");
}

fn report_native(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("astra native: {err}");
            ExitCode::FAILURE
        }
    }
}

/// `astra check` delegates to `cforge check` (which transpiles + runs the Rust
/// checker with an automatically provisioned toolchain).
fn check(file: &Path, no_miri: bool) -> ExitCode {
    for cf in cforge_candidates() {
        let mut cmd = Command::new(&cf);
        cmd.arg("check").arg(file);
        if no_miri {
            cmd.arg("--no-miri");
        }
        if let Ok(status) = cmd.status() {
            return ExitCode::from(status.code().unwrap_or(1) as u8);
        }
    }
    eprintln!(
        "astra: could not find `mikasa` to check. Install mikasa and run: mikasa check {}",
        file.display()
    );
    ExitCode::FAILURE
}

fn test_services(time_ms: i64, fixtures: &[String]) -> Result<TestServices, String> {
    let mut services = TestServices::new(time_ms);
    for fixture in fixtures {
        let (virtual_path, host_path) = fixture
            .split_once('=')
            .filter(|(path, source)| !path.is_empty() && !source.is_empty())
            .ok_or_else(|| format!("expected --file VIRTUAL_PATH=HOST_SOURCE, got {fixture:?}"))?;
        let bytes = std::fs::read(host_path)
            .map_err(|e| format!("could not read fixture {host_path:?}: {e}"))?;
        services.seed_file(virtual_path, bytes)?;
    }
    Ok(services)
}

fn run(file: &Path, services: Option<TestServices>, owned: bool) -> ExitCode {
    let testing = services.is_some();
    // `.crs` and `.loy` still run; tell the user the recommended names once.
    if let Some(ext) = file.extension().and_then(|e| e.to_str()) {
        if let Some(note) = astra_vm::source_ext::legacy_note(ext) {
            eprintln!("note: {note}");
        }
    }
    // The loader filters config branches before either choosing the GUI host
    // or resolving imports. Binary artifacts retain their build-time choices.
    let resolved = match if owned {
        loader::resolve_owned_input(file).map(loader::RunInput::Program)
    } else {
        loader::resolve_run_input(file)
    } {
        Ok(loader::RunInput::Program(program)) => program,
        Ok(loader::RunInput::MocidaUi) if !testing => return run_mui(file),
        Ok(loader::RunInput::MocidaUi) => {
            eprintln!("astra test: the external MocidaUI host is not supported");
            return ExitCode::FAILURE;
        }
        Err(e) => {
            eprintln!("astra: {e}");
            return ExitCode::FAILURE;
        }
    };
    if resolved.program.source.contains("from cstd") {
        if let Some(warning) = astra_vm::source_ext::stdlib_deprecation("cstd") {
            eprintln!("warning: {warning}");
        }
    }

    if testing && (!resolved.rs_imports.is_empty() || !resolved.wasm_modules.is_empty()) {
        eprintln!("astra test: Rust, Cargo, and embedded Wasm imports are not supported");
        return ExitCode::FAILURE;
    }
    let mut interp = Interpreter::new();
    if let Some(services) = services {
        interp.set_test_services(services);
    }

    // A sibling `<file>.breakpoints` (one 1-based line per row) pauses the
    // run on those lines and prints each stop. This is the line-level
    // breakpoint the interpreter grew; the editor drives the same API.
    let bp_file = file.with_extension("breakpoints");
    let breakpoint_text = if testing {
        None
    } else {
        std::fs::read_to_string(&bp_file).ok()
    };
    if let Some(text) = breakpoint_text {
        let lines: Vec<usize> = text.lines().filter_map(|l| l.trim().parse().ok()).collect();
        if !lines.is_empty() {
            interp.set_breakpoints(lines);
            interp.on_break(std::rc::Rc::new(|info| {
                eprintln!("breakpoint: line {}: {}", info.line, info.text);
                astra_vm::interp::BreakAction::Continue
            }));
        }
    }

    // Wasm already embedded in a `.loy` — no rustc needed.
    for m in &resolved.wasm_modules {
        if let Err(e) = interp.register_wasm_bytes(&m.names, &m.bytes) {
            eprintln!("astra: embedded wasm failed to load: {e}");
            return ExitCode::FAILURE;
        }
    }

    // Compile Rust imports to Wasm and instantiate. A Cargo bridge is an
    // explicit, locked build; never bypass a bridge error through cforge
    // (including when a different import before it fails).
    let allow_fallback = !resolved.rs_imports.iter().any(|imp| imp.is_cargo());
    for imp in &resolved.rs_imports {
        let rt = match imp.load_wasm() {
            Ok(rt) => rt,
            Err(e) => {
                eprintln!(
                    "astra: could not run {} via wasm: {e}",
                    imp.path().display()
                );
                return if allow_fallback {
                    delegate_to_cforge(file)
                } else {
                    ExitCode::FAILURE
                };
            }
        };
        if let Some(missing) = imp.names.iter().find(|n| !rt.exports(n)) {
            eprintln!(
                "astra: `{missing}` from {} isn't exported",
                imp.path().display()
            );
            return if allow_fallback {
                delegate_to_cforge(file)
            } else {
                ExitCode::FAILURE
            };
        }
        interp.register_wasm(&imp.names, Rc::new(RefCell::new(rt)));
    }

    match if owned {
        interp.run_owned_program(&resolved.program)
    } else {
        interp.run_program(&resolved.program)
    } {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            let source = &resolved.program.source;
            let at = (e.span.start as usize).saturating_sub(2).min(source.len());
            let line = source.as_bytes()[..at]
                .iter()
                .filter(|b| **b == b'\n')
                .count()
                + 1;
            eprintln!(
                "astra: {}:{}: runtime error: {}",
                file.display(),
                line,
                e.message
            );
            if let Some(text) = source.lines().nth(line - 1) {
                eprintln!("  {}", text.trim());
            }
            for frame in &e.frames {
                eprintln!("  in {frame}");
            }
            ExitCode::FAILURE
        }
    }
}

/// Hand a MocidaUI `.mika` / `.mui` to a mocida-linked GUI host.
///
/// Looks for `ASTRA_GUI_BIN`, then sibling `astra-gui` / `astra` builds that
/// understand `ASTRA_MUI_PATH`. Without a host, prints how to run the file.
fn run_mui(file: &Path) -> ExitCode {
    let abs = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(p) = std::env::var("ASTRA_GUI_BIN") {
        if !p.is_empty() {
            candidates.push(PathBuf::from(p));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in ["astra-gui", "astra"] {
                let p = dir.join(name);
                if p != exe {
                    candidates.push(p);
                }
                #[cfg(windows)]
                {
                    let p = dir.join(format!("{name}.exe"));
                    if p != exe {
                        candidates.push(p);
                    }
                }
            }
        }
    }
    // Common in-tree build of the dual-mode host.
    candidates.push(PathBuf::from("astra-gui/target/debug/astra"));
    candidates.push(PathBuf::from("astra-gui/target/release/astra"));

    for bin in candidates {
        if !bin.is_file() {
            continue;
        }
        let mut cmd = Command::new(&bin);
        cmd.env("ASTRA_MUI_PATH", &abs);
        // Dual-mode host: `gui` opens the window; bare `astra` without subcommand
        // also enters GUI — prefer explicit `gui` when the binary looks like the
        // dual-mode one (same name as us would recurse forever, so we skip self).
        if let Ok(self_exe) = std::env::current_exe() {
            if bin == self_exe {
                continue;
            }
        }
        cmd.arg("gui");
        match cmd.status() {
            Ok(status) => return ExitCode::from(status.code().unwrap_or(1) as u8),
            Err(_) => continue,
        }
    }

    eprintln!(
        "astra: `{}` is a MocidaUI document (has `view` / `App()`).\n\
         Build the GUI host (astra-gui, needs mocida) and run:\n\
           ASTRA_MUI_PATH={} ASTRA_GUI_BIN=/path/to/astra-gui astra run {}\n\
         Or: ASTRA_MUI_PATH={} /path/to/astra-gui gui",
        file.display(),
        abs.display(),
        file.display(),
        abs.display()
    );
    ExitCode::FAILURE
}

fn build(file: &Path, output: Option<&Path>) -> ExitCode {
    let resolved = match loader::resolve_runnable_wasm(file) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("astra: {e}");
            return ExitCode::FAILURE;
        }
    };

    // Embed the Rust libraries as Wasm so the artifact needs neither Cargo
    // nor rustc to run.
    let mut modules = resolved.wasm_modules.clone();
    for imp in &resolved.rs_imports {
        match imp.compile_wasm() {
            Ok(bytes) => modules.push(astra_vm::bytecode::WasmModule {
                names: imp.names.clone(),
                bytes,
            }),
            Err(e) => {
                eprintln!(
                    "astra build: could not compile {} to wasm: {e}",
                    imp.path().display()
                );
                return ExitCode::FAILURE;
            }
        }
    }

    let out = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| file.with_extension(astra_vm::source_ext::ARTIFACT));
    let bytes = astra_vm::bytecode::compile(&resolved.program.items, &modules);
    match std::fs::write(&out, bytes) {
        Ok(()) => {
            if modules.is_empty() {
                println!("compiled: {}", out.display());
            } else {
                println!(
                    "compiled: {} ({} embedded wasm module(s))",
                    out.display(),
                    modules.len()
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("astra: could not write {}: {e}", out.display());
            ExitCode::FAILURE
        }
    }
}

/// Locates the `cforge` binary and runs `cforge run <file>`, propagating the
/// exit code. Looks beside the `astra` binary itself, then in PATH.
fn delegate_to_cforge(file: &Path) -> ExitCode {
    let candidates = cforge_candidates();
    for cf in &candidates {
        match Command::new(cf).arg("run").arg(file).status() {
            Ok(status) => {
                return ExitCode::from(status.code().unwrap_or(1) as u8);
            }
            Err(_) => continue,
        }
    }
    eprintln!(
        "astra: could not find `mikasa` to compile the Rust. \
         Install mikasa and run: mikasa run {}",
        file.display()
    );
    ExitCode::FAILURE
}

fn cforge_candidates() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let name = if cfg!(windows) {
                "mikasa.exe"
            } else {
                "mikasa"
            };
            v.push(dir.join(name));
        }
    }
    // fallback: resolve via PATH
    v.push(PathBuf::from("mikasa"));
    v
}
