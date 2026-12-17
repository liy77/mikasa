//! Human package/cache rendering; results use stdout, diagnostics use stderr.
#![forbid(unsafe_code)]

use astra_vm::terminal;
use std::io::IsTerminal;

pub(crate) const ACCENT: &str = "1;38;5;208";
pub(crate) const EMPHASIS: &str = "1";
pub(crate) const MUTED: &str = "2";
pub(crate) const GOOD: &str = "1;32";
pub(crate) const CAUTION: &str = "1;33";

pub(crate) fn interactive() -> bool {
    terminal::use_color(std::io::stdout().is_terminal())
}

fn paint(enabled: bool, code: &str, text: &str) -> String {
    if enabled {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.into()
    }
}

pub(crate) fn style(code: &str, text: &str) -> String {
    paint(interactive(), code, text)
}

pub(crate) fn title(title: &str) {
    if interactive() {
        println!("{} {}", style(ACCENT, "◆"), style(EMPHASIS, title));
    } else {
        println!("> {title}");
    }
}

pub(crate) fn status(label: &str, detail: &str, code: &str) {
    let tty = std::io::stderr().is_terminal();
    let color = terminal::use_color(tty);
    if !color && terminal::stream_styles_allowed(tty) {
        // The shared writer adapts to Windows consoles without raw ANSI.
        if code == CAUTION {
            terminal::warning(format!("{label}: {detail}"));
        } else {
            terminal::note(format!("{label}: {detail}"));
        }
        return;
    }
    let badge = paint(color, code, &format!("{label:>11}"));
    eprintln!("  {badge}  {detail}");
}

pub(crate) fn warning(message: &str) {
    terminal::warning(message);
}

pub(crate) fn display(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        if ch.is_control() {
            escaped.extend(ch.escape_default());
        } else {
            escaped.push(ch);
        }
    }
    escaped
}
