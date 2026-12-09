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

use astra_vm::interp::Interpreter;
use astra_vm::loader;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "astra", about = "Astra interpreter for Mikasa")]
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
    /// Compiles a `.crs` to a portable `.loy` artifact.
    Build {
        file: PathBuf,
        /// Output path (default: same name with the `.ast` extension).
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Checks a `.crs` with real Rust (borrow checker + Miri) — delegates to cforge,
    /// which provisions the toolchain automatically.
    Check {
        file: PathBuf,
        /// Type + borrow check only (cargo check), without running Miri.
        #[arg(long = "no-miri")]
        no_miri: bool,
    },
}

fn main() -> ExitCode {
    match Cli::parse().cmd {
        Cmd::Run { file, args } => {
            astra_vm::script_args::set(args);
            run(&file)
        }
        Cmd::Build { file, output } => build(&file, output.as_deref()),
        Cmd::Check { file, no_miri } => check(&file, no_miri),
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

fn run(file: &Path) -> ExitCode {
    // `.crs` and `.loy` still run; tell the user the recommended names once.
    if let Some(ext) = file.extension().and_then(|e| e.to_str()) {
        if let Some(note) = astra_vm::source_ext::legacy_note(ext) {
            eprintln!("note: {note}");
        }
    }
    if let Ok(src) = std::fs::read_to_string(file) {
        if src.contains("from cstd") {
            if let Some(warning) = astra_vm::source_ext::stdlib_deprecation("cstd") {
                eprintln!("warning: {warning}");
            }
        }
        // MocidaUI documents (`view` / `App()`) need the GUI host, not the
        // tree-walker. Prefer handing off to a mocida-linked `astra`/`astra-gui`.
        if astra_vm::source_ext::source_is_mui(&src) {
            return run_mui(file);
        }
    }
    // Resolve the program + Rust to run via wasm (`.rs` to compile, or modules
    // already embedded in an `.ast` / `.loy`).
    let resolved = match loader::resolve_runnable_wasm(file) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("astra: {e}");
            return ExitCode::FAILURE;
        }
    };

    let mut interp = Interpreter::new();

    // A sibling `<file>.breakpoints` (one 1-based line per row) pauses the
    // run on those lines and prints each stop. This is the line-level
    // breakpoint the interpreter grew; the editor drives the same API.
    let bp_file = file.with_extension("breakpoints");
    if let Ok(text) = std::fs::read_to_string(&bp_file) {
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

    // `.rs` imports — compile to wasm (cached; plain `pub fn` auto-wrapped)
    // and instantiate.
    for imp in &resolved.rs_imports {
        let rt = match astra_vm::wasm::WasmRuntime::from_rs_named(&imp.rs_path, &imp.names) {
            Ok(rt) => rt,
            Err(e) => {
                // Couldn't compile/run the Rust as wasm → fall back to cforge.
                eprintln!(
                    "astra: could not run {} via wasm ({e}); delegating to cforge…",
                    imp.rs_path.display()
                );
                return delegate_to_cforge(file);
            }
        };
        if let Some(missing) = imp.names.iter().find(|n| !rt.exports(n)) {
            eprintln!(
                "astra: `{missing}` from {} isn't exported after wrap; delegating to cforge…",
                imp.rs_path.display()
            );
            return delegate_to_cforge(file);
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

    // Compile each imported `.rs` to wasm and embed it in the `.loy` so the
    // artifact is self-contained (runs on any `astra` without rustc).
    let mut modules = resolved.wasm_modules.clone();
    for imp in &resolved.rs_imports {
        match astra_vm::wasm::compile_rs_to_wasm_named(&imp.rs_path, &imp.names) {
            Ok(bytes) => modules.push(astra_vm::bytecode::WasmModule {
                names: imp.names.clone(),
                bytes,
            }),
            Err(e) => {
                eprintln!(
                    "astra build: could not compile {} to wasm: {e}",
                    imp.rs_path.display()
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
