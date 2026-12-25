// Safe ANSI style and terminal capability adapter. No terminal control bytes
// are emitted to a redirected stream or dumb terminal.
use std::{
    borrow::Cow,
    io::{self, IsTerminal, Write},
};
const BAD: i64 = -1;
const IO: i64 = -5;
const LIMIT: i64 = -9;

fn tty(stream: i64) -> bool {
    match stream {
        1 => io::stdout().is_terminal(),
        2 => io::stderr().is_terminal(),
        _ => false,
    }
}
fn interactive(stream: i64) -> bool {
    tty(stream) && !std::env::var_os("TERM").is_some_and(|v| v == "dumb")
}
fn colors(stream: i64) -> bool {
    interactive(stream)
        && std::env::var_os("NO_COLOR").is_none()
        && !std::env::var_os("CLICOLOR").is_some_and(|v| v == "0")
}
fn clean(text: &str) -> Cow<'_, str> {
    let control = |ch: char| ch.is_control() && ch != '\n' && ch != '\t';
    if !text.contains(control) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if control(ch) {
            out.extend(ch.escape_default());
        } else {
            out.push(ch);
        }
    }
    Cow::Owned(out)
}
fn write(stream: i64, bytes: &[u8], styled: bool, ansi_only: bool) -> i64 {
    fn inner<S: anstream::stream::RawStream + anstream::stream::AsLockedWrite>(
        raw: S,
        bytes: &[u8],
        styled: bool,
        ansi_only: bool,
    ) -> i64 {
        if styled || ansi_only {
            let mut raw = anstream::AutoStream::always(raw);
            if ansi_only && raw.current_choice() != anstream::ColorChoice::AlwaysAnsi {
                return 0;
            }
            if raw.write_all(bytes).and_then(|_| raw.flush()).is_ok() {
                0
            } else {
                IO
            }
        } else {
            let mut raw = raw;
            if raw.write_all(bytes).and_then(|_| raw.flush()).is_ok() {
                0
            } else {
                IO
            }
        }
    }
    match stream {
        1 => inner(io::stdout().lock(), bytes, styled, ansi_only),
        2 => inner(io::stderr().lock(), bytes, styled, ansi_only),
        _ => BAD,
    }
}
fn sgr(flags: i64) -> Option<String> {
    if !(0..=63).contains(&flags) {
        return None;
    }
    let mut sequence = String::from("\x1b[0");
    for (bit, code) in [(1, 1), (2, 2), (4, 3), (8, 4), (16, 7), (32, 9)] {
        if flags & bit != 0 {
            use std::fmt::Write as _;
            let _ = write!(sequence, ";{code}");
        }
    }
    Some(sequence)
}
pub(crate) fn terminal_is_tty(stream: i64) -> i64 {
    i64::from(tty(stream))
}
pub(crate) fn terminal_colors(stream: i64) -> i64 {
    i64::from(colors(stream))
}
pub(crate) fn terminal_size_axis(stream: i64, axis: i64) -> i64 {
    if !(0..=1).contains(&axis) {
        return BAD;
    }
    if !tty(stream) {
        return 0;
    }
    #[cfg(any(windows, unix))]
    {
        let size = match stream {
            1 => terminal_size::terminal_size_of(io::stdout()),
            2 => terminal_size::terminal_size_of(io::stderr()),
            _ => None,
        };
        if let Some((terminal_size::Width(w), terminal_size::Height(h))) = size {
            return match axis {
                0 => i64::from(w),
                1 => i64::from(h),
                _ => BAD,
            };
        }
    }
    0
}
pub(crate) fn terminal_write(stream: i64, text: &str, newline: bool) -> i64 {
    if text.len() > 65536 {
        return LIMIT;
    }
    let text = clean(text);
    if newline {
        write(stream, format!("{text}\n").as_bytes(), false, false)
    } else {
        write(stream, text.as_bytes(), false, false)
    }
}
pub(crate) fn terminal_styled(stream: i64, text: &str, fg: i64, bg: i64, flags: i64) -> i64 {
    if text.len() > 65536 {
        return LIMIT;
    }
    if !(-1..=255).contains(&fg) || !(-1..=255).contains(&bg) {
        return BAD;
    }
    let Some(mut seq) = sgr(flags) else {
        return BAD;
    };
    if !colors(stream) {
        return terminal_write(stream, text, false);
    }
    use std::fmt::Write as _;
    if fg >= 0 {
        let _ = write!(seq, ";38;5;{fg}");
    }
    if bg >= 0 {
        let _ = write!(seq, ";48;5;{bg}");
    }
    seq.push('m');
    seq.push_str(&clean(text));
    seq.push_str("\x1b[0m");
    write(stream, seq.as_bytes(), true, false)
}
pub(crate) fn terminal_rgb(stream: i64, text: &str, r: i64, g: i64, b: i64, flags: i64) -> i64 {
    if text.len() > 65536 {
        return LIMIT;
    }
    if ![r, g, b].iter().all(|x| (0..=255).contains(x)) {
        return BAD;
    }
    let Some(mut seq) = sgr(flags) else {
        return BAD;
    };
    if !colors(stream) {
        return terminal_write(stream, text, false);
    }
    use std::fmt::Write as _;
    let _ = write!(seq, ";38;2;{r};{g};{b}m");
    seq.push_str(&clean(text));
    seq.push_str("\x1b[0m");
    write(stream, seq.as_bytes(), true, false)
}
pub(crate) fn terminal_action(stream: i64, action: i64) -> i64 {
    let bytes = match action {
        0 => "\x1b[2J\x1b[H",
        1 => "\x1b[2K\r",
        2 => "\x1b[0m",
        3 => "\x1b[?25l",
        4 => "\x1b[?25h",
        5 => "\x1b7",
        6 => "\x1b8",
        _ => return BAD,
    };
    if !interactive(stream) {
        return 0;
    }
    write(stream, bytes.as_bytes(), false, true)
}
pub(crate) fn terminal_cursor_to(stream: i64, row: i64, column: i64) -> i64 {
    if !(1..=65535).contains(&row) || !(1..=65535).contains(&column) {
        return BAD;
    }
    if !interactive(stream) {
        return 0;
    }
    write(
        stream,
        format!("\x1b[{row};{column}H").as_bytes(),
        false,
        true,
    )
}
pub(crate) fn terminal_cursor_move(stream: i64, dx: i64, dy: i64) -> i64 {
    if !(-65535..=65535).contains(&dx) || !(-65535..=65535).contains(&dy) {
        return BAD;
    }
    if !interactive(stream) {
        return 0;
    }
    use std::fmt::Write as _;
    let mut seq = String::new();
    if dy < 0 {
        let _ = write!(seq, "\x1b[{}A", -dy);
    } else if dy > 0 {
        let _ = write!(seq, "\x1b[{dy}B");
    }
    if dx < 0 {
        let _ = write!(seq, "\x1b[{}D", -dx);
    } else if dx > 0 {
        let _ = write!(seq, "\x1b[{dx}C");
    }
    write(stream, seq.as_bytes(), false, true)
}
pub(crate) fn terminal_flush(stream: i64) -> i64 {
    write(stream, b"", false, false)
}

#[derive(Clone, Copy, Debug)]
pub struct Terminal {
    pub stream: i64,
}
#[allow(non_snake_case)]
impl Terminal {
    pub fn stdout() -> Self {
        Self { stream: 1 }
    }
    pub fn stderr() -> Self {
        Self { stream: 2 }
    }
    pub fn isTTY(&self) -> bool {
        terminal_is_tty(self.stream) == 1
    }
    pub fn supportsColor(&self) -> bool {
        terminal_colors(self.stream) == 1
    }
    pub fn width(&self) -> i64 {
        terminal_size_axis(self.stream, 0)
    }
    pub fn height(&self) -> i64 {
        terminal_size_axis(self.stream, 1)
    }
    pub fn write(&self, text: &str) -> i64 {
        terminal_write(self.stream, text, false)
    }
    pub fn writeLine(&self, text: &str) -> i64 {
        terminal_write(self.stream, text, true)
    }
    pub fn styled(&self, text: &str, fg: i64, bg: i64, flags: i64) -> i64 {
        terminal_styled(self.stream, text, fg, bg, flags)
    }
    pub fn rgb(&self, text: &str, r: i64, g: i64, b: i64, flags: i64) -> i64 {
        terminal_rgb(self.stream, text, r, g, b, flags)
    }
    pub fn clear(&self) -> i64 {
        terminal_action(self.stream, 0)
    }
    pub fn clearLine(&self) -> i64 {
        terminal_action(self.stream, 1)
    }
    pub fn reset(&self) -> i64 {
        terminal_action(self.stream, 2)
    }
    pub fn hideCursor(&self) -> i64 {
        terminal_action(self.stream, 3)
    }
    pub fn showCursor(&self) -> i64 {
        terminal_action(self.stream, 4)
    }
    pub fn saveCursor(&self) -> i64 {
        terminal_action(self.stream, 5)
    }
    pub fn restoreCursor(&self) -> i64 {
        terminal_action(self.stream, 6)
    }
    pub fn cursorTo(&self, row: i64, column: i64) -> i64 {
        terminal_cursor_to(self.stream, row, column)
    }
    pub fn cursorMove(&self, dx: i64, dy: i64) -> i64 {
        terminal_cursor_move(self.stream, dx, dy)
    }
    pub fn flush(&self) -> i64 {
        terminal_flush(self.stream)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn control_characters_and_color_ranges() {
        assert_eq!(clean("x\x1b[2J\r\n"), "x\\u{1b}[2J\\r\n");
        assert_eq!(sgr(1 | 8).unwrap(), "\x1b[0;1;4");
        assert_eq!(terminal_styled(1, "text", 256, -1, 0), BAD);
        assert_eq!(terminal_cursor_to(1, 0, 5), BAD);
    }
}
