//! CLI presentation, separate from program and tool streams.
#![forbid(unsafe_code)]

use std::{
    borrow::Cow,
    env,
    fmt::Display,
    io::{self, IsTerminal as _, Write as _},
};

/// Whether this stream may use terminal styles. Never force color into a pipe,
/// including when CLICOLOR_FORCE is set in the calling shell.
pub fn stream_styles_allowed(is_terminal: bool) -> bool {
    policies_allow(
        is_terminal,
        env::var_os("NO_COLOR").is_some(),
        env::var_os("TERM").is_some_and(|term| term == "dumb"),
        env::var_os("CLICOLOR").is_some_and(|value| value == "0"),
    )
}

fn policies_allow(is_terminal: bool, no_color: bool, dumb: bool, disabled: bool) -> bool {
    is_terminal && !no_color && !dumb && !disabled
}

/// Whether it is safe to print raw ANSI directly. Prefer the renderers below
/// on Windows: they adapt to the console instead of assuming ANSI support.
pub fn use_color(is_terminal: bool) -> bool {
    stream_styles_allowed(is_terminal) && !cfg!(windows)
}

#[derive(Clone, Copy)]
enum Level {
    Success,
    Error,
    Warning,
    Note,
}

impl Level {
    fn sgr(self) -> &'static str {
        match self {
            Self::Success => "\x1b[1;32m",
            Self::Error => "\x1b[1;31m",
            Self::Warning => "\x1b[1;33m",
            Self::Note => "\x1b[1;36m",
        }
    }
}

// Source fragments, filenames, and diagnostic detail can come from untrusted
// input. Preserve redirected plain text and quote terminal controls in a TTY.
fn terminal_text(text: &str) -> Cow<'_, str> {
    let control = |ch: char| ch.is_control() && ch != '\n' && ch != '\t';
    if !text.contains(control) {
        return Cow::Borrowed(text);
    }
    let mut clean = String::with_capacity(text.len());
    for ch in text.chars() {
        if control(ch) {
            clean.extend(ch.escape_default());
        } else {
            clean.push(ch);
        }
    }
    Cow::Owned(clean)
}

fn line(label: &str, text: &str, level: Level, tty: bool, color: bool) -> String {
    if !tty {
        return format!("{label}{text}");
    }
    let label = terminal_text(label);
    let text = terminal_text(text);
    if color {
        format!("{}{label}\x1b[0m{text}", level.sgr())
    } else {
        format!("{label}{text}")
    }
}

fn stderr(level: Level, label: &str, message: impl Display) {
    let stream = io::stderr();
    let tty = stream.is_terminal();
    let color = stream_styles_allowed(tty);
    let rendered = line(label, &message.to_string(), level, tty, color);
    if color {
        // Always means "adapt to the console", not "force raw ANSI": anstream
        // enables VT where available and uses the console adapter otherwise.
        let mut console = anstream::AutoStream::new(stream.lock(), anstream::ColorChoice::Always);
        let _ = writeln!(console, "{rendered}");
    } else {
        let _ = writeln!(stream.lock(), "{rendered}");
    }
}

/// Status intended for CLI stdout. Forward the exact original text when redirected.
pub fn success(message: impl Display) {
    let stream = io::stdout();
    let tty = stream.is_terminal();
    let color = stream_styles_allowed(tty);
    let message = message.to_string();
    let (label, detail) = match message.find(": ") {
        Some(at) => message.split_at(at + 1),
        None => (message.as_str(), ""),
    };
    let rendered = line(label, detail, Level::Success, tty, color);
    if color {
        let mut console = anstream::AutoStream::new(stream.lock(), anstream::ColorChoice::Always);
        let _ = writeln!(console, "{rendered}");
    } else {
        let _ = writeln!(stream.lock(), "{rendered}");
    }
}

/// Add terminal-only feedback for commands whose stdout is normally empty.
pub fn interactive_success(message: impl Display) {
    if io::stdout().is_terminal() {
        success(message);
    }
}

/// A CLI error. The plain representation is `context: message` on stderr.
pub fn error(context: &str, message: impl Display) {
    stderr(Level::Error, &format!("{context}: "), message)
}

pub fn warning(message: impl Display) {
    stderr(Level::Warning, "warning: ", message)
}

pub fn note(message: impl Display) {
    stderr(Level::Note, "note: ", message)
}

/// Unstyled context beneath a diagnostic, preserving indentation and line breaks.
pub fn detail(message: impl Display) {
    let stream = io::stderr();
    let text = message.to_string();
    let text = if stream.is_terminal() {
        terminal_text(&text)
    } else {
        Cow::Borrowed(text.as_str())
    };
    let _ = writeln!(stream.lock(), "{text}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styling_policy_respects_each_stream_and_color_disablers() {
        assert!(policies_allow(true, false, false, false));
        assert!(!policies_allow(false, false, false, false));
        assert!(!policies_allow(true, true, false, false));
        assert!(!policies_allow(true, false, true, false));
        assert!(!policies_allow(true, false, false, true));
    }

    #[test]
    fn renders_plain_and_bounded_color_spans() {
        assert_eq!(
            line("astra: ", "bad source", Level::Error, false, false),
            "astra: bad source"
        );
        assert_eq!(
            line("compiled:", " file.ast", Level::Success, true, true),
            "\x1b[1;32mcompiled:\x1b[0m file.ast"
        );
        assert_eq!(
            terminal_text("untrusted\x1b[2J\rtext"),
            "untrusted\\u{1b}[2J\\rtext"
        );
    }
}
