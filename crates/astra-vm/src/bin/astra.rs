//! Astra CLI: tree-walking interpreter for Mikasa.
//!
//! * `astra run <file>` â€” runs instantly (node/python style): interprets a
//!   `.crs` directly (no compilation step), merges local `.crs` imports,
//!   or executes a `.loy`. Imported Rust (`.rs`) runs via embedded wasm
//!   (compiled once + cached); non-exported `.rs` falls back to `cforge`.
//! * `astra build <file.crs>` â€” compiles to a portable `.loy` artifact
//!   (serialized AST + any imported `.rs` compiled to embedded wasm, so the
//!   artifact runs on any `astra` without rustc).

use std::cell::RefCell;
use std::io::IsTerminal as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::rc::Rc;
use std::time::Duration;

use astra_vm::interp::Interpreter;
use astra_vm::project_config::{discover, ProjectConfig};
use astra_vm::test_services::TestServices;
use astra_vm::{loader, native_cli, terminal};
use clap::{
    builder::styling::{AnsiColor, Effects, Styles},
    Args, ColorChoice, CommandFactory, Parser, Subcommand,
};
mod astra_tools;
#[path = "astra_commands/fs_tools.rs"]
mod fs_tools;
#[path = "astra_commands/property.rs"]
mod property;

#[derive(Parser)]
#[command(
    name = "astra",
    version,
    about = "Run, verify, and compile Mikasa programs",
    styles = cli_styles(),
    after_help = "Examples:
  astra run main.mika                  Run source in the VM
  astra check --owned main.mika        Verify ownership without running
  astra build --owned main.mika        Package checked sources into main.ast
  astra native main.mika               Build a standalone executable
  astra jq '.name' input.json           Query JSON without an external jq"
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
    /// Exhaustively test a pure integer predicate using a real host-native executable.
    Property(property::Property),
    /// Find regular files by literal name in a directory tree.
    #[command(display_order = 9)]
    Fd(fs_tools::Fd),
    /// Measure the size of regular files in a directory tree.
    #[command(display_order = 10)]
    Du(fs_tools::Du),
    /// Select values from JSON files or stdin without an external jq.
    #[command(display_order = 11)]
    Jq(astra_tools::Jq),
    /// Run Mikasa source or a portable Astra artifact.
    ///
    /// Extra args after the file are forwarded to the program (`import { args } from mika`).
    /// Use 'astra run -- ARGS' to pass arguments when omitting FILE.
    #[command(
        display_order = 0,
        after_help = "Examples:
  astra run main.mika -- arg1 arg2
  astra run --owned main.ast"
    )]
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
    /// Compile genuine native PE/ELF from checked source and launch its host service companion.
    NativeServices {
        /// The explicit .mika source. This command grants the program host service access.
        file: PathBuf,
        /// Execute generated Linux ELF in Ubuntu WSL on Windows x64.
        #[arg(long)]
        wsl: bool,
        /// Maximum child execution time in seconds.
        #[arg(long, default_value_t = 120, value_parser = clap::value_parser!(u64).range(1..=3600))]
        timeout_seconds: u64,
    },
    /// Execute checked JSON on Windows PE or Linux ELF with a typed broker.
    NativeHostedJson {
        /// Explicit .mika source with named imports from hosted_json.
        file: PathBuf,
        /// On Windows x64, explicitly run the generated ELF in Ubuntu WSL.
        #[arg(long)]
        wsl: bool,
        /// Report the machine-code route and number of broker calls on stderr.
        #[arg(long)]
        trace: bool,
    },
    /// Run explicit .mika source without legacy host network or process calls.
    #[command(display_order = 12)]
    RunGuarded {
        /// Explicit HTTP origin granted by the host (default: no network).
        #[arg(long)]
        allow_http_origin: Option<String>,
        /// Pin a named HTTPS origin to this IP; the VM does not resolve DNS.
        #[arg(long, requires = "allow_http_origin")]
        http_connect_ip: Option<std::net::IpAddr>,
        /// Explicit Mikasa .mika source; artifacts and external UI are rejected.
        file: PathBuf,
    },
    /// Compile and execute checked scalar Mikasa in process with Cranelift.
    #[command(display_order = 4)]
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
    /// Run a closed ML-KEM-768 source profile as brokered Windows PE or Linux ELF.
    NativeHostedPqc {
        /// Authorize the fixed AWS-LC provider for this invocation.
        #[arg(long)]
        allow_ml_kem768: bool,
        /// On Windows x64, explicitly launch the Linux ELF via Ubuntu WSL.
        #[arg(long)]
        wsl: bool,
        /// Report the executed target and protocol after a successful run.
        #[arg(long)]
        trace: bool,
        /// Explicit plain .mika source; no prebuilt programs are accepted.
        file: PathBuf,
    },
    /// Compile a closed ML-KEM-768 source profile with the Cranelift JIT.
    JitPqc {
        /// Authorize the fixed AWS-LC provider for this invocation.
        #[arg(long)]
        allow_ml_kem768: bool,
        /// Native JIT fuel for this single bounded invocation.
        #[arg(long, default_value_t = 10_000, value_parser = clap::value_parser!(u64).range(1..=1_000_000))]
        fuel: u64,
        /// Explicit .mika source; this command does not load projects or artifacts.
        file: PathBuf,
    },
    /// Recheck native Mikasa on source changes, reusing verified contracts.
    #[command(display_order = 5)]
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
    /// Execute a checked native PE/ELF file profile with one read grant.
    NativeHostedFile {
        /// Explicit .mika source with named imports from hosted_file.
        file: PathBuf,
        /// Exactly one regular file read on the launcher host, not by the guest.
        #[arg(long)]
        allow_read: PathBuf,
        /// Explicitly run the Linux ELF in Ubuntu WSL on Windows x64.
        #[arg(long)]
        wsl: bool,
        /// Report the machine-code route on stderr, without paths or contents.
        #[arg(long)]
        trace: bool,
    },
    /// List one explicitly granted directory from a checked native PE/ELF profile.
    NativeHostedList {
        /// Explicit .mika source using hosted_file::list_names_limit.
        file: PathBuf,
        /// Absolute directory on the launcher host; the guest receives no path.
        #[arg(long)]
        allow_list: PathBuf,
        #[arg(long)]
        wsl: bool,
        #[arg(long)]
        trace: bool,
    },
    /// Replace exactly one explicitly granted file from a checked native PE/ELF profile.
    NativeHostedWrite {
        /// Explicit .mika source using hosted_file::write_text_atomic.
        file: PathBuf,
        /// Absolute file on the launcher host; the guest receives no path.
        #[arg(long)]
        allow_write: PathBuf,
        #[arg(long)]
        wsl: bool,
        #[arg(long)]
        trace: bool,
    },
    /// Execute the closed hosted file profile as Cranelift machine code (optional JIT).
    JitHostedFile {
        /// Explicit .mika source with named imports from hosted_file.
        file: PathBuf,
        /// Exactly one regular file read on the host, not by the native guest.
        #[arg(long)]
        allow_read: PathBuf,
        /// Report the execution route on stderr without paths or contents.
        #[arg(long)]
        trace: bool,
    },
    /// Parse, edit and serialize a bounded CSV table in a native PE or ELF.
    NativeHostedCsv {
        /// Explicit .mika source importing csv_text tables or legacy hosted_csv cells.
        file: PathBuf,
        /// Explicitly run the Linux ELF in Ubuntu WSL on Windows x64.
        #[arg(long)]
        wsl: bool,
        /// Report the machine-code route on stderr, without text.
        #[arg(long)]
        trace: bool,
    },
    /// Run named `test` blocks, or a program with virtual files and a deterministic clock.
    #[command(display_order = 6)]
    Test {
        /// Source or .ast artifact (defaults to the configured entry or main.mika).
        file: Option<PathBuf>,
        /// Only run tests whose name contains this text.
        filter: Option<String>,
        /// List test names without running them.
        #[arg(long)]
        list: bool,
        /// Number of seeds for a property test.
        #[arg(long, default_value_t = 16)]
        cases: usize,
        /// Initial Unix epoch in milliseconds.
        #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
        time_ms: i64,
        /// Import a host fixture as a virtual file: VIRTUAL_PATH=HOST_SOURCE.
        #[arg(long = "file", value_name = "VIRTUAL_PATH=HOST_SOURCE")]
        fixtures: Vec<String>,
    },
    /// Build a portable .ast package or a native executable.
    #[command(
        display_order = 1,
        after_help = "Examples:
  astra build main.mika -o main.ast
  astra build --owned main.mika
  astra build --native main.mika --target linux-x86_64"
    )]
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
        /// Refuse to write a native executable larger than this many bytes.
        #[arg(long, requires = "native", value_name = "BYTES", value_parser = clap::value_parser!(u64).range(1..))]
        max_bytes: Option<u64>,
        #[command(flatten)]
        lock: LockedBuild,
    },
    /// Build a standalone executable. Short for 'astra build --native'.
    #[command(display_order = 3)]
    Native {
        /// Source file (defaults to the configured entry or main.mika).
        file: Option<PathBuf>,
        /// Output executable path.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Native target (defaults to configuration or host).
        #[arg(long, value_parser = clap::builder::PossibleValuesParser::new(native_cli::TARGETS))]
        target: Option<String>,
        /// Refuse to write a native executable larger than this many bytes.
        #[arg(long, value_name = "BYTES", value_parser = clap::value_parser!(u64).range(1..))]
        max_bytes: Option<u64>,
        #[command(flatten)]
        lock: LockedBuild,
    },
    /// Record exact project-local inputs for a direct native build.
    #[command(display_order = 7)]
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
    #[command(display_order = 8)]
    Targets,
    /// Check source with Mikasa, or use --owned or --native to check an Astra subset.
    #[command(
        display_order = 2,
        after_help = "Examples:
  astra check --owned main.ast
  astra check --native main.mika
  astra check --no-miri main.mika"
    )]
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
            terminal::error("astra", error);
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

fn cli_styles() -> Styles {
    let heading = AnsiColor::BrightCyan.on_default().effects(Effects::BOLD);
    Styles::styled()
        .header(heading)
        .usage(heading)
        .literal(AnsiColor::Green.on_default())
        .placeholder(AnsiColor::Cyan.on_default())
        .error(AnsiColor::BrightRed.on_default().effects(Effects::BOLD))
        .valid(AnsiColor::Green.on_default())
        .invalid(AnsiColor::Red.on_default())
}

fn cli_exit(error: clap::Error) -> ! {
    let tty = if error.use_stderr() {
        std::io::stderr().is_terminal()
    } else {
        std::io::stdout().is_terminal()
    };
    // Clap transports styling through anstream. Pick exactly one stream and
    // explicitly disable color even for an empty NO_COLOR or a forced-color env.
    let choice = if terminal::stream_styles_allowed(tty) {
        ColorChoice::Always
    } else {
        ColorChoice::Never
    };
    error.with_cmd(&Cli::command().color(choice)).exit()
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
                    cli_exit(clap::Error::raw(
                        clap::error::ErrorKind::InvalidUtf8,
                        "Mikasa program arguments must be valid UTF-8",
                    ))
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
        match Cli::try_parse_from(
            executable
                .into_iter()
                .chain(command)
                .chain(first)
                .chain(raw),
        ) {
            Ok(cli) => cli,
            Err(error) => cli_exit(error),
        }
    }
}

fn main() -> ExitCode {
    match parse_cli().cmd {
        Cmd::Property(args) => args.run(),
        Cmd::Fd(args) => args.run(),
        Cmd::Du(args) => args.run(),
        Cmd::Jq(args) => args.run(),
        Cmd::NativeServices {
            file,
            wsl,
            timeout_seconds,
        } => match astra_vm::hosted_native_services::run(&file, wsl, timeout_seconds) {
            Ok(code) => ExitCode::from(code),
            Err(error) => {
                terminal::error("astra native-services", error);
                ExitCode::FAILURE
            }
        },
        Cmd::NativeHostedJson { file, wsl, trace } => {
            match astra_vm::hosted_json::run(&file, wsl, trace) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    terminal::error("astra native-hosted-json", error);
                    ExitCode::FAILURE
                }
            }
        }
        Cmd::Run { file, args, owned } => with_entry(file, |file| {
            astra_vm::script_args::set(args);
            run(file, None, owned, None)
        }),
        Cmd::RunGuarded {
            file,
            allow_http_origin,
            http_connect_ip,
        } => {
            if file.extension().and_then(|ext| ext.to_str()) != Some("mika") {
                terminal::error("astra run-guarded", "an explicit .mika source is required");
                return ExitCode::FAILURE;
            }
            let grant = match allow_http_origin
                .map(|origin| astra_vm::guarded_http::HttpGrant::new(&origin, http_connect_ip))
                .transpose()
            {
                Ok(grant) => grant,
                Err(code) => {
                    terminal::error("astra run-guarded", code);
                    return ExitCode::FAILURE;
                }
            };
            astra_vm::script_args::set(Vec::new());
            run(&file, None, false, Some(grant))
        }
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
                    terminal::error("astra jit", error);
                    ExitCode::FAILURE
                }
            }
        }),
        #[cfg(not(feature = "jit"))]
        Cmd::Jit { .. } => {
            terminal::error("astra jit", "this binary was built without JIT support; rebuild with cargo build --release -p astra-vm --features jit");
            ExitCode::FAILURE
        }
        Cmd::NativeHostedPqc {
            file,
            wsl,
            trace,
            allow_ml_kem768,
        } => match astra_vm::hosted_pqc::run(&file, allow_ml_kem768, wsl, trace) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                terminal::error("astra native-hosted-pqc", error);
                ExitCode::FAILURE
            }
        },
        #[cfg(feature = "jit")]
        Cmd::JitPqc {
            file,
            allow_ml_kem768,
            fuel,
        } => match astra_vm::pqc_jit::run(&file, allow_ml_kem768, fuel) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                terminal::error("astra jit-pqc", error);
                ExitCode::FAILURE
            }
        },
        #[cfg(not(feature = "jit"))]
        Cmd::JitPqc { .. } => {
            terminal::error("astra jit-pqc", "this binary was built without JIT support");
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
        Cmd::NativeHostedFile {
            file,
            allow_read,
            wsl,
            trace,
        } => match astra_vm::hosted_file::run(&file, &allow_read, wsl, trace) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                terminal::error("astra native-hosted-file", error);
                ExitCode::FAILURE
            }
        },
        Cmd::NativeHostedList {
            file,
            allow_list,
            wsl,
            trace,
        } => match astra_vm::hosted_file::run_list(&file, &allow_list, wsl, trace) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                terminal::error("astra native-hosted-list", error);
                ExitCode::FAILURE
            }
        },
        Cmd::NativeHostedWrite {
            file,
            allow_write,
            wsl,
            trace,
        } => match astra_vm::hosted_file::run_write(&file, &allow_write, wsl, trace) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                terminal::error("astra native-hosted-write", error);
                ExitCode::FAILURE
            }
        },
        #[cfg(feature = "jit")]
        Cmd::JitHostedFile {
            file,
            allow_read,
            trace,
        } => match astra_vm::hosted_file::jit::run(&file, &allow_read, trace) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                terminal::error("astra jit-hosted-file", error);
                ExitCode::FAILURE
            }
        },
        #[cfg(not(feature = "jit"))]
        Cmd::JitHostedFile { .. } => {
            terminal::error(
                "astra jit-hosted-file",
                "this binary was built without JIT support",
            );
            ExitCode::FAILURE
        }
        Cmd::NativeHostedCsv { file, wsl, trace } => {
            match astra_vm::hosted_file::run_csv(&file, wsl, trace) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    terminal::error("astra native-hosted-csv", error);
                    ExitCode::FAILURE
                }
            }
        }
        Cmd::Test {
            file,
            filter,
            list,
            cases,
            time_ms,
            fixtures,
        } => with_entry(file, |file| {
            let named = std::fs::read_to_string(file)
                .ok()
                .map(|source| {
                    mikasa_syntax::program::parse_program(&source)
                        .items
                        .iter()
                        .any(|item| matches!(item, mikasa_syntax::program::Item::Test { .. }))
                })
                .unwrap_or(false);
            if named {
                return match astra_vm::named_tests::run_file(
                    file,
                    astra_vm::named_tests::TestOptions {
                        list,
                        filter: filter.as_deref(),
                        cases,
                    },
                ) {
                    Ok(report) => {
                        print!("{report}");
                        ExitCode::SUCCESS
                    }
                    Err(report) => {
                        eprint!("{report}");
                        ExitCode::FAILURE
                    }
                };
            }
            match test_services(time_ms, &fixtures) {
                Ok(services) => {
                    astra_vm::script_args::set(Vec::new());
                    run(file, Some(services), false, None)
                }
                Err(error) => {
                    terminal::error("astra test", error);
                    ExitCode::FAILURE
                }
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
                            terminal::success(format_args!(
                                "compiled checked sources: {}",
                                path.display()
                            ));
                            ExitCode::SUCCESS
                        }
                        Err(error) => {
                            terminal::error("astra build --owned", error);
                            ExitCode::FAILURE
                        }
                    }
                }
                Ok(output) => build(&p.file, output.as_deref()),
                Err(error) => {
                    terminal::error("astra build", error);
                    ExitCode::FAILURE
                }
            }
        }),
        Cmd::Build {
            file,
            output,
            native: true,
            target,
            max_bytes,
            lock,
            ..
        }
        | Cmd::Native {
            file,
            output,
            target,
            max_bytes,
            lock,
        } => with_project(file, |p| {
            report_native(
                native_cli::build_with_size_limit(
                    &p.file,
                    output.as_deref(),
                    p.native_target(target.as_deref()),
                    p.config
                        .as_ref()
                        .and_then(|config| config.output_dir.as_deref()),
                    lock.options(&p),
                    max_bytes,
                )
                .map(|out| terminal::success(format_args!("compiled: {}", out.display()))),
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
                .map(|out| terminal::success(format_args!("locked: {}", out.display()))),
            )
        }),
        Cmd::Check {
            file, owned: true, ..
        } => with_entry(file, |file| match loader::check_owned_input(file) {
            Ok(()) => {
                terminal::success(format_args!("checked ownership: {}", file.display()));
                ExitCode::SUCCESS
            }
            Err(error) => {
                terminal::error("astra check --owned", error);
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
            let result = native_cli::check_with_lock(
                &p.file,
                p.native_target(target.as_deref()),
                lock.options(&p),
            );
            if result.is_ok() {
                terminal::interactive_success(format_args!("checked native: {}", p.file.display()));
            }
            report_native(result)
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
    terminal::success("Native executable targets (use --target NAME):");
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
            terminal::error("astra native", err);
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
    terminal::error(
        "astra",
        format_args!(
            "could not find `mikasa` to check. Install mikasa and run: mikasa check {}",
            file.display()
        ),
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

fn run(
    file: &Path,
    services: Option<TestServices>,
    owned: bool,
    guarded_grant: Option<Option<astra_vm::guarded_http::HttpGrant>>,
) -> ExitCode {
    let testing = services.is_some();
    let guarded = guarded_grant.is_some();
    // `.crs` and `.loy` still run; tell the user the recommended names once.
    if let Some(ext) = file.extension().and_then(|e| e.to_str()) {
        if let Some(note) = astra_vm::source_ext::legacy_note(ext) {
            terminal::note(note);
        }
    }
    // The loader filters config branches before either choosing the GUI host
    // or resolving imports. Binary artifacts retain their build-time choices.
    let resolved = match if owned {
        loader::resolve_owned_input(file).map(loader::RunInput::Program)
    } else if guarded {
        loader::resolve_guarded_source(file)
    } else {
        loader::resolve_run_input(file)
    } {
        Ok(loader::RunInput::Program(program)) => program,
        Ok(loader::RunInput::MocidaUi) if !testing && !guarded => return run_mui(file),
        Ok(loader::RunInput::MocidaUi) if guarded => {
            terminal::error(
                "astra run-guarded",
                "the external MocidaUI host is not supported",
            );
            return ExitCode::FAILURE;
        }
        Ok(loader::RunInput::MocidaUi) => {
            terminal::error("astra test", "the external MocidaUI host is not supported");
            return ExitCode::FAILURE;
        }
        Err(e) => {
            terminal::error("astra", e);
            return ExitCode::FAILURE;
        }
    };
    if resolved.program.source.contains("from cstd") {
        if let Some(warning) = astra_vm::source_ext::stdlib_deprecation("cstd") {
            terminal::warning(warning);
        }
    }

    if (testing || guarded)
        && (!resolved.rs_imports.is_empty() || !resolved.wasm_modules.is_empty())
    {
        terminal::error(
            if guarded {
                "astra run-guarded"
            } else {
                "astra test"
            },
            "Rust, Cargo, and embedded Wasm imports are not supported",
        );
        return ExitCode::FAILURE;
    }
    let mut interp = Interpreter::new();
    if let Some(grant) = guarded_grant {
        interp.set_guarded_http(grant);
    }
    if let Some(services) = services {
        interp.set_test_services(services);
    }

    // A sibling `<file>.breakpoints` (one 1-based line per row) pauses the
    // run on those lines and prints each stop. This is the line-level
    // breakpoint the interpreter grew; the editor drives the same API.
    let bp_file = file.with_extension("breakpoints");
    let breakpoint_text = if testing || guarded {
        None
    } else {
        std::fs::read_to_string(&bp_file).ok()
    };
    if let Some(text) = breakpoint_text {
        let lines: Vec<usize> = text.lines().filter_map(|l| l.trim().parse().ok()).collect();
        if !lines.is_empty() {
            interp.set_breakpoints(lines);
            interp.on_break(std::rc::Rc::new(|info| {
                terminal::detail(format_args!(
                    "breakpoint: line {}: {}",
                    info.line, info.text
                ));
                astra_vm::interp::BreakAction::Continue
            }));
        }
    }

    // Wasm already embedded in a `.loy` â€” no rustc needed.
    for m in &resolved.wasm_modules {
        if let Err(e) = interp.register_wasm_bytes(&m.names, &m.bytes) {
            terminal::error("astra", format_args!("embedded wasm failed to load: {e}"));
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
                terminal::error(
                    "astra",
                    format_args!("could not run {} via wasm: {e}", imp.path().display()),
                );
                return if allow_fallback {
                    delegate_to_cforge(file)
                } else {
                    ExitCode::FAILURE
                };
            }
        };
        if let Some(missing) = imp.names.iter().find(|n| !rt.exports(n)) {
            terminal::error(
                "astra",
                format_args!("`{missing}` from {} isn't exported", imp.path().display()),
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
            let text = source.lines().nth(line - 1);
            if std::io::stderr().is_terminal() {
                terminal::error("runtime error", &e.message);
                if let Some(text) = text {
                    terminal::detail(format_args!("  --> {}:{line}", file.display()));
                    terminal::detail(format_args!("  {line} | {}", text.trim()));
                } else {
                    terminal::detail(format_args!("  --> {}", file.display()));
                }
                if !e.frames.is_empty() {
                    terminal::detail("  Call stack:");
                }
            } else {
                // Preserve the old plain diagnostic for redirected consumers.
                terminal::error(
                    "astra",
                    format_args!("{}:{line}: runtime error: {}", file.display(), e.message),
                );
                if let Some(text) = text {
                    terminal::detail(format_args!("  {}", text.trim()));
                }
            }
            for frame in &e.frames {
                terminal::detail(format_args!("  in {frame}"));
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
        // also enters GUI â€” prefer explicit `gui` when the binary looks like the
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

    terminal::error(
        "astra",
        format_args!(
            "`{}` is a MocidaUI document (has `view` / `App()`).\n\
         Build the GUI host (astra-gui, needs mocida) and run:\n\
           ASTRA_MUI_PATH={} ASTRA_GUI_BIN=/path/to/astra-gui astra run {}\n\
         Or: ASTRA_MUI_PATH={} /path/to/astra-gui gui",
            file.display(),
            abs.display(),
            file.display(),
            abs.display()
        ),
    );
    ExitCode::FAILURE
}

fn build(file: &Path, output: Option<&Path>) -> ExitCode {
    let resolved = match loader::resolve_runnable_wasm(file) {
        Ok(x) => x,
        Err(e) => {
            terminal::error("astra", e);
            return ExitCode::FAILURE;
        }
    };

    if let Err(error) = astra_vm::bytecode::check_portable_imports(&resolved.program.items) {
        terminal::error("astra build", error);
        return ExitCode::FAILURE;
    }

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
                terminal::error(
                    "astra build",
                    format_args!("could not compile {} to wasm: {e}", imp.path().display()),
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
                terminal::success(format_args!("compiled: {}", out.display()));
            } else {
                terminal::success(format_args!(
                    "compiled: {} ({} embedded wasm module(s))",
                    out.display(),
                    modules.len()
                ));
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            terminal::error(
                "astra",
                format_args!("could not write {}: {e}", out.display()),
            );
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
    terminal::error(
        "astra",
        format_args!(
            "could not find `mikasa` to compile the Rust. \
             Install mikasa and run: mikasa run {}",
            file.display(),
        ),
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
