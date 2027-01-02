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

mod cargo_native_adapter;
mod cli_project;
mod cli_project_kson;
mod mikasa_guarded_rust;
mod native_grants;
#[derive(Clone, Copy, PartialEq, Eq)]
enum ReportFormat {
    Text,
    Json,
    Compact,
    Goals,
}

impl ReportFormat {
    fn selected(args: &clap::ArgMatches) -> Self {
        match args.get_one::<String>("format").map(String::as_str) {
            Some("goals") => Self::Goals,
            Some("json") => Self::Json,
            Some("compact") => Self::Compact,
            _ => Self::Text,
        }
    }
}
mod mikasa_antt;
mod mikasa_fix;
mod mikasa_inspect;
mod mikasa_proof_cli;
mod mikasa_verify;
pub mod transpiler;
pub mod utils;

// Re-export the tokenizer module from mikasa-syntax so existing paths
// (`crate::tokenizer::tokens::Token`, etc.) keep resolving. The transpiler drives
// the same tokenizer the parser and LSP consume.
pub use mikasa_syntax::tokenizer;

// The parser now lives in its own crate (`mikasa-parser`). Re-export it at
// the crate root so `crate::parser::Parser` keeps resolving in the transpiler.
pub use mikasa_parser::parser;

use clap::{Arg, Command as ClapCommand, Subcommand};
use std::process::Command as ProcessCommand;
use std::{env, fs, path};

pub use utils::*;

use once_cell::sync::Lazy;

static BASE_CMD: Lazy<ClapCommand> = Lazy::new(|| {
    astra_vm::cli_tools::Tool::augment_subcommands(ClapCommand::new("mikasa")
        .about("Mikasa native language toolchain. Start with mikasa init, then mikasa run.")
        .after_help("Mikasa Native (AOT) is the default. Astra VM: astra run FILE. JIT: mikasa jit FILE or astra jit FILE. Generated Rust: --backend rust. Tools: mikasa jq, awk, grep, sed, fd, du. Project defaults: mikasa config init. Legacy -c -i FILE still works.")
        .arg(Arg::new("input").hide(true)
            .short('i')
            .long("input")
            .help("Input files to compile"))
        .arg(Arg::new("output").hide(true)
            .short('o')
            .long("output")
            .help("Output directory for compiled files"))
        .arg(Arg::new("compile").hide(true)
            .short('c')
            .long("compile")
            .action(clap::ArgAction::SetTrue)
            .default_value("false")
            .help("Compile the project"))
        .arg(Arg::new("clean").hide(true)
            .long("clean")
            .action(clap::ArgAction::SetTrue)
            .help("Clean the output directory before compiling"))
        .arg(Arg::new("release").hide(true)
            .short('r')
            .long("release")
            .conflicts_with("debug")
            .action(clap::ArgAction::SetTrue)
            .help("Compile in release mode"))
        .arg(debug_flag().hide(true))
        .arg(Arg::new("bundle").hide(true)
            .short('b')
            .long("bundle")
            .action(clap::ArgAction::SetTrue)
            .help("Embed the app.bundle (assets + config) into the executable for a self-contained binary (.mui only)"))
        .arg(Arg::new("web").hide(true)
            .long("web")
            .action(clap::ArgAction::SetTrue)
            .help("Also build a browser package <name>_web/ for a MocidaUI file (wasm host + generated boot)"))
        .arg(Arg::new("version")
            .short('v')
            .long("version")
            .action(clap::ArgAction::SetTrue)
            .help("Show version information"))
        .arg(Arg::new("target").hide(true)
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
            .about("Run native machine code (default: project entry or main.mika)")
            .args([
                Arg::new("input")
                    .help("Program to run")
                    .value_name("FILE")
                    .required(false)
                    .index(1),
                Arg::new("output")
                    .short('o')
                    .long("output")
                    .help("Output directory for Rust builds (native runs use a temporary executable)"),
                release_flag(),
                debug_flag(),
                target_flag("Native target (host by default); Rust target with --backend rust"),
                backend_flag(),
            ])
            .args(dynamic_flags())
            .args([
                Arg::new("owned").long("owned").action(clap::ArgAction::SetTrue).help("Check local heap ownership with --backend vm"),
                Arg::new("services").long("services").action(clap::ArgAction::SetTrue)
                    .conflicts_with("no-services")
                    .help("Grant host service access to checked native source (network, filesystem, processes)"),
                Arg::new("no-services").long("no-services").action(clap::ArgAction::SetTrue)
                    .conflicts_with_all(["services","wsl","timeout-seconds"])
                    .help("Disable host services for this run, overriding properties.kson"),
                Arg::new("wsl").long("wsl").action(clap::ArgAction::SetTrue)
                    .conflicts_with("no-wsl")
                    .help("Run checked native services in Ubuntu WSL on Windows"),
                Arg::new("no-wsl").long("no-wsl").action(clap::ArgAction::SetTrue)
                    .help("Disable configured WSL for this run"),
                Arg::new("timeout-seconds").long("timeout-seconds").requires("services")
                    .value_parser(clap::value_parser!(u64).range(0..=3600))
                    .help("Native service execution timeout; 0 runs until the program ends (default: 120 seconds)"),
                Arg::new("listen")
                    .long("listen")
                    .num_args(0..=1)
                    .default_missing_value("3000")
                    .value_name("PORT")
                    .help("Serve a MocidaUI file as a WASM site on PORT (default 3000). Example: mikasa run --listen=3000 app.mui"),
                program_args_flag(),
            ])
            .args(native_grants::run_flags())
        )
        .subcommand(ClapCommand::new("run-guarded-rust")
            .about("Compile and run one guarded HTTP expression as native Rust (restricted subset)")
            .arg(Arg::new("input").required(true).value_name("FILE")
                .value_parser(clap::value_parser!(path::PathBuf)))
            .arg(Arg::new("allow-http-origin").long("allow-http-origin").value_name("ORIGIN"))
            .arg(Arg::new("http-connect-ip").long("http-connect-ip").value_name("IP")
                .requires("allow-http-origin").value_parser(clap::value_parser!(std::net::IpAddr))))
        .subcommand(ClapCommand::new("jit-guarded")
            .about("Run the guarded HTTP expression subset as native Cranelift code (optional jit feature)")
            .arg(Arg::new("input").required(true).value_name("FILE")
                .value_parser(clap::value_parser!(path::PathBuf)))
            .arg(Arg::new("allow-http-origin").long("allow-http-origin").value_name("ORIGIN"))
            .arg(Arg::new("http-connect-ip").long("http-connect-ip").value_name("IP")
                .requires("allow-http-origin").value_parser(clap::value_parser!(std::net::IpAddr))))
        .subcommand(ClapCommand::new("aot-guarded")
            .about("Run the guarded HTTP expression subset as hosted Windows or Linux x86-64 machine code")
            .arg(Arg::new("wsl").long("wsl").action(clap::ArgAction::SetTrue)
                .help("Explicitly launch the ELF under Ubuntu WSL on Windows x86-64"))
            .arg(Arg::new("input").required(true).value_name("FILE")
                .value_parser(clap::value_parser!(path::PathBuf)))
            .arg(Arg::new("allow-http-origin").long("allow-http-origin").value_name("ORIGIN"))
            .arg(Arg::new("http-connect-ip").long("http-connect-ip").value_name("IP")
                .requires("allow-http-origin").value_parser(clap::value_parser!(std::net::IpAddr))))
        .subcommand(ClapCommand::new("config")
            .about("Show the current project settings")
            .subcommand(ClapCommand::new("init")
                .about("Create a sample mikasa.toml without overwriting a file")))
        .subcommand(ClapCommand::new("prepare")
            .about("Explicitly restore Cargo packages and trusted Rust adapters declared in properties.kson")
            .arg(Arg::new("offline").long("offline").action(clap::ArgAction::SetTrue)
                .help("Resolve Cargo packages from the existing shared cache only"))
            .arg(Arg::new("trust").long("trust").action(clap::ArgAction::SetTrue)
                .help("Authorize compilation of reviewed Rust adapters and their Cargo build scripts")))
        .subcommand(ClapCommand::new("jit")
            .about("Run with JIT, also available via astra jit (default: project entry or main.mika)")
            .arg(Arg::new("input").value_name("FILE").index(1))
            .arg(Arg::new("repeat").long("repeat").value_name("COUNT")
                .value_parser(clap::value_parser!(u32).range(1..=10000))
                .help("Run again without compiling again (default: 1)"))
            .arg(Arg::new("fuel").long("fuel").value_name("LIMIT")
                .value_parser(clap::value_parser!(u64).range(1..))
                .help("Maximum guest fuel per call"))
            .arg(Arg::new("timings").long("timings")
                .action(clap::ArgAction::SetTrue).help("Print preparation and execution time to stderr")))
        .subcommand(ClapCommand::new("verify")
            .about("Prove selected straight-line integer checks without executing the program")
            .arg(Arg::new("input").value_name("FILE").index(1)
                .help("Mikasa source file (default: project entry or main.mika)"))
            .arg(Arg::new("function").long("function").value_name("NAME")
                .help("Check only this top-level free function"))
            .arg(Arg::new("format").long("format").value_name("FORMAT")
                .value_parser(["text", "json", "compact", "goals"]).default_value("text")
                .help("Select text, JSON, compact JSON tuples, or named safety goals with local facts"))
            .arg(Arg::new("max-findings").long("max-findings").value_name("N")
                .value_parser(clap::value_parser!(u8).range(1..=32))
                .help("Maximum findings in the JSON report (default: 8)"))
            .arg(Arg::new("show-proved").long("show-proved")
                .action(clap::ArgAction::SetTrue)
                .help("Include proved goals after open findings in JSON")))
        .subcommand(ClapCommand::new("proof")
            .about("Type-check a bounded proof file without executing Mikasa")
            .arg(Arg::new("input").value_name("FILE").required(true).index(1)
                .value_parser(clap::value_parser!(path::PathBuf))
                .help("Explicit local .mproof file"))
            .arg(Arg::new("format").long("format").value_parser(["text", "json"])
                .default_value("text").help("Human text or versioned JSON report")))
        .subcommand(ClapCommand::new("fix")
            .about("Explain a checked Astra borrow conflict without editing source")
            .arg(Arg::new("explain").long("explain").required(true)
                .action(clap::ArgAction::SetTrue).help("Emit a compact JSON diagnostic"))
            .arg(Arg::new("input").value_name("FILE").required(true).index(1)
                .value_parser(clap::value_parser!(path::PathBuf))
                .help("Explicit local standalone .mika file")))
        .subcommand(ClapCommand::new("inspect")
            .about("Summarize one Mikasa source file without executing or resolving imports")
            .arg(Arg::new("input").value_name("FILE").required(true).index(1)
                .value_parser(clap::value_parser!(path::PathBuf))
                .help("Explicit local plain-language .mika file"))
            .arg(Arg::new("function").long("function").value_name("NAME")
                .help("Report exactly one matching top-level free function"))
            .arg(Arg::new("format").long("format").value_parser(["text", "json", "compact"])
                .default_value("text").help("Output format")))
        .subcommand(ClapCommand::new("doctor")
            .about("Check the project, Cargo and rustc without changing files"))
        .subcommand(ClapCommand::new("js-lib").visible_alias("napi")
            .about("Build a real native Node-API addon from Mikasa functions")
            .arg(Arg::new("input").value_name("FILE").index(1))
            .arg(Arg::new("exports").long("export")
                .value_name("NAME[,NAME...]").value_delimiter(',')
                .action(clap::ArgAction::Append)
                .help("Also select checked functions; #[js.export] functions are discovered automatically"))
            .arg(Arg::new("name").long("name").value_name("ADDON")
                .help("Addon name (default: file stem)"))
            .arg(Arg::new("output").short('o').long("output").value_name("DIR")
                .help("Output directory (default: dist/js/<addon>)")))
        .subcommand(ClapCommand::new("c-lib")
            .about("Build a host C static library and header from Mikasa functions")
            .arg(Arg::new("input").value_name("FILE").index(1))
            .arg(Arg::new("exports").long("export").required(true)
                .value_name("NAME[,NAME...]").value_delimiter(',')
                .action(clap::ArgAction::Append)
                .help("Export these top-level functions, each with a #[needs(...)] contract"))
            .arg(Arg::new("name").long("name").value_name("LIBRARY")
                .help("Library name and symbol prefix (default: file stem)"))
            .arg(Arg::new("output").short('o').long("output").value_name("DIR")
                .help("Output directory (default: dist/c/<library>)")))
        .subcommand(ClapCommand::new("package")
            .about("Manage pinned Mikasa source packages (shared cache)")
            .subcommand_required(true)
            .subcommand(ClapCommand::new("add")
                .about("Register a pinned public GitHub source package")
                .arg(Arg::new("name").value_name("NAME").required(true))
                .arg(Arg::new("url").value_name("GITHUB_URL").required(true))
                .arg(Arg::new("rev").long("rev").value_name("COMMIT_SHA").help("Full commit SHA (default: pin current HEAD once)"))
                .arg(Arg::new("entry").long("entry").value_name("FILE").default_value("lib.mika")))
            .subcommand(ClapCommand::new("install").about("Restore packages from mikasa-packages.lock"))
            .subcommand(ClapCommand::new("list").about("List locked source packages"))
            .subcommand(ClapCommand::new("remove").about("Remove a project package pin; keep the shared cache").arg(Arg::new("name").value_name("NAME").required(true))))
        .subcommand(ClapCommand::new("init")
            .about("Scaffold a new Mikasa project (properties.kson, main.mika, .gitignore) — no cargo needed")
        )
        .subcommand(ClapCommand::new("install")
            .about("Register dependencies; @cargo/NAME[@VERSION] downloads through Cargo into the shared cache without compiling. Bare names retain registry metadata mode.")
            .arg(Arg::new("package")
                .help("Crate to register, or download via @cargo/NAME[@VERSION]. Omit to install everything in properties.kson.")
                .value_name("NAME[@VERSION]")
                .required(false)
                .index(1))
            .arg(Arg::new("offline").long("offline").action(clap::ArgAction::SetTrue)
                .help("For @cargo packages, use only the existing global Cargo cache"))
        )
        .subcommand(ClapCommand::new("rust")
            .about("Prepare local Rust sources for ordinary imports in Native AOT")
            .subcommand_required(true)
            .subcommand(ClapCommand::new("bind")
                .about("Compile a trusted .rs file or local Cargo library into a cached native scalar adapter")
                .arg(Arg::new("path").value_name("RS_FILE|CRATE_DIR|CARGO_TOML").required(true).index(1))
                .arg(Arg::new("trust").long("trust").action(clap::ArgAction::SetTrue)
                    .help("Authorize compilation and any build scripts for the reviewed local Rust source"))))
        .subcommand(ClapCommand::new("cargo")
            .about("Fetch Rust registry crates and manage explicit native adapters")
            .subcommand_required(true)
            .subcommand(ClapCommand::new("fetch")
                .about("Fetch @cargo/NAME[@VERSION], or restore the recorded Cargo lock")
                .arg(Arg::new("package").value_name("@cargo/NAME[@VERSION]").index(1))
                .arg(Arg::new("offline").long("offline").action(clap::ArgAction::SetTrue)))
            .subcommand(ClapCommand::new("remove")
                .about("Remove an @cargo dependency from the project graph offline; keep the shared cache")
                .arg(Arg::new("name").required(true).value_name("@cargo/NAME").index(1)))
            .subcommand(ClapCommand::new("unbind")
                .about("Remove this host's generated project adapter wrapper; keep the shared binary and cache")
                .arg(Arg::new("name").required(true).value_name("@cargo/NAME").index(1)))
            .subcommand(ClapCommand::new("bind")
                .about("Explicitly compile a trusted locked Rust cdylib with declared C ABI exports (not a download)")
                .arg(Arg::new("name").required(true).value_name("@cargo/NAME").index(1))
                .arg(Arg::new("manifest").long("manifest").required(true).value_name("CARGO_TOML"))
                .arg(Arg::new("exports").long("exports").required(true).value_name("ABI_JSON"))
                .arg(Arg::new("trust").long("trust").action(clap::ArgAction::SetTrue)
                    .help("Authorize compilation and execution of the selected Rust crate's build scripts"))))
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
            .about("Inspect or clean Mikasa transpilation and registry caches")
            .arg(Arg::new("action")
                .help("status (default) or clean")
                .value_name("ACTION")
                .required(false)
                .index(1))
        )
        // `mikasa build <file>` — a friendly alias for `mikasa -c -i <file>`.
        // Accepts the same flags so `mikasa build app.mui --release --clean` works
        // exactly like `mikasa -c -i app.mui --release --clean`.
        .subcommand(ClapCommand::new("build")
            .about("Build a native executable or explicitly annotated Node-API addon")
            .arg(Arg::new("input")
                .help("File (.mika/.mui, or a legacy .crs/.crm) or directory to compile")
                .value_name("FILE")
                .required(false)
                .index(1))
            .arg(Arg::new("output").short('o').long("output")
                .help("Output executable path; directory for Rust or Node-API builds"))
            .arg(backend_flag())
            .args(dynamic_flags())
            .arg(Arg::new("services").long("services").action(clap::ArgAction::SetTrue)
                .help("Build a self-contained executable that carries the host of its native services"))
            .arg(Arg::new("owned").long("owned").action(clap::ArgAction::SetTrue).help("Build checked source artifact with --backend vm"))
            .arg(release_flag())
            .arg(debug_flag())
            .arg(Arg::new("clean").long("clean")
                .action(clap::ArgAction::SetTrue).help("Clean the output directory before compiling"))
            .arg(Arg::new("bundle").short('b').long("bundle")
                .action(clap::ArgAction::SetTrue).help("Embed app.bundle into the executable (.mui only)"))
            .arg(Arg::new("web").long("web")
                .action(clap::ArgAction::SetTrue)
                .help("Build browser package <name>_web/ for a MocidaUI file"))
            .arg(target_flag("Native windows-x86_64/linux-x86_64, or an object for ios-arm64/ios-simulator-arm64/macos-arm64/linux-arm64/android-arm64/freebsd-arm64/netbsd-arm64/openbsd-arm64; napi addon; Rust target with --backend rust"))
            .arg(Arg::new("max-bytes").long("max-bytes").value_name("BYTES").value_parser(clap::value_parser!(u64).range(1..)).help("Refuse native executable exceeding this size"))
            .arg(Arg::new("gui").long("gui").action(clap::ArgAction::SetTrue)
                .help("Build a Windows GUI executable without a console"))
            .arg(Arg::new("compress").long("compress").action(clap::ArgAction::SetTrue).conflicts_with("shared-runtime")
                .help("Compress the whole executable; it unpacks into the user cache on first start (dynamic programs)"))
            .arg(Arg::new("shared-runtime").long("shared-runtime").action(clap::ArgAction::SetTrue)
                .help("Build a small launcher with the compiled program; the runtime is one file beside it (dynamic programs)"))
            .args(native_grants::build_flags())
            .arg(Arg::new("locked").long("locked").action(clap::ArgAction::SetTrue).help("Verify native source lock"))
            .arg(Arg::new("lockfile").long("lockfile").requires("locked").value_name("FILE").value_parser(clap::value_parser!(path::PathBuf)))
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
        // `mikasa vm run/build <file>` (alias `virtual`) — execute a .crs through
        // the Astra tree-walking interpreter instead of transpiling to Rust. No
        // cargo/rustc needed.
        .subcommand(ClapCommand::new("vm")
            .alias("virtual")
            .hide(true)
            .about("Run a .mika through the Astra interpreter (no Rust build)")
            .subcommand_required(true)
            .subcommand(ClapCommand::new("run")
                .about("Interpret a .mika file with Astra")
                .arg(Arg::new("input").value_name("FILE").index(1))
                .arg(Arg::new("owned").long("owned").action(clap::ArgAction::SetTrue)
                    .help("Verify local heap ownership from source or a checked source package"))
                .arg(program_args_flag()))
            .subcommand(ClapCommand::new("check")
                .about("Verify ownership of source or a checked source package without running it")
                .arg(Arg::new("input").value_name("FILE").index(1))
                .arg(Arg::new("owned").long("owned").required(true)
                    .action(clap::ArgAction::SetTrue)
                    .help("Run the checked VM ownership verifier")))
            .subcommand(ClapCommand::new("build")
                .about("Build Astra bytecode or a native executable")
                .arg(Arg::new("input").value_name("FILE").index(1))
                .arg(Arg::new("native").long("native")
                    .action(clap::ArgAction::SetTrue)
                    .help("Emit a standalone native executable instead of .ast bytecode"))
                .arg(Arg::new("owned").long("owned").conflicts_with("native")
                    .action(clap::ArgAction::SetTrue)
                    .help("Verify and package source for 'mikasa vm run --owned'"))
                .arg(Arg::new("target").long("target").requires("native")
                    .value_parser(clap::builder::PossibleValuesParser::new(astra_vm::native_cli::BUILD_TARGETS)))
                .arg(Arg::new("max-bytes").long("max-bytes").requires("native").value_name("BYTES")
                    .value_parser(clap::value_parser!(u64).range(1..))
                    .help("Refuse to write a native executable larger than this many bytes"))
                .arg(Arg::new("locked").long("locked").requires("native")
                    .action(clap::ArgAction::SetTrue)
                    .help("Require unchanged inputs from the native source lock"))
                .arg(Arg::new("lockfile").long("lockfile").requires("locked").value_name("FILE")
                    .value_parser(clap::value_parser!(std::path::PathBuf))
                    .help("Override the default astra.<target>.lock path"))
                .arg(Arg::new("output").short('o').long("output").value_name("FILE")
                    .value_parser(clap::value_parser!(std::path::PathBuf))))
            .subcommand(ClapCommand::new("native-services")
                .about("Build and execute checked native machine code with the shared service runtime")
                .arg(Arg::new("input").value_name("FILE").index(1).required(true))
                .arg(Arg::new("wsl").long("wsl").action(clap::ArgAction::SetTrue)
                    .help("On Windows, execute the Linux x86-64 image in WSL"))
                .arg(Arg::new("timeout-seconds").long("timeout-seconds").value_name("SECONDS")
                    .value_parser(clap::value_parser!(u64).range(0..=3600)).default_value("120")))
            .subcommand(native_lock_command())
        )
        .subcommand(native_lock_command())
        .subcommand(ClapCommand::new("update")
            .visible_alias("upgrade")
            .about("Download the latest Mikasa nightly from GitHub and replace this install (no cargo needed)")
        )
        // Fast static check by default (no cargo). Heavy Rust/Miri via --miri.
        .subcommand(ClapCommand::new("test")
            .about("Run named test blocks in a Mikasa file")
            .arg(Arg::new("input").value_name("FILE").index(1))
            .arg(Arg::new("filter").value_name("FILTER").index(2)
                .help("Only run tests whose name contains this text"))
            .arg(Arg::new("list").long("list").action(clap::ArgAction::SetTrue)
                .help("List test names without running them"))
            .arg(Arg::new("cases").long("cases").value_name("N").default_value("16")
                .help("Number of seeds for a property test"))
            .arg(Arg::new("backend").long("backend").value_parser(["managed"])
                .help("Run the tests as managed AOT code")))
        .subcommand(ClapCommand::new("check")
            .about("Check source syntax, imports, and warnings without compiling")
            .arg(Arg::new("input")
                .help("Files or directories to check (default: project entry or .)")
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
            .arg(target_flag("Evaluate source configuration for this target"))
            .arg(Arg::new("backend").long("backend").value_parser(["native", "vm", "rust"]).help("Check the selected backend, instead of fast source diagnostics"))
        ))
});

fn native_lock_command() -> ClapCommand {
    ClapCommand::new("lock")
        .about("Record exact project-local inputs for a direct native build")
        .arg(
            Arg::new("input")
                .value_name("FILE")
                .index(1)
                .help("Source file (default: configured entry or main.mika)"),
        )
        .arg(
            Arg::new("target")
                .long("target")
                .value_name("TARGET")
                .value_parser(clap::builder::PossibleValuesParser::new(
                    astra_vm::native_cli::TARGETS,
                ))
                .help("Native target (default: configuration or host)"),
        )
        .arg(
            Arg::new("output")
                .short('o')
                .long("output")
                .value_name("FILE")
                .value_parser(clap::value_parser!(std::path::PathBuf))
                .help("Lockfile path (default: astra.<target>.lock)"),
        )
        .arg(
            Arg::new("update")
                .long("update")
                .action(clap::ArgAction::SetTrue)
                .help("Update an existing lock for the same target"),
        )
}

fn backend_flag() -> Arg {
    Arg::new("backend")
        .long("backend")
        .value_parser(["native", "llvm", "managed", "vm", "jit", "rust"])
        .help("Execution backend (default: native); --jit is short for --backend jit")
}

fn release_flag() -> Arg {
    Arg::new("release")
        .short('r')
        .long("release")
        .conflicts_with("debug")
        .action(clap::ArgAction::SetTrue)
        .help("Compile in release mode")
}

fn debug_flag() -> Arg {
    Arg::new("debug")
        .long("debug")
        .action(clap::ArgAction::SetTrue)
        .help("Use debug mode even if the project defaults to release")
}

fn target_flag(help: &'static str) -> Arg {
    Arg::new("target")
        .long("target")
        .value_name("TARGET")
        .help(help)
}

fn program_args_flag() -> Arg {
    Arg::new("program-args")
        .value_name("ARGS")
        .index(2)
        .last(true)
        .num_args(0..)
        .allow_hyphen_values(true)
        .help("Arguments passed to the program after --")
}

/// Print the deprecation warning for a legacy extension. `mikasa build` and
/// `mikasa run` call this; the file still works, the spelling is what aged.
fn warn_deprecated_extension(file: &path::Path) {
    if let Some(ext) = file.extension().and_then(|e| e.to_str()) {
        if let Some(warning) = mikasa_syntax::ext::deprecation_warning(ext) {
            eprintln!("warning: {warning}");
        }
    }
    // `import { … } from @std` still resolves, but `mika` is the name now.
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
fn run_vm(sub: &str, p: &path::Path, output: Option<&path::Path>, args: Vec<String>) -> i32 {
    use astra_vm::loader;
    let file = p.display();

    if sub == "build" {
        let resolved = match loader::resolve_runnable_wasm(p) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("mikasa vm: {e}");
                return 1;
            }
        };
        if let Err(error) = astra_vm::bytecode::check_portable_imports(&resolved.program.items) {
            eprintln!("mikasa vm build: {error}");
            return 1;
        }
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
        let out = output
            .map(path::Path::to_owned)
            .unwrap_or_else(|| p.with_extension(mikasa_syntax::ext::ARTIFACT));
        let bytes = astra_vm::bytecode::compile(&resolved.program.items, &modules);
        if out == p || (out.exists() && out.canonicalize().ok() == p.canonicalize().ok()) {
            eprintln!("mikasa vm: refusing to overwrite the input source");
            return 1;
        }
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
                eprintln!("mikasa vm: could not write {}: {e}", out.display());
                1
            }
        }
    } else {
        astra_vm::script_args::set(args);
        // Resolve the Mikasa program + Rust to run via wasm.
        let resolved = match loader::resolve_runnable_wasm(p) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("mikasa vm: {e}");
                return 1;
            }
        };

        let mut interp = astra_vm::interp::Interpreter::new();
        // Wasm already embedded in a `.loy` — no rustc needed.
        for m in &resolved.wasm_modules {
            if let Err(e) = interp.register_wasm_bytes(&m.names, &m.bytes) {
                eprintln!("mikasa vm: embedded wasm failed to load: {e}");
                return 1;
            }
        }
        for imp in &resolved.rs_imports {
            let rt = match imp.load_wasm() {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!(
                        "mikasa vm: could not run {} via wasm ({e}). \
                             Use the Rust transpiler: mikasa run --backend rust {file}",
                        imp.path().display()
                    );
                    return 1;
                }
            };
            if let Some(missing) = imp.names.iter().find(|n| !rt.exports(n)) {
                eprintln!(
                    "mikasa vm: `{missing}` from {} isn't exported after wrap. \
                     Use: mikasa run --backend rust {file}",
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
                    "mikasa vm: runtime error @ {}..{}: {}",
                    e.span.start, e.span.end, e.message
                );
                1
            }
        }
    }
}

/// Build date stamped in by `build.rs` at compile time (UTC, `YYYY-MM-DD`).
const BUILD_DATE: &str = env!("MIKASA_BUILD_DATE");

/// CalVer `0.YY.M` derived from the build date by `build.rs` — also used by the legacy alias.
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

fn collect_directory_input(path: &path::Path, output: &path::Path, files: &mut Vec<String>) {
    let excluded = path.canonicalize().ok().and_then(|root| {
        let output = output.canonicalize().ok()?;
        let relative = output.strip_prefix(root).ok()?;
        Some(if relative.as_os_str().is_empty() {
            path.join("rust")
        } else {
            path.join(relative)
        })
    });
    for entry in walkdir::WalkDir::new(path)
        .follow_links(true)
        .into_iter()
        .filter_entry(|entry| excluded.as_deref() != Some(entry.path()))
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
    {
        files.push(entry.path().to_string_lossy().into_owned());
    }
}

fn fail(message: impl std::fmt::Display) -> ! {
    astra_vm::terminal::error("mikasa", message);
    std::process::exit(1);
}

fn project(input: Option<&path::Path>) -> cli_project::Project {
    cli_project::Project::locate(input).unwrap_or_else(|error| fail(error))
}

fn input_string(file: &path::Path) -> String {
    let text = file
        .to_str()
        .unwrap_or_else(|| fail(format!("path is not UTF-8: {}", file.display())));
    // canonicalize returns verbatim Windows paths. The existing transpiler
    // converts their backslashes to forward slashes, which is only valid on
    // their ordinary drive/UNC spelling.
    #[cfg(windows)]
    if let Some(text) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{text}");
    } else if let Some(text) = text.strip_prefix(r"\\?\") {
        if text.as_bytes().get(1) == Some(&b':') {
            return text.to_owned();
        }
    }
    text.to_owned()
}

fn option<'a>(
    root: &'a clap::ArgMatches,
    sub: Option<&'a clap::ArgMatches>,
    key: &str,
) -> Option<&'a str> {
    sub.and_then(|matches| matches.try_get_one::<String>(key).ok().flatten())
        .or_else(|| root.try_get_one::<String>(key).ok().flatten())
        .map(String::as_str)
}

fn flag(matches: &clap::ArgMatches, key: &str) -> bool {
    matches
        .try_get_one::<bool>(key)
        .ok()
        .flatten()
        .copied()
        .unwrap_or(false)
}

fn program_args(matches: &clap::ArgMatches) -> Vec<String> {
    matches
        .get_many::<String>("program-args")
        .map(|args| args.cloned().collect())
        .unwrap_or_default()
}

fn profile(matches: &clap::ArgMatches) -> Option<bool> {
    if flag(matches, "debug") {
        Some(false)
    } else if flag(matches, "release") {
        Some(true)
    } else {
        None
    }
}

fn set_target(target: Option<&str>) {
    if let Some(target) = target {
        env::set_var("CFORGE_TARGET", transpiler::build::resolve_target(target));
    }
}

fn require_rust(cargo_available: bool) {
    if !cargo_available {
        fail("Cargo is required for this command. Install Rust from https://rustup.rs/ or use `mikasa vm`.");
    }
    if !is_command_available("rustc") {
        fail("rustc is required for this command. Install Rust from https://rustup.rs/.");
    }
}

fn setup_transpiler() {
    env::set_var("CFORGE_VERSION", CFORGE_VERSION);
    env::set_var("MIKASA_VERSION", MIKASA_VERSION);
    if env::var_os("MIKASA_PATH").is_none() {
        if let Ok(exe) = env::current_exe() {
            if let Some(parent) = exe.parent() {
                env::set_var("MIKASA_PATH", parent);
            }
        }
    }
}

fn check_paths(
    root: &clap::ArgMatches,
    matches: &clap::ArgMatches,
) -> (cli_project::Project, Vec<String>) {
    let requested: Vec<&path::Path> = matches
        .get_many::<String>("input")
        .into_iter()
        .flatten()
        .map(path::Path::new)
        .collect();
    let project = project(match requested.as_slice() {
        [single] => Some(*single),
        _ => None,
    });
    let paths = if requested.is_empty() {
        vec![input_string(&project.input(None, "."))]
    } else {
        requested
            .into_iter()
            .map(|file| input_string(&project.invocation_path(file)))
            .collect()
    };
    set_target(option(root, Some(matches), "target").or_else(|| project.rust_target()));
    (project, paths)
}

fn selected_native_target<'a>(
    project: &'a cli_project::Project,
    explicit: Option<&'a str>,
) -> Option<&'a str> {
    explicit.or_else(|| {
        project
            .config
            .as_ref()
            .and_then(|config| config.native_target.as_deref())
    })
}

fn backend_output(
    project: &cli_project::Project,
    input: &path::Path,
    output: Option<&path::Path>,
    extension: &str,
) -> path::PathBuf {
    if let Some(output) = output {
        project.invocation_path(output)
    } else {
        project
            .output(None)
            .join(input.file_name().unwrap_or_default())
            .with_extension(extension)
    }
}

fn run_owned(input: &path::Path, program_args: Vec<String>) -> i32 {
    astra_vm::script_args::set(program_args);
    let result = astra_vm::loader::resolve_owned_input(input).and_then(|source| {
        astra_vm::interp::Interpreter::new()
            .run_owned_program(&source.program)
            .map_err(|error| error.message)
    });
    match result {
        Ok(_) => 0,
        Err(error) => {
            eprintln!("mikasa vm: {error}");
            1
        }
    }
}

fn native_lock_command_run(args: &clap::ArgMatches) -> i32 {
    let explicit = args.get_one::<String>("input").map(path::Path::new);
    let project = project(explicit);
    let input = project.input(explicit, "main.mika");
    let target = selected_native_target(
        &project,
        args.get_one::<String>("target").map(String::as_str),
    );
    let output = args
        .get_one::<path::PathBuf>("output")
        .map(|p| project.invocation_path(p));
    let options = astra_vm::native_cli::SourceLockOptions {
        root: project.root(),
        path: output.as_deref(),
    };
    match astra_vm::native_cli::write_lock(&input, target, options, args.get_flag("update")) {
        Ok(out) => {
            println!("locked: {}", out.display());
            0
        }
        Err(error) => {
            eprintln!("mikasa lock: {error}");
            1
        }
    }
}

fn run_vm_command(matches: &clap::ArgMatches) -> i32 {
    let (sub, args) = matches.subcommand().expect("clap requires a vm subcommand");
    let explicit = args.get_one::<String>("input").map(path::Path::new);
    let project = project(explicit);
    let input = project.input(explicit, "main.mika");
    warn_deprecated_extension(&input);
    if sub == "native-services" {
        let timeout = *args
            .get_one::<u64>("timeout-seconds")
            .expect("default timeout");
        return match astra_vm::hosted_native_services::run(&input, args.get_flag("wsl"), timeout) {
            Ok(code) => i32::from(code),
            Err(error) => {
                eprintln!("mikasa vm native-services: {error}");
                1
            }
        };
    }
    if sub == "check" {
        return match astra_vm::loader::check_owned_input(&input) {
            Ok(()) => {
                println!("checked ownership: {}", input.display());
                0
            }
            Err(error) => {
                eprintln!("mikasa vm check --owned: {error}");
                1
            }
        };
    }
    if sub == "run" {
        if args.get_flag("owned") {
            return run_owned(&input, program_args(args));
        }
        return run_vm(sub, &input, None, program_args(args));
    }

    let configured = project.config.as_ref();
    let target = args
        .get_one::<String>("target")
        .map(String::as_str)
        .or_else(|| configured.and_then(|cfg| cfg.native_target.as_deref()));
    let explicit_output = args
        .get_one::<path::PathBuf>("output")
        .map(|out| project.invocation_path(out));
    if sub == "lock" {
        return native_lock_command_run(args);
    }
    if args.get_flag("native") {
        let lockfile = args
            .get_one::<path::PathBuf>("lockfile")
            .map(|path| project.invocation_path(path));
        let lock = args
            .get_flag("locked")
            .then_some(astra_vm::native_cli::SourceLockOptions {
                root: project.root(),
                path: lockfile.as_deref(),
            });
        match astra_vm::native_cli::build_with_size_limit(
            &input,
            explicit_output.as_deref(),
            target,
            configured.and_then(|cfg| cfg.output_dir.as_deref()),
            lock,
            args.get_one::<u64>("max-bytes").copied(),
        ) {
            Ok(out) => {
                println!("compiled: {}", out.display());
                0
            }
            Err(err) => {
                eprintln!("mikasa vm native: {err}");
                1
            }
        }
    } else {
        let output = explicit_output.or_else(|| {
            let dir = configured?.output_dir.as_ref()?;
            let name = input.file_name()?;
            fs::create_dir_all(dir).unwrap_or_else(|e| {
                fail(format!(
                    "cannot create output directory {}: {e}",
                    dir.display()
                ))
            });
            Some(dir.join(name).with_extension(mikasa_syntax::ext::ARTIFACT))
        });
        if args.get_flag("owned") {
            match astra_vm::loader::build_owned_artifact(&input, output.as_deref()) {
                Ok(path) => {
                    println!("compiled checked sources: {}", path.display());
                    0
                }
                Err(error) => {
                    eprintln!("mikasa vm build --owned: {error}");
                    1
                }
            }
        } else {
            run_vm(sub, &input, output.as_deref(), Vec::new())
        }
    }
}

fn is_ancestor(output: &path::Path, protected: &path::Path) -> bool {
    protected
        .canonicalize()
        .unwrap_or_else(|_| protected.to_owned())
        .starts_with(output)
}

// A configured path is not authorization to remove an arbitrary directory.
// Only clean a custom config-derived output if this tool found it empty when
// first used and it still resolves strictly inside this project.
const CLEAN_MARKER: &str = ".mikasa-build-output";

fn prepare_output(
    project: &cli_project::Project,
    input: &path::Path,
    output: &path::Path,
    configured: bool,
    clean: bool,
) {
    let info = fs::symlink_metadata(output);
    if let Err(ref error) = info {
        if error.kind() != std::io::ErrorKind::NotFound {
            fail(format!(
                "cannot inspect output {}: {error}",
                output.display()
            ));
        }
    }
    if clean && info.is_ok() {
        if info.is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            fail(format!("refusing to clean a symlink: {}", output.display()));
        }
        let resolved = output
            .canonicalize()
            .unwrap_or_else(|e| fail(format!("cannot resolve {}: {e}", output.display())));
        if is_ancestor(&resolved, input)
            || is_ancestor(&resolved, &project.cwd)
            || project
                .root()
                .is_some_and(|root| is_ancestor(&resolved, root))
        {
            fail(format!(
                "refusing to clean {}: it contains the input or project directory",
                output.display()
            ));
        }
        if configured
            && (!project
                .root()
                .is_some_and(|root| resolved.starts_with(root))
                || !fs::symlink_metadata(resolved.join(CLEAN_MARKER))
                    .is_ok_and(|info| info.is_file()))
        {
            fail(format!(
                "refusing to clean unowned configured output {}; set a new build.output_dir",
                output.display()
            ));
        }
        fs::remove_dir_all(&resolved)
            .unwrap_or_else(|e| fail(format!("cannot clean {}: {e}", output.display())));
        println!("Cleaned output directory: {}", output.display());
    }
    fs::create_dir_all(output).unwrap_or_else(|e| {
        fail(format!(
            "cannot create output directory {}: {e}",
            output.display()
        ))
    });
    if configured
        && project.root().is_some_and(|root| {
            output
                .canonicalize()
                .is_ok_and(|dir| dir != root && dir.starts_with(root))
        })
        && fs::read_dir(output).is_ok_and(|mut children| children.next().is_none())
    {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(output.join(CLEAN_MARKER))
        {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => fail(format!(
                "cannot mark output directory {}: {e}",
                output.display()
            )),
        }
    }
}

fn doctor() -> i32 {
    println!("Mikasa v{MIKASA_VERSION} ({BUILD_DATE}, {GIT_HASH})");
    let result = cli_project::Project::locate(None);
    match &result {
        Ok(project) => cli_project::show(project),
        Err(error) => astra_vm::terminal::error("Config error", error),
    }
    for tool in ["cargo", "rustc"] {
        let version = ProcessCommand::new(tool)
            .arg("--version")
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok());
        if let Some(version) = version {
            transpiler::diagnostics::pretty::field(
                tool,
                version.lines().next().unwrap_or("available"),
            );
        } else {
            transpiler::diagnostics::pretty::field(
                tool,
                "not available (only needed for the Rust backend and Rust imports)",
            );
        }
    }
    transpiler::diagnostics::pretty::field(
        "Mikasa Native targets",
        astra_vm::native_cli::BUILD_TARGETS.join(", "),
    );
    transpiler::diagnostics::pretty::field("Astra VM", "built in");
    transpiler::diagnostics::pretty::field(
        "JIT",
        if cfg!(feature = "jit") {
            "mikasa jit / astra jit"
        } else {
            "disabled in this build"
        },
    );
    i32::from(result.is_err())
}

/// The runtime library LLVM AOT links with, or why this machine cannot use it.
fn llvm_toolchain() -> Result<path::PathBuf, String> {
    if !mikasa_managed::llvm_supported() {
        return Err("the LLVM backend supports Windows x64, Linux x64 and macOS".into());
    }
    let clang = mikasa_managed::clang();
    let found = std::process::Command::new(&clang)
        .arg("--version")
        .output()
        .is_ok_and(|out| out.status.success());
    if !found {
        let how = if cfg!(windows) {
            "winget install LLVM.LLVM"
        } else if cfg!(target_os = "macos") {
            "brew install llvm"
        } else {
            "apt install clang lld"
        };
        return Err(format!("clang was not found; install it with `{how}`"));
    }
    let name = if cfg!(windows) {
        "mikasa_managed.lib"
    } else {
        "libmikasa_managed.a"
    };
    let runtime = env::var_os("MIKASA_RT_LIB")
        .map(path::PathBuf::from)
        .unwrap_or_else(|| {
            env::current_exe()
                .unwrap_or_else(|error| fail(error))
                .with_file_name(name)
        });
    if !runtime.is_file() {
        return Err(format!(
            "no runtime library at {}; put {name} beside mikasa or set MIKASA_RT_LIB",
            runtime.display()
        ));
    }
    Ok(runtime)
}

fn build_llvm(input: &path::Path, output: &path::Path) -> Result<(), String> {
    mikasa_managed::build_llvm(input, output, &llvm_toolchain()?)
}

/// Builds the program in a directory of its own and runs it.
fn run_llvm(input: &path::Path, args: &[String]) -> Result<i32, String> {
    let dir = env::temp_dir().join(format!("mikasa-llvm-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let exe = dir
        .join("program")
        .with_extension(env::consts::EXE_EXTENSION);
    let status = build_llvm(input, &exe).and_then(|()| {
        std::process::Command::new(&exe)
            .args(args)
            .status()
            .map_err(|e| e.to_string())
    });
    let _ = fs::remove_dir_all(&dir);
    Ok(status?.code().unwrap_or(1))
}

/// Builds with the static native compiler in a process of its own, which ends
/// with an error for any program outside what it compiles.
fn static_native(input: &path::Path, output: &path::Path) -> bool {
    env::current_exe().is_ok_and(|exe| {
        std::process::Command::new(exe)
            .args(["build", "--backend", "native", "--strict"])
            .arg(input)
            .arg("-o")
            .arg(output)
            .output()
            .is_ok_and(|out| out.status.success())
    }) && !needs_services(output)
}

/// A static program that reaches for a native service carries no host for it and
/// stops with this message.
fn needs_services(exe: &path::Path) -> bool {
    const MARK: &[u8] = b"native service protocol unavailable";
    fs::read(exe).map_or(true, |image| image.windows(MARK.len()).any(|at| at == MARK))
}

/// Runs the program as the static compiler builds it, if that compiles it.
fn run_static(input: &path::Path, args: &[String]) -> Option<i32> {
    let dir = env::temp_dir().join(format!("mikasa-static-{}", std::process::id()));
    fs::create_dir_all(&dir).ok()?;
    let exe = dir
        .join("program")
        .with_extension(env::consts::EXE_EXTENSION);
    let status = static_native(input, &exe)
        .then(|| std::process::Command::new(&exe).args(args).status().ok())
        .flatten();
    let _ = fs::remove_dir_all(&dir);
    status.map(|status| status.code().unwrap_or(1))
}

fn run_managed(
    mode: mikasa_managed::Mode,
    input: &path::Path,
    output: Option<&path::Path>,
    args: Vec<String>,
) -> i32 {
    let exe = env::current_exe().unwrap_or_else(|error| fail(error));
    let sibling = exe.with_file_name("mikasa-managed.exe");
    let stub = if sibling.is_file() { sibling } else { exe };
    mikasa_managed::drive(mode, input, output, &stub, args).unwrap_or_else(|error| fail(error))
}

/// A managed program built on top of this executable runs instead of the CLI.
fn packed_managed() -> Option<i32> {
    use std::io::{Read, Seek, SeekFrom};
    if !mikasa_managed::supported() {
        return None;
    }
    let exe = env::current_exe().ok()?;
    let mut file = fs::File::open(&exe).ok()?;
    let mut tail = [0u8; 8];
    file.seek(SeekFrom::End(-8)).ok()?;
    file.read_exact(&mut tail).ok()?;
    if &tail != mikasa_managed::abi::MAGIC {
        return None;
    }
    mikasa_managed::run_packed(&fs::read(&exe).ok()?)
}

fn dynamic_flags() -> [Arg; 2] {
    [
        Arg::new("dynamic")
            .long("dynamic")
            .action(clap::ArgAction::SetTrue)
            .conflicts_with("strict")
            .help("Compile to dynamic native code, which accepts everything the VM runs"),
        Arg::new("strict")
            .long("strict")
            .action(clap::ArgAction::SetTrue)
            .help("Use only the static native compiler and refuse what it cannot compile"),
    ]
}

fn main() -> std::process::ExitCode {
    if let Some(status) = astra_vm::interp::compiled::run_packed() {
        std::process::exit(status);
    }
    if let Some(status) = packed_managed() {
        std::process::exit(status);
    }
    let mut argv: Vec<_> = env::args_os().collect();
    // Windows cannot set the child argv[0] through Command; the SDK frontend
    // passes its original display name once so help/usage stays canonical.
    if let Some(name) = env::var_os("MIKASA_SDK_ARG0") {
        env::remove_var("MIKASA_SDK_ARG0");
        if let Some(first) = argv.first_mut() {
            *first = name;
        }
    }
    argv = astra_vm::cli_tools::short_run(
        argv,
        |name| BASE_CMD.find_subcommand(name).is_some(),
        &["run", "--backend", "jit"],
    );
    if let Some(status) = astra_vm::cli_tools::Tool::run_direct(&argv) {
        return status;
    }
    use std::io::IsTerminal;
    let streams_are_terminals = std::io::stdout().is_terminal() && std::io::stderr().is_terminal();
    colored::control::set_override(astra_vm::terminal::use_color(streams_are_terminals));
    let color = if astra_vm::terminal::stream_styles_allowed(streams_are_terminals) {
        clap::ColorChoice::Auto
    } else {
        clap::ColorChoice::Never
    };
    let matches = BASE_CMD.clone().color(color).get_matches_from(argv);
    // Global/compiler flags before a host tool still take the canonical parser.
    if let Some(tool) = astra_vm::cli_tools::Tool::selected(&matches) {
        return tool.run();
    }
    compiler_main(matches);
    std::process::ExitCode::SUCCESS
}

fn compiler_main(matches: clap::ArgMatches) {
    if matches.get_flag("version") {
        println!("mikasa v{MIKASA_VERSION} (build {BUILD_DATE}, commit {GIT_HASH})");
        return;
    }

    // Project management, static checks, and the Astra VM work without Rust.
    match matches.subcommand() {
        Some(("prepare", args)) => {
            let project = project(None);
            let config = project.declarative.as_ref().unwrap_or_else(|| fail("No declarative $cargo, $rust_adapters or $runtime sections found in properties.kson"));
            cli_project_kson::prepare(config, args.get_flag("offline"), args.get_flag("trust"))
                .unwrap_or_else(|error| fail(error));
            return;
        }
        Some(("config", args)) => {
            let project = project(None);
            if args.subcommand_name() == Some("init") {
                cli_project::init(&project).unwrap_or_else(|error| fail(error));
            } else {
                cli_project::show(&project);
            }
            return;
        }
        Some(("doctor", _)) => std::process::exit(doctor()),
        Some(("run-guarded-rust", args)) => std::process::exit(mikasa_guarded_rust::run(
            args.get_one::<path::PathBuf>("input")
                .expect("required by clap")
                .clone(),
            args.get_one::<String>("allow-http-origin").cloned(),
            args.get_one::<std::net::IpAddr>("http-connect-ip").copied(),
        )),
        Some(("jit-guarded", args)) => {
            #[cfg(feature = "jit")]
            std::process::exit(mikasa_guarded_rust::run_jit(
                args.get_one::<path::PathBuf>("input")
                    .expect("required by clap")
                    .clone(),
                args.get_one::<String>("allow-http-origin").cloned(),
                args.get_one::<std::net::IpAddr>("http-connect-ip").copied(),
            ));
            #[cfg(not(feature = "jit"))]
            {
                let _ = args;
                eprintln!("mikasa jit-guarded: this binary was built without JIT support");
                std::process::exit(1);
            }
        }
        Some(("aot-guarded", args)) => {
            #[cfg(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            ))]
            std::process::exit(mikasa_guarded_rust::run_aot(
                args.get_one::<path::PathBuf>("input")
                    .expect("required by clap")
                    .clone(),
                args.get_one::<String>("allow-http-origin").cloned(),
                args.get_one::<std::net::IpAddr>("http-connect-ip").copied(),
                args.get_flag("wsl"),
            ));
            #[cfg(not(all(
                any(target_os = "linux", target_os = "windows"),
                target_arch = "x86_64"
            )))]
            {
                let _ = args;
                eprintln!("mikasa aot-guarded: hosted AOT requires Windows or Linux x86-64");
                std::process::exit(1);
            }
        }
        Some(("verify", args)) => {
            let explicit = args.get_one::<String>("input").map(path::Path::new);
            let selected = args.get_one::<String>("function").map(String::as_str);
            let format = ReportFormat::selected(args);
            let max_findings = args.get_one::<u8>("max-findings").copied();
            let show_proved = args.get_flag("show-proved");
            if format == ReportFormat::Text && (max_findings.is_some() || show_proved) {
                eprintln!(
                    "verify: --max-findings and --show-proved require --format json, compact, or goals"
                );
                std::process::exit(2);
            }
            std::process::exit(mikasa_verify::run(
                explicit,
                mikasa_verify::Options {
                    selected,
                    format,
                    max_findings: usize::from(max_findings.unwrap_or(8)),
                    show_proved,
                },
            ));
        }
        Some(("proof", args)) => {
            let input = args
                .get_one::<path::PathBuf>("input")
                .expect("required by clap");
            let json = args
                .get_one::<String>("format")
                .is_some_and(|s| s == "json");
            std::process::exit(mikasa_proof_cli::run(input, json));
        }
        Some(("fix", args)) => {
            let input = args
                .get_one::<path::PathBuf>("input")
                .expect("required by clap");
            std::process::exit(mikasa_fix::run(input));
        }
        Some(("inspect", args)) => {
            let input = args
                .get_one::<path::PathBuf>("input")
                .expect("required by clap");
            let selected = args.get_one::<String>("function").map(String::as_str);
            let format = ReportFormat::selected(args);
            std::process::exit(mikasa_inspect::run(input, selected, format));
        }
        Some(("js-lib", args)) => {
            let explicit = args.get_one::<String>("input").map(path::Path::new);
            let project = project(explicit);
            let input = project.input(explicit, "main.mika");
            let output = args.get_one::<String>("output").map(path::Path::new);
            let explicit_output = output.map(|path| project.invocation_path(path));
            let exports: Vec<_> = args
                .get_many::<String>("exports")
                .into_iter()
                .flatten()
                .map(String::as_str)
                .collect();
            let artifacts = transpiler::node_library::build(
                &input,
                args.get_one::<String>("name").map(String::as_str),
                &exports,
                explicit_output.as_deref(),
                &project.output(None),
            )
            .unwrap_or_else(|error| fail(error));
            println!("Node-API addon: {}", artifacts.addon.display());
            println!("ES module: {}", artifacts.module.display());
            println!("TypeScript declarations: {}", artifacts.types.display());
            return;
        }
        Some(("c-lib", args)) => {
            let explicit = args.get_one::<String>("input").map(path::Path::new);
            let project = project(explicit);
            let input = project.input(explicit, "main.mika");
            let output = args.get_one::<String>("output").map(path::Path::new);
            let explicit_output = output.map(|path| project.invocation_path(path));
            let exports: Vec<_> = args
                .get_many::<String>("exports")
                .unwrap()
                .map(String::as_str)
                .collect();
            let artifacts = transpiler::c_library::build(
                &input,
                args.get_one::<String>("name").map(String::as_str),
                &exports,
                explicit_output.as_deref(),
                &project.output(None),
            )
            .unwrap_or_else(|error| fail(error));
            println!("Library: {}", artifacts.library.display());
            println!("Header: {}", artifacts.header.display());
            println!("Linker flags: {}", artifacts.flags.display());
            return;
        }
        Some(("package", args)) => {
            use astra_vm::source_packages as packages;
            let cwd = env::current_dir().unwrap_or_else(|e| fail(e));
            match args.subcommand() {
                Some(("add", a)) => {
                    let name = a.get_one::<String>("name").unwrap();
                    packages::add(
                        &cwd,
                        name,
                        a.get_one::<String>("url").unwrap(),
                        a.get_one::<String>("rev").map(String::as_str),
                        a.get_one::<String>("entry").unwrap(),
                    )
                    .unwrap_or_else(|e| fail(e));
                    println!("Pinned Mikasa source package {name}");
                }
                Some(("install", _)) => println!(
                    "Restored {} Mikasa source packages",
                    packages::install(&cwd).unwrap_or_else(|e| fail(e))
                ),
                Some(("list", _)) => {
                    for (name, p) in packages::list(&cwd).unwrap_or_else(|e| fail(e)) {
                        println!("{name} {} {} {}", p.url, p.revision, p.entry);
                    }
                }
                Some(("remove", a)) => {
                    packages::remove(&cwd, a.get_one::<String>("name").unwrap())
                        .unwrap_or_else(|e| fail(e));
                    println!("Removed package lock entry (shared cache retained)");
                }
                _ => unreachable!("package subcommand required"),
            }
            return;
        }
        Some(("init", _)) => {
            transpiler::packages::init();
            return;
        }
        Some(("install", args)) => {
            let package = args.get_one::<String>("package");
            let offline = args.get_flag("offline");
            match package {
                Some(package) if package.starts_with("@cargo/") => {
                    transpiler::packages::cargo_fetch::fetch(Some(package),offline).unwrap_or_else(|error|fail(error));
                }
                _ if offline => fail("--offline requires an explicit @cargo/NAME package; use mikasa cargo fetch --offline to restore the Cargo lock"),
                Some(package) => transpiler::block_on(transpiler::packages::install(package)),
                None => transpiler::block_on(transpiler::packages::install_all()),
            }
            return;
        }
        Some(("rust", args)) => {
            if let Some(("bind", bind)) = args.subcommand() {
                let cwd = std::env::current_dir().unwrap_or_else(|error| fail(error));
                let project = cwd
                    .ancestors()
                    .find(|p| p.join("properties.kson").is_file())
                    .unwrap_or(&cwd);
                let input = std::path::Path::new(bind.get_one::<String>("path").unwrap());
                let wrapper =
                    cargo_native_adapter::bind_rust(project, input, bind.get_flag("trust"))
                        .unwrap_or_else(|error| fail(error));
                println!("Prepared native Rust import: {}", wrapper.display());
            }
            return;
        }
        Some(("cargo", args)) => {
            match args.subcommand() {
                Some(("fetch", fetch)) => {
                    transpiler::packages::cargo_fetch::fetch(
                        fetch.get_one::<String>("package").map(String::as_str),
                        fetch.get_flag("offline"),
                    )
                    .unwrap_or_else(|error| fail(error));
                }
                Some(("remove", remove)) => {
                    transpiler::packages::cargo_fetch::remove(
                        remove.get_one::<String>("name").unwrap(),
                    )
                    .unwrap_or_else(|error| fail(error));
                }
                Some(("unbind", unbind)) => {
                    let name = unbind.get_one::<String>("name").unwrap();
                    let alias = mikasa_syntax::builtin_imports::cargo_adapter_alias(name)
                        .unwrap_or_else(|| fail("Expected @cargo/NAME"));
                    let project = std::env::current_dir().unwrap_or_else(|error| fail(error));
                    cargo_native_adapter::unbind(&project, alias)
                        .unwrap_or_else(|error| fail(error));
                    println!(
                        "Removed native Cargo adapter wrapper for {name}; shared cache retained."
                    );
                }
                Some(("bind", bind)) => {
                    let name = bind.get_one::<String>("name").unwrap();
                    let alias = name.strip_prefix("@cargo/").unwrap_or(name);
                    let project = std::env::current_dir().unwrap_or_else(|error| fail(error));
                    let manifest =
                        std::path::Path::new(bind.get_one::<String>("manifest").unwrap());
                    let exports = std::path::Path::new(bind.get_one::<String>("exports").unwrap());
                    let wrapper = cargo_native_adapter::bind(
                        &project,
                        alias,
                        manifest,
                        exports,
                        bind.get_flag("trust"),
                    )
                    .unwrap_or_else(|error| fail(error));
                    println!("Native Cargo adapter: {}", wrapper.display());
                }
                _ => {}
            }
            return;
        }
        Some(("remove", args)) => {
            if let Some(pkg) = args.get_one::<String>("package") {
                if pkg.starts_with("@cargo/") {
                    transpiler::packages::cargo_fetch::remove(pkg)
                        .unwrap_or_else(|error| fail(error));
                } else {
                    transpiler::packages::remove(pkg);
                }
            }
            return;
        }
        Some(("list", _)) => {
            transpiler::packages::list();
            return;
        }
        Some(("update", _)) => std::process::exit(transpiler::update::run()),
        Some(("jit", args)) => {
            #[cfg(feature = "jit")]
            {
                let explicit = args.get_one::<String>("input").map(path::Path::new);
                let project = project(explicit);
                let input = project.input(explicit, "main.mika");
                warn_deprecated_extension(&input);
                let repeat = args.get_one::<u32>("repeat").copied().unwrap_or(1);
                let fuel = args
                    .get_one::<u64>("fuel")
                    .copied()
                    .unwrap_or(5_000_000_000);
                astra_vm::jit::run(&input, repeat, fuel, args.get_flag("timings"))
                    .unwrap_or_else(|error| fail(error));
                return;
            }
            #[cfg(not(feature = "jit"))]
            {
                let _ = args;
                fail("JIT is not enabled; install Mikasa from source with --features jit");
            }
        }
        Some(("cache", args)) => {
            let action = args.get_one::<String>("action").map(String::as_str);
            transpiler::cache::handle_cache_command(action, Some("./dist"));
            return;
        }
        Some(("format", args)) => {
            let paths = args
                .get_many::<String>("input")
                .map(|paths| paths.cloned().collect::<Vec<_>>())
                .unwrap_or_else(|| vec![".".to_owned()]);
            std::process::exit(transpiler::diagnostics::format::format_command(
                &paths,
                args.get_flag("check"),
                args.get_flag("stdout"),
            ));
        }
        Some(("check", args)) => {
            let backend = args.get_one::<String>("backend").map(String::as_str);
            if matches!(backend, Some("native" | "vm")) {
                if args.get_flag("miri") || args.get_flag("no-miri") {
                    fail("--miri/--no-miri require the Rust backend");
                }
                let requested: Vec<&path::Path> = args
                    .get_many::<String>("input")
                    .into_iter()
                    .flatten()
                    .map(path::Path::new)
                    .collect();
                let explicit = match requested.as_slice() {
                    [file] => Some(*file),
                    [] => None,
                    _ => fail("backend checking expects one source file"),
                };
                let project = project(explicit);
                let input = project.input(explicit, "main.mika");
                let result = if backend == Some("native") {
                    astra_vm::native_cli::check(
                        &input,
                        selected_native_target(
                            &project,
                            args.get_one::<String>("target").map(String::as_str),
                        ),
                    )
                } else {
                    astra_vm::loader::check_owned_input(&input)
                };
                result.unwrap_or_else(|error| fail(error));
                println!("checked: {}", input.display());
                return;
            }
            let (project, paths) = check_paths(&matches, args);
            let output = project.output(option(&matches, None, "output").map(path::Path::new));
            let build_dir = output.join("rust");
            project.enter_root().unwrap_or_else(|error| fail(error));
            if backend != Some("rust") && !args.get_flag("miri") && !args.get_flag("no-miri") {
                if let Some(path) = paths.iter().find(|path| !path::Path::new(path).exists()) {
                    fail(format!("check input does not exist: {path}"));
                }
                std::process::exit(transpiler::diagnostics::check::run_fast_check_at(
                    &paths,
                    args.get_flag("deny-warnings"),
                    &build_dir,
                ));
            }

            require_rust(is_command_available("cargo"));
            setup_transpiler();
            if paths.len() != 1 || !path::Path::new(&paths[0]).is_file() {
                fail("the Rust verifier needs one source file: mikasa check --no-miri FILE");
            }
            let deps = transpiler::source::compile(paths, None, Some(input_string(&output)));
            transpiler::block_on(transpiler::build::generate_toml(deps, &output));
            std::process::exit(transpiler::diagnostics::check::run_miri_check_at(
                (backend == Some("rust") && !args.get_flag("miri")) || args.get_flag("no-miri"),
                &build_dir,
            ));
        }
        Some(("test", args)) => {
            let explicit = args.get_one::<String>("input").map(path::Path::new);
            let project = project(explicit);
            let input = project.input(explicit, "main.mika");
            if args.get_one::<String>("backend").is_some() {
                if args.get_one::<String>("filter").is_some() || args.get_flag("list") {
                    fail("--backend managed runs every test; FILTER and --list are not supported");
                }
                std::process::exit(run_managed(
                    mikasa_managed::Mode::Test,
                    &input,
                    None,
                    Vec::new(),
                ));
            }
            let cases = args
                .get_one::<String>("cases")
                .and_then(|value| value.parse().ok())
                .unwrap_or(16);
            let filter = args.get_one::<String>("filter").map(String::as_str);
            match astra_vm::named_tests::run_file(
                &input,
                astra_vm::named_tests::TestOptions {
                    list: args.get_flag("list"),
                    filter,
                    cases,
                },
            ) {
                Ok(report) => {
                    print!("{report}");
                    std::process::exit(0);
                }
                Err(report) => {
                    eprint!("{report}");
                    std::process::exit(1);
                }
            }
        }
        Some(("lock", args)) => std::process::exit(native_lock_command_run(args)),
        Some(("vm", args)) => std::process::exit(run_vm_command(args)),
        _ => {}
    }

    let run = matches.subcommand_name() == Some("run");
    let compile = matches.get_flag("compile") || matches.subcommand_name() == Some("build");
    if !compile && !run {
        print!("{}", BASE_CMD.clone().render_help());
        return;
    }

    let sub = matches.subcommand().map(|(_, sub)| sub);
    let explicit_input = option(&matches, sub, "input").map(path::Path::new);
    let explicit_output = option(&matches, sub, "output").map(path::Path::new);
    let project = project(explicit_input);
    let explicit_backend = sub
        .and_then(|sub| sub.try_get_one::<String>("backend").ok().flatten())
        .map(String::as_str);
    let runtime = project.runtime();
    let grant = sub.and_then(native_grants::Grant::of);
    let closed = grant
        .as_ref()
        .is_some_and(|g| *g != native_grants::Grant::Trust);
    // A CLI backend choice beats a configured service-enabled native run.
    // Check/build never restore packages or inherit the run-only services grant.
    let configured_services = run
        && explicit_backend.is_none_or(|backend| backend == "native")
        && runtime.and_then(|cfg| cfg.services).unwrap_or(false);
    let services = run
        && sub.is_some_and(|sub| {
            !flag(sub, "no-services") && (flag(sub, "services") || configured_services)
        });
    let requested_backend = explicit_backend
        .or_else(|| {
            (services || run && sub.is_some_and(|sub| flag(sub, "wsl"))).then_some("native")
        })
        .or_else(|| sub.and_then(|_| runtime.and_then(|runtime| runtime.backend.as_deref())));
    let wsl = services
        && sub.is_some_and(|sub| {
            !flag(sub, "no-wsl")
                && (flag(sub, "wsl") || runtime.and_then(|cfg| cfg.wsl).unwrap_or(false))
        });
    let timeout = sub
        .and_then(|sub| {
            sub.try_get_one::<u64>("timeout-seconds")
                .ok()
                .flatten()
                .copied()
        })
        .or_else(|| runtime.and_then(|cfg| cfg.timeout_seconds))
        .unwrap_or(120);
    if run
        && !services
        && !closed
        && sub.is_some_and(|sub| {
            flag(sub, "wsl")
                || sub
                    .try_get_one::<u64>("timeout-seconds")
                    .ok()
                    .flatten()
                    .is_some()
        })
    {
        fail("--wsl and --timeout-seconds require native host services (--services or runtime.services = true)");
    }
    let default_entry =
        if (matches.subcommand_name().is_some() && requested_backend != Some("rust")) || run {
            "main.mika"
        } else {
            "."
        };
    let input = project.input(explicit_input, default_entry);
    let package = compile && input.is_dir() && transpiler::source::is_mikasa_package(&input);
    let output = if package && explicit_output.is_none() && project.config.is_none() {
        input.join("dist")
    } else {
        project.output(explicit_output)
    };
    let configured_output = explicit_output.is_none()
        && project
            .config
            .as_ref()
            .is_some_and(|config| config.output_dir.is_some());
    let args = if run {
        program_args(sub.unwrap())
    } else {
        Vec::new()
    };
    let listen = sub.and_then(|m| m.try_get_one::<String>("listen").ok().flatten());
    let target = option(&matches, sub, "target").or_else(|| project.rust_target());
    let target_is_web = target.is_some_and(|t| matches!(t, "web" | "wasm-web" | "emscripten"));

    let is_artifact = input
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(mikasa_syntax::ext::is_artifact);

    if !input.is_file() && !input.is_dir() {
        fail(format!(
            "input does not exist: {} (pass FILE or set runtime.entry in properties.kson or project.entry in mikasa.toml)",
            input.display()
        ));
    }
    warn_deprecated_extension(&input);

    // A host addon is a separate product from a native executable. Route the
    // explicit target, or a no-main source with opt-in JavaScript declarations.
    // An explicitly requested backend and ordinary executable builds retain
    // their normal semantics.
    if matches.subcommand_name() == Some("build") {
        let build_args = sub.expect("build arguments");
        let explicit_target = option(&matches, sub, "target");
        let addon = explicit_target == Some("napi")
            || (requested_backend.is_none()
                && target.is_none()
                && input.is_file()
                && input
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(mikasa_syntax::ext::is_source)
                && transpiler::node_library::is_annotated_addon(&input)
                    .unwrap_or_else(|error| fail(error)));
        if addon {
            if requested_backend.is_some()
                || flag(build_args, "owned")
                || flag(build_args, "locked")
                || flag(build_args, "bundle")
                || flag(build_args, "web")
                || flag(build_args, "clean")
                || build_args.get_one::<u64>("max-bytes").is_some()
            {
                fail("Node-API build does not accept executable/backend flags; use mikasa js-lib for addon options");
            }
            let artifacts = transpiler::node_library::build(
                &input,
                None,
                &[],
                explicit_output
                    .map(|path| project.invocation_path(path))
                    .as_deref(),
                &project.output(None),
            )
            .unwrap_or_else(|error| fail(error));
            println!("Node-API addon: {}", artifacts.addon.display());
            println!("ES module: {}", artifacts.module.display());
            println!("TypeScript declarations: {}", artifacts.types.display());
            return;
        }
    }

    let input_file = input_string(&input);
    let ui = input.is_file() && transpiler::ui::is_mui_file_at(&input_file, &output.join("rust"));
    // Old dedicated routes keep their exact semantics. A native target is never
    // mistaken for a Rust target; an explicitly selected Rust target (including
    // legacy project settings) remains a Rust build.
    let native_target_name = |target: &str| {
        matches!(target, "linux" | "windows")
            || astra_vm::native_cli::BUILD_TARGETS.contains(&target)
    };
    let backend = requested_backend.unwrap_or_else(|| {
        if run && is_artifact {
            "vm"
        } else if ui
            || matches.subcommand_name().is_none()
            || option(&matches, sub, "target").is_some_and(|target| !native_target_name(target))
            || (option(&matches, sub, "target").is_none() && project.rust_target().is_some())
            || listen.is_some()
            || sub.is_some_and(|args| flag(args, "bundle") || flag(args, "web"))
            || env::var_os("CFORGE_TARGET").is_some()
        {
            "rust"
        } else {
            "native"
        }
    });
    if grant.is_some() && (backend != "native" || ui) {
        fail("--trust, --allow-ml-kem768, --guarded-http and --allow-http-origin apply to native Mikasa programs only");
    }
    let gui = sub.is_some_and(|sub| flag(sub, "gui"));
    let build_services = !run && sub.is_some_and(|sub| flag(sub, "services"));
    let dynamic_mode = {
        use astra_vm::native_cli::dynamic::Mode;
        if sub.is_some_and(|sub| flag(sub, "dynamic")) {
            Mode::Dynamic
        } else if sub.is_some_and(|sub| flag(sub, "strict"))
            || env::var_os("MIKASA_STRICT").is_some_and(|v| v == "1")
        {
            Mode::Strict
        } else {
            Mode::Auto
        }
    };
    if backend != "managed" && backend != "native" && gui {
        fail("--gui requires --backend native or --backend managed");
    }
    if ((backend != "native" && backend != "jit") || ui || grant.is_some())
        && (build_services
            || (gui && backend == "native")
            || sub.is_some_and(|sub| flag(sub, "dynamic")))
    {
        fail("--dynamic, build --services and native --gui apply to native Mikasa programs without grant flags");
    }
    if ui
        && option(&matches, sub, "target").is_some_and(|target| {
            astra_vm::native_cli::BUILD_TARGETS.contains(&target) && target.ends_with("arm64")
        })
    {
        fail("an arm64 object holds a plain program, not a MocidaUI document; call Mocida's views from it through extern \"C\"");
    }
    if backend != "rust" {
        if ui && !run && backend == "native" {
            let sub = sub.expect("backend option belongs to run/build");
            let limited = sub.try_get_one::<u64>("max-bytes").ok().flatten().is_some();
            if limited
                || ["locked", "bundle", "web", "owned"]
                    .iter()
                    .any(|name| flag(sub, name))
            {
                fail("a native MocidaUI app takes only a file and --output");
            }
            let to = explicit_output.map(|path| project.invocation_path(path));
            let built =
                transpiler::ui::native_app::build(&input, to.as_deref(), &project.output(None))
                    .unwrap_or_else(|error| fail(error));
            println!("compiled: {}", built.display());
            return;
        }
        if ui {
            fail("MocidaUI requires its dedicated host; use mikasa run --backend rust, or mikasa build");
        }
        let sub = sub.expect("backend option belongs to run/build");
        if !input.is_file() {
            fail("native and VM build/run expect one entry file; use --backend rust for Rust directory builds");
        }
        if listen.is_some() || flag(sub, "bundle") || flag(sub, "web") || flag(sub, "clean") {
            fail("--listen, --bundle, --web and --clean are Rust/UI build options");
        }
        let explicit_target = option(&matches, Some(sub), "target");
        let native_build_flags =
            flag(sub, "locked") || sub.try_get_one::<u64>("max-bytes").ok().flatten().is_some();
        if backend == "vm" {
            if explicit_target.is_some() || services || native_build_flags {
                fail("VM execution does not accept native targets or service flags");
            }
            if run {
                if explicit_output.is_some() {
                    fail("VM run does not create output; use mikasa build --backend vm");
                }
                if flag(sub, "owned") {
                    std::process::exit(run_owned(&input, args));
                }
                std::process::exit(run_vm("run", &input, None, args));
            }
            let output = backend_output(&project, &input, explicit_output, "ast");
            fs::create_dir_all(output.parent().unwrap_or(path::Path::new(".")))
                .unwrap_or_else(|error| fail(error));
            if flag(sub, "owned") {
                let built = astra_vm::loader::build_owned_artifact(&input, Some(&output))
                    .unwrap_or_else(|error| fail(error));
                println!("compiled checked sources: {}", built.display());
                return;
            }
            std::process::exit(run_vm("build", &input, Some(&output), Vec::new()));
        }
        if flag(sub, "owned") {
            fail("--owned requires --backend vm");
        }
        // The static compiler is tried first, as its programs carry no runtime, then
        // LLVM AOT. Flags only the native compiler knows go straight to it, and so
        // does a machine without the LLVM toolchain, with a warning each time.
        if requested_backend.is_none()
            && backend == "native"
            && explicit_target.is_none()
            && !(services || native_build_flags || gui || build_services || is_artifact)
            && grant.is_none()
            && project.rust_target().is_none()
            && selected_native_target(&project, None).is_none()
            && dynamic_mode == astra_vm::native_cli::dynamic::Mode::Auto
            && !(flag(sub, "compress") || flag(sub, "shared-runtime"))
            && env::var_os("MIKASA_LLVM").is_none_or(|v| v != "0")
        {
            if run {
                if let Some(status) = run_static(&input, &args) {
                    std::process::exit(status);
                }
            } else {
                let output = backend_output(
                    &project,
                    &input,
                    explicit_output,
                    env::consts::EXE_EXTENSION,
                );
                if static_native(&input, &output) {
                    println!("compiled: {}", output.display());
                    return;
                }
            }
            let built = if run {
                run_llvm(&input, &args).map(|status| std::process::exit(status))
            } else {
                let output = backend_output(
                    &project,
                    &input,
                    explicit_output,
                    env::consts::EXE_EXTENSION,
                );
                fs::create_dir_all(output.parent().unwrap_or(path::Path::new(".")))
                    .unwrap_or_else(|error| fail(error));
                build_llvm(&input, &output).map(|()| println!("compiled: {}", output.display()))
            };
            match built {
                Ok(()) => return,
                Err(why) => eprintln!("warning: building without LLVM: {why}"),
            }
        }
        if backend == "llvm" {
            if explicit_target.is_some() || services || native_build_flags || gui {
                fail("LLVM AOT does not accept --target, --gui, --locked, --max-bytes or service flags");
            }
            if run {
                if explicit_output.is_some() {
                    fail("run does not create output; use mikasa build --backend llvm");
                }
                std::process::exit(run_llvm(&input, &args).unwrap_or_else(|error| fail(error)));
            }
            let output = backend_output(
                &project,
                &input,
                explicit_output,
                env::consts::EXE_EXTENSION,
            );
            fs::create_dir_all(output.parent().unwrap_or(path::Path::new(".")))
                .unwrap_or_else(|error| fail(error));
            build_llvm(&input, &output).unwrap_or_else(|error| fail(error));
            println!("compiled: {}", output.display());
            return;
        }
        if backend == "managed" {
            if explicit_target.is_some() || services || native_build_flags {
                fail("managed AOT does not accept native targets, --locked, --max-bytes or service flags");
            }
            if run {
                if explicit_output.is_some() {
                    fail("managed run does not create output; use mikasa build --backend managed");
                }
                std::process::exit(run_managed(mikasa_managed::Mode::Run, &input, None, args));
            }
            let output = backend_output(&project, &input, explicit_output, "exe");
            fs::create_dir_all(output.parent().unwrap_or(path::Path::new(".")))
                .unwrap_or_else(|error| fail(error));
            let mode = if flag(sub, "gui") {
                mikasa_managed::Mode::BuildGui
            } else {
                mikasa_managed::Mode::Build
            };
            let status = run_managed(mode, &input, Some(&output), Vec::new());
            if status != 0 {
                std::process::exit(status);
            }
            println!("compiled: {}", output.display());
            return;
        }
        if backend == "jit" {
            if !run || explicit_target.is_some() || !args.is_empty() || native_build_flags {
                fail("JIT supports host run only, without native target or guest arguments");
            }
            #[cfg(feature = "jit")]
            {
                run_jit_or_native(&input, services, dynamic_mode);
                return;
            }
            #[cfg(not(feature = "jit"))]
            fail("JIT not enabled; build with --features jit");
        }
        let native_target = selected_native_target(&project, explicit_target);
        if is_artifact {
            fail("run native expects source, not VM bytecode; use --backend vm");
        }
        let mut services = services;
        let trusted = grant.is_some();
        match grant {
            Some(native_grants::Grant::Trust) => {
                if flag(sub, "locked") || wsl {
                    fail("--trust does not combine with --locked or --wsl");
                }
                let used = native_grants::prepare(&input, native_target)
                    .unwrap_or_else(|error| fail(error));
                // The same explicit trust covers loading what was prepared.
                services |= run
                    && used
                    && !flag(sub, "no-services")
                    && runtime.and_then(|cfg| cfg.services) != Some(false);
            }
            Some(grant) => {
                if flag(sub, "locked")
                    || flag(sub, "services")
                    || flag(sub, "no-services")
                    || sub
                        .try_get_one::<u64>("timeout-seconds")
                        .ok()
                        .flatten()
                        .is_some()
                {
                    fail("closed hosted profiles do not accept --locked, --services, --no-services or --timeout-seconds");
                }
                if run {
                    if explicit_output.is_some() || explicit_target.is_some() || !args.is_empty() {
                        fail("closed hosted profiles run without output, target or program arguments");
                    }
                    std::process::exit(
                        grant
                            .run(&input, flag(sub, "wsl"))
                            .unwrap_or_else(|error| fail(error)),
                    );
                }
                let output = explicit_output.map(|path| project.invocation_path(path));
                let built = grant
                    .build(
                        &input,
                        output.as_deref(),
                        native_target,
                        &project.output(None),
                        sub.get_one::<u64>("max-bytes").copied(),
                    )
                    .unwrap_or_else(|error| fail(error));
                println!("compiled: {}", built.display());
                return;
            }
            None => {}
        }
        if run {
            if explicit_output.is_some() {
                fail("native run uses a temporary executable; use mikasa build -o EXECUTABLE");
            }
            if services {
                if !args.is_empty() || explicit_target.is_some() {
                    fail("native services do not currently accept program arguments or target; use --wsl explicitly");
                }
                project.enter_root().unwrap_or_else(|error| fail(error));
                let code = if wsl
                    || trusted
                    || dynamic_mode == astra_vm::native_cli::dynamic::Mode::Strict
                {
                    astra_vm::hosted_native_services::run(&input, wsl, timeout).map(i32::from)
                } else {
                    astra_vm::native_cli::dynamic::run(
                        &input,
                        None,
                        path::Path::new("."),
                        &args,
                        true,
                        timeout,
                        astra_vm::native_cli::dynamic::Options {
                            mode: dynamic_mode,
                            services: true,
                            gui: false,
                        },
                    )
                }
                .unwrap_or_else(|error| fail(error));
                std::process::exit(code);
            }
            let cwd = project.root().unwrap_or(&project.cwd);
            let local =
                !flag(sub, "no-services") && runtime.and_then(|cfg| cfg.services) != Some(false);
            let code = if trusted || dynamic_mode == astra_vm::native_cli::dynamic::Mode::Strict {
                astra_vm::native_cli::run_source_with_libraries(
                    &input,
                    native_target,
                    None,
                    cwd,
                    &args,
                    local,
                )
            } else {
                astra_vm::native_cli::dynamic::run(
                    &input,
                    native_target,
                    cwd,
                    &args,
                    local,
                    0,
                    astra_vm::native_cli::dynamic::Options {
                        mode: dynamic_mode,
                        services: false,
                        gui: false,
                    },
                )
            }
            .unwrap_or_else(|error| {
                fail(format!(
                    "{error}; explicit alternatives: --backend vm or --backend rust"
                ))
            });
            std::process::exit(code);
        }
        let extension = match native_target {
            Some("windows" | "windows-x86_64") => "exe",
            Some("linux" | "linux-x86_64") => "native",
            None if cfg!(windows) => "exe",
            None => "native",
            Some(other) if astra_vm::native_cli::BUILD_TARGETS.contains(&other) => "o",
            Some(other) => fail(format!("unsupported native target: {other}")),
        };
        let output = backend_output(&project, &input, explicit_output, extension);
        let lockfile = sub
            .get_one::<path::PathBuf>("lockfile")
            .map(|file| project.invocation_path(file));
        let lock = sub
            .get_flag("locked")
            .then_some(astra_vm::native_cli::SourceLockOptions {
                root: project.root(),
                path: lockfile.as_deref(),
            });
        let configured_dir = project.output(None);
        let limit = sub.get_one::<u64>("max-bytes").copied();
        let chosen = explicit_output.map(|_| output.as_path());
        let own =
            build_services || gui || dynamic_mode == astra_vm::native_cli::dynamic::Mode::Dynamic;
        if own && lock.is_some() {
            fail("--locked does not combine with --dynamic, --services or --gui");
        }
        let built = if own
            || (lock.is_none()
                && !trusted
                && dynamic_mode == astra_vm::native_cli::dynamic::Mode::Auto)
        {
            let shared = sub.get_flag("shared-runtime");
            let compress = sub.get_flag("compress");
            if compress {
                astra_vm::interp::compiled::compress();
            }
            if shared {
                astra_vm::interp::compiled::share_runtime();
            }
            let root = project.root().unwrap_or(&project.cwd).to_path_buf();
            let extra: Vec<path::PathBuf> = ["mikasa.toml", "properties.kson", "mikasa.lock"]
                .iter()
                .map(|name| root.join(name))
                .collect();
            let options = format!(
                "{}|{}|{native_target:?}|{limit:?}|{}{build_services}{gui}{shared}{compress}",
                input.display(),
                output.display(),
                match dynamic_mode {
                    astra_vm::native_cli::dynamic::Mode::Dynamic => 'd',
                    astra_vm::native_cli::dynamic::Mode::Strict => 's',
                    astra_vm::native_cli::dynamic::Mode::Auto => 'a',
                },
            );
            fs::create_dir_all(output.parent().unwrap_or(path::Path::new(".")))
                .unwrap_or_else(|error| fail(error));
            astra_vm::build_cache::build(
                &root.join(".mikasa/build-cache"),
                &options,
                &extra,
                &output,
                || {
                    astra_vm::native_cli::dynamic::build(
                        &input,
                        chosen,
                        native_target,
                        Some(&configured_dir),
                        limit,
                        astra_vm::native_cli::dynamic::Options {
                            mode: dynamic_mode,
                            services: build_services,
                            gui,
                        },
                    )
                },
            )
            .and_then(|(built, reused)| {
                if reused {
                    println!("unchanged: reused the previous build");
                }
                if shared {
                    let (name, bytes) = astra_vm::interp::compiled::shared_runtime()?;
                    let runtime = built.with_file_name(name);
                    // The name carries the contents, so an existing file is the same one.
                    if !runtime.is_file() {
                        fs::write(&runtime, bytes)
                            .map_err(|e| format!("{}: {e}", runtime.display()))?;
                    }
                }
                Ok(built)
            })
        } else {
            astra_vm::native_cli::build_with_size_limit(
                &input,
                chosen,
                native_target,
                Some(&configured_dir),
                lock,
                limit,
            )
        }
        .unwrap_or_else(|error| {
            fail(format!(
                "{error}; explicit alternatives: --backend vm or --backend rust"
            ))
        });
        println!("compiled: {}", built.display());
        return;
    }
    if sub.is_some_and(|sub| flag(sub, "owned")) {
        fail("--owned requires --backend vm");
    }
    if sub.is_some_and(|sub| {
        services
            || build_services
            || flag(sub, "locked")
            || sub.try_get_one::<u64>("max-bytes").ok().flatten().is_some()
    }) {
        fail("native service and native-lock options require --backend native");
    }
    let cargo_available = is_command_available("cargo");
    let targeted_build = target.is_some() || env::var_os("CFORGE_TARGET").is_some();
    if !cargo_available && (targeted_build || listen.is_some()) {
        fail("the requested Rust target or UI server requires Cargo");
    }
    require_rust(cargo_available);
    let target_triple = target
        .filter(|_| !target_is_web)
        .map(transpiler::build::resolve_target);
    if run && !args.is_empty() && targeted_build {
        fail("target builds do not run the program; remove the Rust target to pass program arguments");
    }

    // Never create or clean an output directory until inputs and tools have
    // been validated. Explicit relative arguments still refer to invocation cwd.
    prepare_output(
        &project,
        &input,
        &output,
        configured_output,
        matches.get_flag("clean") || sub.is_some_and(|m| flag(m, "clean")),
    );
    project.enter_root().unwrap_or_else(|error| fail(error));
    setup_transpiler();
    let verbose = matches.get_flag("verbose") || sub.is_some_and(|m| flag(m, "verbose"));
    env::set_var("CFORGE_VERBOSE", if verbose { "1" } else { "0" });
    transpiler::diagnostics::verbose::print_toolchain();

    let profile = sub
        .and_then(profile)
        .or_else(|| profile(&matches))
        .or_else(|| project.config.as_ref().and_then(|config| config.release));
    let is_release = profile.unwrap_or_else(|| env::var("CFORGE_RELEASE").as_deref() == Ok("1"));
    if let Some(release) = profile {
        env::set_var("CFORGE_RELEASE", if release { "1" } else { "0" });
    }
    if let Some(triple) = target_triple {
        env::set_var("CFORGE_TARGET", triple);
    }

    let output_dir = Some(input_string(&output));
    let single = input.is_file();
    let input_dir = (!single).then(|| input_file.clone());
    let embed_bundle = matches.get_flag("bundle") || sub.is_some_and(|m| flag(m, "bundle"));
    let want_web = matches.get_flag("web") || sub.is_some_and(|m| flag(m, "web"));
    let ui = single && transpiler::ui::is_mui_file_at(&input_file, &output.join("rust"));

    if compile && ui {
        let do_web = want_web || target_is_web;
        let do_native = !target_is_web && (!want_web || is_release || embed_bundle);
        let mut code = 0;
        if do_web {
            code = transpiler::ui::build_web(&input_file, output_dir.as_deref(), is_release);
        }
        if code == 0 && do_native {
            code = transpiler::ui::compile(
                &input_file,
                output_dir.as_deref(),
                is_release,
                embed_bundle,
            );
        }
        println!();
        std::process::exit(code);
    }
    if run && ui {
        if !args.is_empty() {
            fail("MocidaUI preview does not accept program arguments");
        }
        let code = match listen {
            Some(port) => transpiler::ui::run_listen(
                &input_file,
                port.parse::<u16>()
                    .unwrap_or_else(|_| fail("--listen needs a port from 0 to 65535")),
            ),
            None => transpiler::ui::run(&input_file),
        };
        println!();
        std::process::exit(code);
    }
    if listen.is_some() {
        fail("--listen requires a MocidaUI input");
    }

    if package {
        transpiler::build::configuration::set_build_root(&output.join("rust"));
        match transpiler::source::transpile_crs_project_to(&input, &output) {
            Ok(dir) => transpiler::diagnostics::pretty::ok(&format!(
                "Transpiled Mikasa project → {}",
                dir.display()
            )),
            Err(e) => fail(e),
        }
    } else {
        let mut files = Vec::new();
        if single {
            files.push(input_file);
        } else {
            collect_directory_input(&input, &output, &mut files);
        }
        let dependencies = transpiler::source::compile(files, input_dir, output_dir);
        transpiler::block_on(transpiler::build::generate_toml(dependencies, &output));
    }
    if run {
        std::process::exit(transpiler::build::run_with_args(&output, &args));
    }
    if let Some(triple) = target_triple {
        if transpiler::build::build_for_target(triple, is_release, &output).is_none() {
            std::process::exit(1);
        }
    } else if std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        transpiler::diagnostics::pretty::field("Generated Rust", output.join("rust").display());
    }
    println!();
}

/// `--backend jit`: programs outside the JIT's typed subset are compiled to
/// native code by the engine `mikasa run` uses, and the switch is announced.
#[cfg(feature = "jit")]
fn run_jit_or_native(
    input: &std::path::Path,
    services: bool,
    mode: astra_vm::native_cli::dynamic::Mode,
) {
    use astra_vm::native_cli::dynamic::Mode;
    // Host services and `--dynamic` belong to the native compiler.
    let native_only = services || mode == Mode::Dynamic;
    let mut error = String::new();
    if !native_only {
        error = match astra_vm::jit::run(input, 1, 5_000_000_000, false) {
            Ok(()) => return,
            Err(error) => error,
        };
        let Some(reason) = error.strip_prefix(astra_vm::jit::UNSUPPORTED) else {
            fail(error);
        };
        eprintln!("note: compiling natively instead of with the JIT ({reason})");
    }
    let code = astra_vm::native_cli::dynamic::run(
        input,
        None,
        std::path::Path::new("."),
        &[],
        true,
        0,
        astra_vm::native_cli::dynamic::Options {
            mode,
            services,
            gui: false,
        },
    )
    .unwrap_or_else(|native| {
        fail(if error.is_empty() {
            native
        } else {
            error.clone()
        })
    });
    std::process::exit(code);
}
