//! Native command-line tools shared by Mikasa and Astra. No shell or VM is
//! invoked: the host binary runs these implementations directly.
#[path = "cli_tools/text.rs"]
mod cli_text;
#[path = "bin/astra_commands/fs_tools.rs"]
mod fs_tools;
#[path = "bin/astra_tools/mod.rs"]
mod jq;

use clap::{FromArgMatches, Subcommand};
use std::process::ExitCode;

#[derive(Subcommand)]
pub enum Tool {
    /// Query JSON from stdin or files with a bounded jq-compatible subset.
    Jq(jq::Jq),
    /// Find regular files by literal names in a directory tree.
    Fd(fs_tools::Fd),
    /// Measure regular files in a directory tree.
    Du(fs_tools::Du),
    /// Search text in files or stdin (literal by default; regex with -E).
    #[command(visible_alias = "rg")]
    Grep(cli_text::Grep),
    /// Project fields of text records from files or stdin.
    Awk(cli_text::Awk),
}

impl Tool {
    pub fn is_name(name: &str) -> bool {
        matches!(name, "jq" | "fd" | "du" | "grep" | "rg" | "awk")
    }

    pub fn simple_direct(args: &[std::ffi::OsString]) -> Option<Self> {
        if matches!(args.get(1)?.to_str()?, "grep" | "rg") {
            cli_text::Grep::simple_args(&args[2..]).map(Self::Grep)
        } else {
            None
        }
    }
    pub fn selected(matches: &clap::ArgMatches) -> Option<Self> {
        if Self::is_name(matches.subcommand_name()?) {
            Some(Self::from_arg_matches(matches).unwrap_or_else(|error| error.exit()))
        } else {
            None
        }
    }
    pub fn run(self) -> ExitCode {
        match self {
            Self::Jq(tool) => tool.run(),
            Self::Fd(tool) => tool.run(),
            Self::Du(tool) => tool.run(),
            Self::Grep(tool) => tool.run(),
            Self::Awk(tool) => tool.run(),
        }
    }
}
