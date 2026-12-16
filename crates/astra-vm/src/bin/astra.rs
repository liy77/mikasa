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
use astra_vm::test_services::TestServices;
use astra_vm::{loader, native_cli};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "astra",
    about = "Astra interpreter and native compiler for Mikasa"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Interprets a `.crs` / `.mika` (instantly) or executes a `.loy` / `.ast`.
    ///
    /// Extra args after the file are forwarded to the program (`import { args } from mika`).
    /// Example: `astra run main.mika -- detect --verbose`
    Run {
        file: PathBuf,
        /// Arguments for the Mikasa program (after `--` or trailing).
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Recheck native Mikasa on source changes, reusing verified contracts.
    Watch {
        file: PathBuf,
        #[arg(long, value_parser = clap::builder::PossibleValuesParser::new(native_cli::TARGETS))]
        target: Option<String>,
        /// Milliseconds between source checks.
        #[arg(long, default_value_t = 250, value_parser = clap::value_parser!(u64).range(25..=60000))]
        interval_ms: u64,
        /// Perform one check and exit (useful in CI).
        #[arg(long)]
        once: bool,
    },
    /// Run a test program in the VM with in-memory files and a deterministic clock.
    Test {
        file: PathBuf,
        /// Initial Unix epoch in milliseconds.
        #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
        time_ms: i64,
        /// Import a host fixture as a virtual file: VIRTUAL_PATH=HOST_SOURCE.
        #[arg(long = "file", value_name = "VIRTUAL_PATH=HOST_SOURCE")]
        fixtures: Vec<String>,
    },
    /// Builds portable .ast bytecode or, with --native, an executable.
    Build {
        file: PathBuf,
        /// Output path (default: same name with the `.ast` extension).
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Emit a native executable instead of .ast bytecode.
        #[arg(long)]
        native: bool,
        /// Native target (defaults to host).
        #[arg(long, requires = "native", value_parser = clap::builder::PossibleValuesParser::new(native_cli::TARGETS))]
        target: Option<String>,
    },
    /// Checks a `.crs` with real Rust (borrow checker + Miri) — delegates to cforge,
    /// which provisions the toolchain automatically.
    Check {
        file: PathBuf,
        /// Type + borrow check only (cargo check), without running Miri.
        #[arg(long = "no-miri", conflicts_with = "native")]
        no_miri: bool,
        /// Check the native subset without calling Mikasa, Cargo, or rustc.
        #[arg(long)]
        native: bool,
        /// Native target (defaults to host).
        #[arg(long, requires = "native", value_parser = clap::builder::PossibleValuesParser::new(native_cli::TARGETS))]
        target: Option<String>,
    },
}

fn main() -> ExitCode {
    match Cli::parse().cmd {
        Cmd::Run { file, args } => {
            astra_vm::script_args::set(args);
            run(&file, None)
        }
        Cmd::Watch {
            file,
            target,
            interval_ms,
            once,
        } => report_native(astra_vm::watch::run(
            &file,
            target.as_deref(),
            Duration::from_millis(interval_ms),
            once,
        )),
        Cmd::Test {
            file,
            time_ms,
            fixtures,
        } => match test_services(time_ms, &fixtures) {
            Ok(services) => {
                astra_vm::script_args::set(Vec::new());
                run(&file, Some(services))
            }
            Err(error) => {
                eprintln!("astra test: {error}");
                ExitCode::FAILURE
            }
        },
        Cmd::Build {
            file,
            output,
            native: false,
            ..
        } => build(&file, output.as_deref()),
        Cmd::Build {
            file,
            output,
            native: true,
            target,
        } => report_native(
            native_cli::build(&file, output.as_deref(), target.as_deref())
                .map(|out| println!("compiled: {}", out.display())),
        ),
        Cmd::Check {
            file,
            no_miri,
            native: false,
            ..
        } => check(&file, no_miri),
        Cmd::Check {
            file,
            native: true,
            target,
            ..
        } => report_native(native_cli::check(&file, target.as_deref())),
    }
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

fn run(file: &Path, services: Option<TestServices>) -> ExitCode {
    let testing = services.is_some();
    // `.crs` and `.loy` still run; tell the user the recommended names once.
    if let Some(ext) = file.extension().and_then(|e| e.to_str()) {
        if let Some(note) = astra_vm::source_ext::legacy_note(ext) {
            eprintln!("note: {note}");
        }
    }
    // The loader filters config branches before either choosing the GUI host
    // or resolving imports. Binary artifacts retain their build-time choices.
    let resolved = match loader::resolve_run_input(file) {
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

    match interp.run_program(&resolved.program) {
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
