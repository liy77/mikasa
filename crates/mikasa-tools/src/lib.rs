//! Native command-line tools shared by Mikasa and Astra. No shell or VM is
//! invoked: the host binary runs these implementations directly.
#[path = "text.rs"]
mod cli_text;
mod fs_tools;
mod jq;
mod sed;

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
    /// Substitute, print or delete matching lines.
    Sed(sed::Sed),
}

/// Shared direct-tool parser policy for both the SDK frontend and the full compiler.
pub fn stream_styles_allowed(is_terminal: bool) -> bool {
    policies_allow(
        is_terminal,
        std::env::var_os("NO_COLOR").is_some(),
        std::env::var_os("TERM").is_some_and(|term| term == "dumb"),
        std::env::var_os("CLICOLOR").is_some_and(|value| value == "0"),
    )
}

fn policies_allow(is_terminal: bool, no_color: bool, dumb: bool, disabled: bool) -> bool {
    is_terminal && !no_color && !dumb && !disabled
}
/// The short spellings of both executables: `astra FILE` and `mikasa FILE` run the file, and
/// `--jit` before it runs it with the JIT. Only what comes before the file is looked at; the
/// rest belongs to the program. `jit` is what that means here, in place of `run`.
pub fn short_run(
    argv: Vec<std::ffi::OsString>,
    is_command: impl Fn(&str) -> bool,
    jit: &[&str],
) -> Vec<std::ffi::OsString> {
    let text = |i: usize| argv.get(i).and_then(|a| a.to_str());
    let explicit = text(1) == Some("run");
    let mut at = if explicit { 2 } else { 1 };
    let (mut wants_jit, mut kept) = (false, Vec::new());
    while let Some(arg) = text(at).filter(|a| a.starts_with('-') && *a != "-" && *a != "--") {
        if arg == "--jit" {
            wants_jit = true;
        } else {
            kept.push(argv[at].clone());
        }
        at += 1;
    }
    let source = text(at).is_some_and(|a| {
        let known = std::path::Path::new(a)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e, "mika" | "ast" | "crs" | "loy"));
        known && !is_command(a)
    });
    // `--jit` alone runs the entry of the project; other flags alone are not ours.
    if !(wants_jit || (!explicit && source && kept.is_empty())) {
        return argv;
    }
    let mut out = vec![argv[0].clone()];
    if wants_jit {
        out.extend(jit.iter().map(Into::into));
    } else {
        out.push("run".into());
    }
    out.extend(kept);
    out.extend_from_slice(&argv[at..]);
    out
}

impl Tool {
    pub fn is_name(name: &str) -> bool {
        matches!(name, "jq" | "fd" | "du" | "grep" | "rg" | "awk" | "sed")
    }

    pub fn simple_direct(args: &[std::ffi::OsString]) -> Option<Self> {
        if matches!(args.get(1)?.to_str()?, "grep" | "rg") {
            cli_text::Grep::simple_args(&args[2..]).map(Self::Grep)
        } else {
            None
        }
    }
    /// Dispatch only an explicit leading host-tool command. Compiler/global
    /// flags, version, help and every other invocation remain with the core.
    pub fn run_direct(argv: &[std::ffi::OsString]) -> Option<ExitCode> {
        if let Some(tool) = Self::simple_direct(argv) {
            return Some(tool.run());
        }
        if !Self::is_name(argv.get(1)?.to_str()?) {
            return None;
        }
        use std::io::IsTerminal;
        let tty = std::io::stdout().is_terminal() && std::io::stderr().is_terminal();
        let color = if stream_styles_allowed(tty) {
            clap::ColorChoice::Auto
        } else {
            clap::ColorChoice::Never
        };
        let matches = Self::augment_subcommands(clap::Command::new("mikasa"))
            .color(color)
            .get_matches_from(argv);
        Self::selected(&matches).map(Self::run)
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
            Self::Sed(tool) => tool.run(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_run_spellings() {
        let commands = |c: &str| matches!(c, "run" | "build.mika");
        let run = |line: &str| {
            let argv = line.split(' ').map(Into::into).collect();
            let out = short_run(argv, commands, &["run", "--backend", "jit"]);
            out.iter()
                .map(|a| a.to_str().unwrap())
                .collect::<Vec<_>>()
                .join(" ")
        };
        for (line, expected) in [
            ("m main.mika a --jit", "m run main.mika a --jit"),
            ("m --jit main.mika a", "m run --backend jit main.mika a"),
            ("m run --jit main.mika", "m run --backend jit main.mika"),
            (
                "m run --owned --jit x.ast",
                "m run --backend jit --owned x.ast",
            ),
            ("m --jit", "m run --backend jit"),
            ("m run main.mika --jit", "m run main.mika --jit"),
            ("m run -- --jit", "m run -- --jit"),
            ("m build.mika", "m build.mika"),
            ("m check main.mika", "m check main.mika"),
            ("m --version", "m --version"),
            ("m", "m"),
        ] {
            assert_eq!(run(line), expected, "{line}");
        }
    }

    #[test]
    fn styling_policy_respects_each_stream_and_color_disablers() {
        assert!(policies_allow(true, false, false, false));
        assert!(!policies_allow(false, false, false, false));
        assert!(!policies_allow(true, true, false, false));
        assert!(!policies_allow(true, false, true, false));
        assert!(!policies_allow(true, false, false, true));
    }
}
