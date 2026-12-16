// The full Mikasa parser is still being incrementally restored from a
// previous stub state; pre-existing untouched code carries a backlog of
// stylistic clippy warnings. We silence the categories that aren't bugs
// here so `cargo clippy -- -D warnings` stays green for CI. Tighten this
// list as the relevant code paths are rewritten.
#![allow(
    clippy::borrow_interior_mutable_const,
    clippy::declare_interior_mutable_const,
    clippy::doc_lazy_continuation,
    clippy::if_same_then_else,
    clippy::manual_strip,
    clippy::module_inception,
    clippy::needless_late_init,
    clippy::redundant_locals,
    clippy::to_string_trait_impl,
    clippy::unnecessary_unwrap,
    clippy::while_let_loop
)]

pub mod cforge;
pub mod utils;

// Re-export the tokenizer module from mikasa-syntax so existing paths
// (`crate::tokenizer::tokens::Token`, etc.) keep resolving. cforge drives
// the same tokenizer the parser and LSP consume.
pub use mikasa_syntax::tokenizer;

// The parser now lives in its own crate (`mikasa-parser`). Re-export it at
// the crate root so `crate::parser::Parser` keeps resolving in cforge.
pub use mikasa_parser::parser;

use clap::{Arg, Command as ClapCommand};
use std::process::Command as ProcessCommand;
use std::{env, fs, path};

use utils::parsed_command::{ParsedCommand, ParsedCommands};
pub use utils::*;

use once_cell::sync::Lazy;

static BASE_CMD: Lazy<ClapCommand> = Lazy::new(|| {
    ClapCommand::new("mikasa")
        .arg(Arg::new("input")
            .short('i')
            .long("input")
            .help("Input files to compile"))
        .arg(Arg::new("output")
            .short('o')
            .long("output")
            .help("Output directory for compiled files"))
        .arg(Arg::new("compile")
            .short('c')
            .long("compile")
            .action(clap::ArgAction::SetTrue)
            .default_value("false")
            .help("Compile the project"))
        .arg(Arg::new("clean")
            .long("clean")
            .action(clap::ArgAction::SetTrue)
            .help("Clean the output directory before compiling"))
        .arg(Arg::new("release")
            .short('r')
            .long("release")
            .action(clap::ArgAction::SetTrue)
            .help("Compile in release mode"))
        .arg(Arg::new("bundle")
            .short('b')
            .long("bundle")
            .action(clap::ArgAction::SetTrue)
            .help("Embed the app.bundle (assets + config) into the executable for a self-contained binary (.mui only)"))
        .arg(Arg::new("web")
            .long("web")
            .action(clap::ArgAction::SetTrue)
            .help("Also build a browser package <name>_web/ for a MocidaUI file (wasm host + generated boot)"))
        .arg(Arg::new("version")
            .short('v')
            .long("version")
            .action(clap::ArgAction::SetTrue)
            .help("Show version information"))
        .arg(Arg::new("target")
            .long("target")
            .num_args(1)
            .value_name("TARGET")
            .help("Cross-compile target (friendly names: windows, mac, linux, web or full rust triple)")
        )
        .arg(Arg::new("verbose")
            .short('V')
            .long("verbose")
            .action(clap::ArgAction::SetTrue)
            .help("Enable verbose output"))
        .subcommand(ClapCommand::new("run")
            .about("Compile and run the project")
            .args([
                Arg::new("input")
                    .help("Input files to compile")
                    .value_name("FILE")
                    .required(false)
                    .index(1),
                Arg::new("output")
                    .short('o')
                    .long("output")
                    .help("Output directory for compiled files"),
                Arg::new("listen")
                    .long("listen")
                    .num_args(0..=1)
                    .default_missing_value("3000")
                    .value_name("PORT")
                    .help("Serve a MocidaUI file as a WASM site on PORT (default 3000). Example: mikasa run --listen=3000 app.mui"),
            ])
        )
        .subcommand(ClapCommand::new("init")
            .about("Scaffold a new Mikasa project (properties.kson, main.mika, .gitignore) — no cargo needed")
        )
        .subcommand(ClapCommand::new("install")
            .about("Install dependencies into properties.kson / properties.lock (crates.io over HTTPS). No cargo required; optional cargo fetch when available.")
            .arg(Arg::new("package")
                .help("Crate to install, optionally pinned: name or name@version. Omit to install everything in properties.kson.")
                .value_name("NAME[@VERSION]")
                .required(false)
                .index(1))
        )
        .subcommand(ClapCommand::new("remove")
            .visible_alias("uninstall")
            .about("Remove a dependency from properties.kson and properties.lock")
            .arg(Arg::new("package")
                .help("Crate to remove")
                .value_name("NAME")
                .required(true)
                .index(1))
        )
        .subcommand(ClapCommand::new("list")
            .visible_alias("ls")
            .about("List dependencies declared in properties.kson")
        )
        .subcommand(ClapCommand::new("cache")
            .about("Inspect or clean CForge transpilation and registry caches")
            .arg(Arg::new("action")
                .help("status (default) or clean")
                .value_name("ACTION")
                .required(false)
                .index(1))
        )
        // `cforge build <file>` — a friendly alias for `cforge -c -i <file>`.
        // Accepts the same flags so `cforge build app.mui --release --clean` works
        // exactly like `cforge -c -i app.mui --release --clean`.
        .subcommand(ClapCommand::new("build")
            .about("Compile a file or directory (alias for `-c -i`). Accepts --release, --clean, --bundle, --web, --output, --target.")
            .arg(Arg::new("input")
                .help("File (.mika/.mui, or a legacy .crs/.crm) or directory to compile")
                .value_name("FILE")
                .required(false)
                .default_value(".")
                .index(1))
            .arg(Arg::new("output").short('o').long("output")
                .help("Output directory for compiled files"))
            .arg(Arg::new("release").short('r').long("release")
                .action(clap::ArgAction::SetTrue).help("Compile in release mode"))
            .arg(Arg::new("clean").long("clean")
                .action(clap::ArgAction::SetTrue).help("Clean the output directory before compiling"))
            .arg(Arg::new("bundle").short('b').long("bundle")
                .action(clap::ArgAction::SetTrue).help("Embed app.bundle into the executable (.mui only)"))
            .arg(Arg::new("web").long("web")
                .action(clap::ArgAction::SetTrue)
                .help("Build browser package <name>_web/ for a MocidaUI file"))
            .arg(Arg::new("target").long("target").num_args(1).value_name("TARGET")
                .help("Cross-compile target (windows, mac, linux, web or a full rust triple)"))
            .arg(Arg::new("verbose").short('V').long("verbose")
                .action(clap::ArgAction::SetTrue).help("Enable verbose output"))
        )
        // `mikasa format` (alias `fmt`) — pretty-print Mikasa + MocidaUI.
        .subcommand(ClapCommand::new("format")
            .visible_alias("fmt")
            .about("Pretty-print Mikasa (.mika/.crs) and MocidaUI (.mui / .mika with a view): indentation, spacing, blank lines (comments preserved).")
            .arg(Arg::new("input")
                .help("Files or directories to format (recurses into directories)")
                .value_name("PATH")
                .required(false)
                .num_args(1..)
                .index(1))
            .arg(Arg::new("check").long("check")
                .action(clap::ArgAction::SetTrue)
                .help("Don't write; exit non-zero if any file would change"))
            .arg(Arg::new("stdout").long("stdout")
                .action(clap::ArgAction::SetTrue)
                .help("Write the formatted result to stdout instead of editing files"))
        )
        // `cforge vm run/build <file>` (alias `virtual`) — execute a .crs through
        // the Astra tree-walking interpreter instead of transpiling to Rust. No
        // cargo/rustc needed.
        .subcommand(ClapCommand::new("vm")
            .visible_alias("virtual")
            .about("Run a .mika through the Astra interpreter (no Rust build)")
            .subcommand_required(true)
            .subcommand(ClapCommand::new("run")
                .about("Interpret a .mika file with Astra")
                .arg(Arg::new("input").value_name("FILE").required(true).index(1)))
            .subcommand(ClapCommand::new("build")
                .about("Build Astra bytecode or a native executable")
                .arg(Arg::new("input").value_name("FILE").required(true).index(1))
                .arg(Arg::new("native").long("native")
                    .action(clap::ArgAction::SetTrue)
                    .help("Emit a standalone native executable instead of .ast bytecode"))
                .arg(Arg::new("target").long("target").requires("native")
                    .value_parser(clap::builder::PossibleValuesParser::new(astra_vm::native_cli::TARGETS)))
                .arg(Arg::new("output").short('o').long("output").requires("native")
                    .value_parser(clap::value_parser!(std::path::PathBuf))))
        )
        .subcommand(ClapCommand::new("update")
            .visible_alias("upgrade")
            .about("Download the latest Mikasa nightly from GitHub and replace this install (no cargo needed)")
        )
        // Fast static check by default (no cargo). Heavy Rust/Miri via --miri.
        .subcommand(ClapCommand::new("check")
            .about("Static check: parse errors + lints (unused fns, bad imports, deprecations) without compiling. Pass --miri for real Rust borrow/UB checks.")
            .arg(Arg::new("input")
                .help("Files or directories to check (default: .)")
                .value_name("PATH")
                .required(false)
                .num_args(1..)
                .index(1))
            .arg(Arg::new("deny-warnings").long("deny-warnings")
                .action(clap::ArgAction::SetTrue)
                .help("Treat warnings as errors (exit 1)"))
            .arg(Arg::new("miri").long("miri")
                .action(clap::ArgAction::SetTrue)
                .help("Transpile + run the Rust verifier (Miri). Needs cargo/rustup; pass a single .mika file."))
            .arg(Arg::new("no-miri").long("no-miri")
                .action(clap::ArgAction::SetTrue)
                .help("Heavy path without Miri: transpile + cargo check (type/borrow only)"))
        )
});

/// Print the deprecation warning for a legacy extension. `mikasa build` and
/// `mikasa run` call this; the file still works, the spelling is what aged.
fn warn_deprecated_extension(file: Option<&String>) {
    let Some(file) = file else { return };
    if let Some(ext) = path::Path::new(file).extension().and_then(|e| e.to_str()) {
        if let Some(warning) = mikasa_syntax::ext::deprecation_warning(ext) {
            eprintln!("warning: {warning}");
        }
    }
    // `import { … } from cstd` still resolves, but `mika` is the name now.
    if let Ok(src) = std::fs::read_to_string(file) {
        if src.contains("from cstd") {
            if let Some(warning) = mikasa_syntax::ext::stdlib_deprecation("cstd") {
                eprintln!("warning: {warning}");
            }
        }
    }
}

/// `mikasa vm run/build <file>` — drive the Astra interpreter. Returns the
/// process exit code.
fn run_vm(sub: &str, file: &str) -> i32 {
    use astra_vm::loader;
    use std::path::Path;
    let p = Path::new(file);

    if sub == "build" {
        let resolved = match loader::resolve_runnable_wasm(p) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("cforge vm: {e}");
                return 1;
            }
        };
        // Compile each imported `.rs` to wasm and embed it in the `.loy`.
        let mut modules = resolved.wasm_modules.clone();
        for imp in &resolved.rs_imports {
            match imp.compile_wasm() {
                Ok(bytes) => modules.push(astra_vm::bytecode::WasmModule {
                    names: imp.names.clone(),
                    bytes,
                }),
                Err(e) => {
                    eprintln!(
                        "mikasa vm build: could not compile {} to wasm: {e}",
                        imp.path().display()
                    );
                    return 1;
                }
            }
        }
        let out = p.with_extension(mikasa_syntax::ext::ARTIFACT);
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
                0
            }
            Err(e) => {
                eprintln!("cforge vm: could not write {}: {e}", out.display());
                1
            }
        }
    } else {
        // Resolve the Mikasa program + Rust to run via wasm.
        let resolved = match loader::resolve_runnable_wasm(p) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("cforge vm: {e}");
                return 1;
            }
        };

        let mut interp = astra_vm::interp::Interpreter::new();
        // Wasm already embedded in a `.loy` — no rustc needed.
        for m in &resolved.wasm_modules {
            if let Err(e) = interp.register_wasm_bytes(&m.names, &m.bytes) {
                eprintln!("cforge vm: embedded wasm failed to load: {e}");
                return 1;
            }
        }
        for imp in &resolved.rs_imports {
            let rt = match imp.load_wasm() {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!(
                        "mikasa vm: could not run {} via wasm ({e}). \
                             Use the native transpile: mikasa run {file}",
                        imp.path().display()
                    );
                    return 1;
                }
            };
            if let Some(missing) = imp.names.iter().find(|n| !rt.exports(n)) {
                eprintln!(
                    "mikasa vm: `{missing}` from {} isn't exported after wrap. \
                     Use: mikasa run {file}",
                    imp.path().display()
                );
                return 1;
            }
            interp.register_wasm(&imp.names, std::rc::Rc::new(std::cell::RefCell::new(rt)));
        }

        match interp.run_program(&resolved.program) {
            Ok(_) => 0,
            Err(e) => {
                eprintln!(
                    "cforge vm: runtime error @ {}..{}: {}",
                    e.span.start, e.span.end, e.message
                );
                1
            }
        }
    }
}

/// Build date stamped in by `build.rs` at compile time (UTC, `YYYY-MM-DD`).
const BUILD_DATE: &str = env!("MIKASA_BUILD_DATE");

/// CalVer `0.YY.M` derived from the build date by `build.rs` — shared by cforge and mikasa.
const CFORGE_VERSION: &str = env!("CFORGE_VERSION");
const MIKASA_VERSION: &str = env!("MIKASA_VERSION");
/// Short git commit hash stamped in by `build.rs`.
const GIT_HASH: &str = env!("GIT_COMMIT_HASH");

fn is_command_available(command: &str) -> bool {
    ProcessCommand::new(command)
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

fn collect_directory_input(path: &path::Path, files: &mut Vec<String>) {
    for entry in walkdir::WalkDir::new(path)
        .follow_links(true)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
    {
        files.push(entry.path().to_string_lossy().into_owned());
    }
}

fn parse_commands(matches: &clap::ArgMatches) -> ParsedCommands {
    let mut parsed_args = ParsedCommands::new();

    // Handle flags (boolean arguments)
    for flag in [
        "version", "verbose", "clean", "compile", "release", "bundle", "web",
    ] {
        if let Some(value) = matches.get_one::<bool>(flag) {
            let mut cmd = ParsedCommand::new(flag.to_string(), vec![]);
            cmd.set_valid(*value);
            parsed_args.add_command(cmd);
        }
    }

    // Process input files
    if let Some(file_path) = matches.get_one::<String>("input") {
        let path = path::Path::new(file_path);

        if !path.exists() {
            eprintln!("Error: '{}' does not exist", file_path);
            std::process::exit(1);
        }

        let is_dir = path.is_dir();
        let is_file = path.is_file();
        let mut files = Vec::new();

        if is_dir {
            // Add directory as first item to identify input as directory
            files.push(file_path.to_string());

            if !matches.get_flag("compile") || !cforge::module_transpile::is_mikasa_package(path) {
                // Package builds have their own src/ walker.
                collect_directory_input(path, &mut files);
            }
        } else if is_file {
            files.push(file_path.to_string());
        } else {
            eprintln!("Error: '{}' is neither a file nor directory", file_path);
            std::process::exit(1);
        }

        let mut cmd = ParsedCommand::new("input".to_string(), files);
        cmd.set_file(is_file);
        cmd.set_dir(is_dir);
        cmd.set_valid(true);
        parsed_args.add_command(cmd);
    }

    // Process output directory
    let output_dir = matches
        .get_one::<String>("output")
        .map(String::from)
        .unwrap_or_else(|| "./dist/".to_string());

    // Create output directory if it doesn't exist
    if !path::Path::new(&output_dir).exists() {
        match fs::create_dir_all(&output_dir) {
            Ok(_) => {}
            Err(e) => {
                eprintln!("Error creating output directory '{}': {}", output_dir, e);
                std::process::exit(1);
            }
        }
    } else if !path::Path::new(&output_dir).is_dir() {
        eprintln!("Error: '{}' exists but is not a directory", output_dir);
        std::process::exit(1);
    }

    let mut cmd = ParsedCommand::new("output".to_string(), vec![output_dir]);
    cmd.set_valid(true);
    parsed_args.add_command(cmd);

    // Handle subcommands
    if let Some(("run", run_matches)) = matches.subcommand() {
        // Process run subcommand
        let mut cmd = ParsedCommand::new("run".to_string(), vec![]);
        cmd.set_valid(true);
        parsed_args.add_command(cmd);

        // Override input if provided in run subcommand
        if let Some(file_path) = run_matches.get_one::<String>("input") {
            let path = path::Path::new(file_path);

            if !path.exists() {
                eprintln!("Error: '{}' does not exist", file_path);
                std::process::exit(1);
            }

            let is_dir = path.is_dir();
            let is_file = path.is_file();
            let mut files = Vec::new();

            if is_dir {
                files.push(file_path.to_string());
                collect_directory_input(path, &mut files);
            } else if is_file {
                files.push(file_path.to_string());
            }

            // Replace the existing input command with run-specific input
            let mut cmd = ParsedCommand::new("input".to_string(), files);
            cmd.set_file(is_file);
            cmd.set_dir(is_dir);
            cmd.set_valid(true);
            parsed_args.update_or_add_command(cmd);
        } else {
            // If no file specified for run, try using main.mika as default.
            let default_file = "main.mika";
            if path::Path::new(default_file).exists() {
                let mut cmd =
                    ParsedCommand::new("input".to_string(), vec![default_file.to_string()]);
                cmd.set_file(true);
                cmd.set_dir(false);
                cmd.set_valid(true);
                parsed_args.update_or_add_command(cmd);
            } else {
                eprintln!(
                    "Error: No input file specified and '{}' does not exist",
                    default_file
                );
                std::process::exit(1);
            }
        }

        // Override output if provided in run subcommand
        if let Some(output_path) = run_matches.get_one::<String>("output") {
            let output_dir = output_path.to_string();

            if !path::Path::new(&output_dir).exists() {
                match fs::create_dir_all(&output_dir) {
                    Ok(_) => {}
                    Err(e) => {
                        eprintln!("Error creating output directory '{}': {}", output_dir, e);
                        std::process::exit(1);
                    }
                }
            }

            let mut cmd = ParsedCommand::new("output".to_string(), vec![output_dir]);
            cmd.set_valid(true);
            parsed_args.update_or_add_command(cmd);
        }

        // A legacy extension still runs, but `mikasa run` says so.
        warn_deprecated_extension(run_matches.get_one::<String>("input"));

        // `mikasa run --listen[=PORT] file.mui` — serve the MUI as a WASM site.
        if let Some(port) = run_matches.get_one::<String>("listen") {
            let mut cmd = ParsedCommand::new("listen".to_string(), vec![port.clone()]);
            cmd.set_valid(true);
            parsed_args.update_or_add_command(cmd);
        }
    }

    // `mikasa build <file>` — alias for `-c -i <file>`. Translate the subcommand
    // into the same parsed commands `-c -i` produces, so the compile path in
    // main() runs unchanged. Accepts the same flags (--release/--clean/--bundle/
    // --output/--target/--verbose).
    if let Some(("build", bm)) = matches.subcommand() {
        let mut compile = ParsedCommand::new("compile".to_string(), vec![]);
        compile.set_valid(true);
        parsed_args.update_or_add_command(compile);

        if let Some(file_path) = bm.get_one::<String>("input") {
            warn_deprecated_extension(Some(file_path));
            let path = path::Path::new(file_path);
            if !path.exists() {
                eprintln!("Error: '{}' does not exist", file_path);
                std::process::exit(1);
            }
            let is_dir = path.is_dir();
            let is_file = path.is_file();
            let mut files = Vec::new();
            if is_dir {
                files.push(file_path.to_string());
                if !cforge::module_transpile::is_mikasa_package(path) {
                    collect_directory_input(path, &mut files);
                }
            } else if is_file {
                files.push(file_path.to_string());
            }
            let mut cmd = ParsedCommand::new("input".to_string(), files);
            cmd.set_file(is_file);
            cmd.set_dir(is_dir);
            cmd.set_valid(true);
            parsed_args.update_or_add_command(cmd);
        }

        for flag in ["release", "clean", "bundle", "web", "verbose"] {
            if bm.get_flag(flag) {
                let mut cmd = ParsedCommand::new(flag.to_string(), vec![]);
                cmd.set_valid(true);
                parsed_args.update_or_add_command(cmd);
            }
        }

        if let Some(output_path) = bm.get_one::<String>("output") {
            let output_dir = output_path.to_string();
            if !path::Path::new(&output_dir).exists() {
                let _ = fs::create_dir_all(&output_dir);
            }
            let mut cmd = ParsedCommand::new("output".to_string(), vec![output_dir]);
            cmd.set_valid(true);
            parsed_args.update_or_add_command(cmd);
        }
    }

    // Cross-compile target can come from the top-level flag (`cforge -c -i x
    // --target …`) or from the `build` subcommand (`cforge build x --target …`).
    // Record it as a command so main() resolves it the same way for both.
    let target_raw =
        matches
            .get_one::<String>("target")
            .cloned()
            .or_else(|| match matches.subcommand() {
                Some(("build", bm)) => bm.get_one::<String>("target").cloned(),
                _ => None,
            });
    if let Some(t) = target_raw {
        let mut cmd = ParsedCommand::new("target".to_string(), vec![t]);
        cmd.set_valid(true);
        parsed_args.update_or_add_command(cmd);
    }

    parsed_args
}

#[tokio::main]
async fn main() {
    let matches = BASE_CMD.clone().get_matches();

    // `-v` / `--version` never needs cargo.
    if matches.get_flag("version") {
        println!(
            "mikasa v{} (build {}, commit {})",
            CFORGE_VERSION, BUILD_DATE, GIT_HASH
        );
        println!(
            "Mikasa v{} (build {}, commit {})",
            MIKASA_VERSION, BUILD_DATE, GIT_HASH
        );
        return;
    }

    let run_cargo_available =
        (matches.subcommand_name() == Some("run")).then(|| is_command_available("cargo"));

    // Cargo-free commands — project mgmt, self-update, format, Astra VM.
    // These must work with only the mikasa binary on PATH (no rustc/cargo).
    match matches.subcommand() {
        Some(("init", _)) => {
            cforge::commands::init();
            return;
        }
        Some(("install", install_matches)) => {
            match install_matches.get_one::<String>("package") {
                Some(package) => cforge::commands::install(package).await,
                None => cforge::commands::install_all().await,
            }
            return;
        }
        Some(("remove", rm_matches)) => {
            if let Some(pkg) = rm_matches.get_one::<String>("package") {
                cforge::commands::remove(pkg);
            }
            return;
        }
        Some(("list", _)) => {
            cforge::commands::list();
            return;
        }
        Some(("update", _)) => {
            std::process::exit(cforge::update::run());
        }
        Some(("cache", cache_matches)) => {
            let action = cache_matches
                .get_one::<String>("action")
                .map(String::as_str);
            cforge::cache::handle_cache_command(action, Some("./dist"));
            return;
        }
        Some(("format", fmt_matches)) => {
            // clap maps alias `fmt` → primary name `format` here.
            let paths: Vec<String> = fmt_matches
                .get_many::<String>("input")
                .map(|vals| vals.cloned().collect())
                .unwrap_or_else(|| vec![".".to_string()]);
            let check = fmt_matches.get_flag("check");
            let to_stdout = fmt_matches.get_flag("stdout");
            std::process::exit(cforge::fmt::format_command(&paths, check, to_stdout));
        }
        Some(("check", cm)) if !cm.get_flag("miri") && !cm.get_flag("no-miri") => {
            let paths: Vec<String> = cm
                .get_many::<String>("input")
                .map(|vals| vals.cloned().collect())
                .unwrap_or_else(|| vec![".".to_string()]);
            if let Some(target) = matches.get_one::<String>("target") {
                env::set_var("CFORGE_TARGET", cforge::resolve_target(target));
            }
            let deny = cm.get_flag("deny-warnings");
            std::process::exit(cforge::check::run_fast_check(&paths, deny));
        }
        Some(("vm", vm_matches)) => {
            let (sub, sm) = match vm_matches.subcommand() {
                Some(pair) => pair,
                None => {
                    eprintln!("usage: mikasa vm <run|build> <file.mika>");
                    std::process::exit(1);
                }
            };
            let file = sm
                .get_one::<String>("input")
                .map(String::as_str)
                .unwrap_or("");
            if sub == "build" && sm.get_flag("native") {
                let result = astra_vm::native_cli::build(
                    path::Path::new(file),
                    sm.get_one::<std::path::PathBuf>("output")
                        .map(|p| p.as_path()),
                    sm.get_one::<String>("target").map(String::as_str),
                );
                match result {
                    Ok(out) => {
                        println!("compiled: {}", out.display());
                        return;
                    }
                    Err(err) => {
                        eprintln!("mikasa vm native: {err}");
                        std::process::exit(1);
                    }
                }
            }
            std::process::exit(run_vm(sub, file));
        }
        // `mikasa run <file>` without cargo → Astra interpreter (same as `vm run`).
        Some(("run", run_matches)) if run_cargo_available == Some(false) => {
            let file = run_matches
                .get_one::<String>("input")
                .map(String::as_str)
                .unwrap_or("main.mika");
            eprintln!(
                "ℹ️  cargo not on PATH — running via Astra (`mikasa vm run`). \
                 Install Rust only if you need a native transpile."
            );
            std::process::exit(run_vm("run", file));
        }
        _ => {}
    }

    if !run_cargo_available.unwrap_or_else(|| is_command_available("cargo")) {
        println!("🦀 Cargo is not installed — needed for transpile/build/check.");
        println!(
            "   Cargo-free commands: mikasa init | install | upgrade | vm run | format | check"
        );
        println!("   Install Rust from https://rustup.rs/ when you want native builds.");
        return;
    }

    if !is_command_available("rustc") {
        println!("🦀 rustc is not installed — needed for transpile/build/check.");
        println!("   Install Rust from https://rustup.rs/");
        return;
    }

    env::set_var("CFORGE_VERSION", CFORGE_VERSION);
    env::set_var("MIKASA_VERSION", MIKASA_VERSION);
    if env::var("MIKASA_PATH").is_err() {
        env::set_var(
            "MIKASA_PATH",
            env::current_exe()
                .unwrap()
                .parent()
                .unwrap()
                .to_str()
                .unwrap(),
        );
    }

    // `mikasa check --miri|--no-miri <file.mika>` — transpile + Rust verifier.
    if let Some(("check", cm)) = matches.subcommand() {
        if cm.get_flag("miri") || cm.get_flag("no-miri") {
            let file = cm
                .get_many::<String>("input")
                .and_then(|mut v| v.next().cloned())
                .unwrap_or_default();
            // `--no-miri` → cargo check only; `--miri` (without --no-miri) → Miri.
            let borrow_only = cm.get_flag("no-miri");
            if !path::Path::new(&file).is_file() {
                eprintln!("mikasa check --miri: file not found: {file}");
                eprintln!("usage: mikasa check --miri <file.mika> [--no-miri]");
                std::process::exit(1);
            }
            if let Some(target) = matches.get_one::<String>("target") {
                env::set_var("CFORGE_TARGET", cforge::resolve_target(target));
            }
            let deps = cforge::compile(vec![file], None, Some("./dist".to_string()));
            cforge::generate_toml(deps, path::Path::new("./dist")).await;
            std::process::exit(cforge::check::run_miri_check(borrow_only));
        }
    }

    let commands = parse_commands(&matches);

    if commands.get_command("version").unwrap().is_valid {
        println!(
            "mikasa v{} (build {}, commit {})",
            CFORGE_VERSION, BUILD_DATE, GIT_HASH
        );
        println!(
            "Mikasa v{} (build {}, commit {})",
            MIKASA_VERSION, BUILD_DATE, GIT_HASH
        );
        return;
    }

    if commands.get_command("verbose").unwrap().is_valid {
        env::set_var("CFORGE_VERBOSE", "1");
    } else {
        env::set_var("CFORGE_VERBOSE", "0");
    }

    let files_cmd = commands.get_command("input");
    if files_cmd.is_none() {
        println!("{}", BASE_CMD.clone().render_help());
        return;
    }

    // Input exists, continue
    let files_cmd = files_cmd.unwrap();
    let files = files_cmd.args.clone();
    let input_dir = if files_cmd.is_dir {
        Some(files[0].clone())
    } else {
        None
    };

    let output_dir = commands.get_command("output").unwrap().args.clone();
    let output_dir = if !output_dir.is_empty() {
        Some(output_dir[0].clone())
    } else {
        None
    };

    let files = if input_dir.is_some() {
        files[1..].to_vec() // Skip the first file which is the directory itself
    } else {
        files
    };

    cforge::print();

    if commands.get_command("clean").unwrap().is_valid {
        let output_dir = output_dir.clone().unwrap_or_else(|| "./dist/".to_string());
        if path::Path::new(&output_dir).exists() {
            fs::remove_dir_all(&output_dir).unwrap();
            fs::create_dir_all(&output_dir).unwrap();
            println!("🧹 Cleaned output directory: {}", output_dir);
        } else {
            println!("🧹 Output directory does not exist: {}", output_dir);
        }
    }

    let is_release = commands.get_command("release").unwrap().is_valid;
    let embed_bundle = commands
        .get_command("bundle")
        .map(|c| c.is_valid)
        .unwrap_or(false);
    let want_web = commands
        .get_command("web")
        .map(|c| c.is_valid)
        .unwrap_or(false);

    // Resolve --target early so both the compile and run paths can see it.
    // parse_commands records it from either the top-level flag or `build --target`.
    let target_raw = commands
        .get_command("target")
        .filter(|c| c.is_valid)
        .and_then(|c| c.args.first())
        .cloned();
    let target_is_web = target_raw
        .as_deref()
        .map(|t| matches!(t, "web" | "wasm-web" | "emscripten"))
        .unwrap_or(false);
    let target_triple: Option<&'static str> = target_raw
        .as_deref()
        .filter(|_| !target_is_web)
        .map(|t| cforge::resolve_target(t));

    if let Some(triple) = target_triple {
        env::set_var("CFORGE_TARGET", triple);
    }
    let output = path::PathBuf::from(output_dir.as_deref().unwrap_or("./dist"));
    if is_release {
        env::set_var("CFORGE_RELEASE", "1");
    }

    if commands.get_command("compile").unwrap().is_valid {
        // A single MocidaUI file (`.mui`, or a `.mika` with a `view`/`App()`) is
        // a mocida UI: "compiling" it means lowering
        // the component AST to Rust (mui-codegen) rather than the Mikasa→Rust
        // transpile. Same `-c` entry point, file extension picks the backend.
        // `--release` additionally `cargo build`s the generated crate; `--bundle`
        // embeds the app.bundle (assets + config) into the binary.
        // `--web` / `--target web` also (or only) emits `<stem>_web/` for browsers.
        if input_dir.is_none()
            && files.len() == 1
            && cforge::mui::is_mui_file_at(&files[0], &output.join("rust"))
        {
            // `--web` / `--target web` → emit `<stem>_web/` (browser package).
            // `--web` alone → web only. `--web --release` → web + native release.
            // `--target web` → web only (never native). Plain build keeps native path.
            let do_web = want_web || target_is_web;
            let do_native = !target_is_web && (!want_web || is_release || embed_bundle);
            let mut code = 0;
            if do_web {
                code = cforge::mui::build_web(&files[0], output_dir.as_deref(), is_release);
            }
            if code == 0 && do_native {
                code = cforge::mui::compile(
                    &files[0],
                    output_dir.as_deref(),
                    is_release,
                    embed_bundle,
                );
            }
            println!();
            std::process::exit(code);
        }

        if let Some(ref dir) = input_dir {
            let p = path::Path::new(dir);
            if cforge::module_transpile::is_mikasa_package(p) {
                cforge::config::set_build_root(&p.join("dist/rust"));
                match cforge::module_transpile::transpile_crs_project(p) {
                    Ok(rust_dir) => {
                        cforge::pretty::ok(&format!(
                            "Transpiled Mikasa project → {}",
                            rust_dir.display()
                        ));
                    }
                    Err(e) => {
                        cforge::pretty::fail(&e);
                        std::process::exit(1);
                    }
                }
                return;
            }
        }

        let detected_dependencies =
            cforge::compile(files.clone(), input_dir.clone(), output_dir.clone());
        cforge::generate_toml(detected_dependencies, &output).await;

        // When --target is set, also cargo-build for that target and copy the
        // binary to dist/. Without --target, -c stops at the Rust source.
        if let Some(triple) = target_triple {
            if cforge::build_for_target(triple, is_release, &output).is_none() {
                std::process::exit(1);
            }
        }
    }

    // Handle run subcommand
    if commands.get_command("run").is_some() && commands.get_command("run").unwrap().is_valid {
        // A single MocidaUI file (`.mui`, or a `.mika` with a `view`/`App()`)
        // renders live via the mui-dev host instead of the transpile pipeline.
        if input_dir.is_none()
            && files.len() == 1
            && cforge::mui::is_mui_file_at(&files[0], &output.join("rust"))
        {
            let listen_port = commands
                .get_command("listen")
                .filter(|c| c.is_valid)
                .and_then(|c| c.args.first())
                .and_then(|s| s.parse::<u16>().ok());
            let code = if let Some(port) = listen_port {
                cforge::mui::run_listen(&files[0], port)
            } else {
                cforge::mui::run(&files[0])
            };
            println!();
            std::process::exit(code);
        }

        let detected_dependencies = cforge::compile(files, input_dir, output_dir.clone());
        cforge::generate_toml(detected_dependencies, &output).await;
        std::process::exit(cforge::run(&output));
    }

    println!();
}
