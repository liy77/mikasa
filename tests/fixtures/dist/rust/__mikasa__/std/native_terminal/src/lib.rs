#![allow(dead_code, unused_imports, unused_mut, unused_variables, clippy::all)]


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
    tty(stream) && std::env::var_os("TERM").is_none_or(|v| v != "dumb")
}
fn colors(stream: i64) -> bool {
    interactive(stream)
        && std::env::var_os("NO_COLOR").is_none()
        && std::env::var_os("CLICOLOR").is_none_or(|v| v != "0")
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
/// Output held between `begin_frame` and `end_frame`, and the last frame shown:
/// a screen is sent in one write, only the rows that changed, and not at all
/// when nothing did.
#[derive(Default)]
struct Frame {
    open: Option<(i64, Vec<u8>)>,
    shown: Vec<u8>,
    /// Terminal size when `shown` was sent: a resize repaints everything.
    size: (i64, i64),
    /// Whether the open frame's stream takes ANSI and color, read once.
    ansi: (bool, bool),
    /// Rows drawn before, by the key the program gave them.
    kept: std::collections::BTreeMap<String, (Vec<u8>, i64)>,
    pending: Option<(String, usize, i64)>,
}
static FRAME: std::sync::Mutex<Frame> = std::sync::Mutex::new(Frame {
    open: None,
    shown: Vec::new(),
    size: (0, 0),
    ansi: (false, false),
    kept: std::collections::BTreeMap::new(),
    pending: None,
});
/// `(interactive, colors)`: asked of the system once per frame, not per cell.
fn abilities(stream: i64) -> (bool, bool) {
    {
        let frame = frame_state();
        if frame.open.as_ref().is_some_and(|(held, _)| *held == stream) {
            return frame.ansi;
        }
    }
    (interactive(stream), colors(stream))
}
/// A full redraw split by screen row, and whether it leaves the cursor shown.
struct Rows<'a> {
    rows: std::collections::BTreeMap<u32, Vec<&'a [u8]>>,
    cursor: Option<&'a [u8]>,
}
/// `None` for anything but a cleared screen painted with absolute positions and
/// styles, which is then sent as it is.
fn rows(frame: &[u8]) -> Option<Rows<'_>> {
    const CLEAR: &[u8] = b"\x1b[2J\x1b[H";
    let start = memchr_clear(frame, CLEAR)?;
    if frame[..start].contains(&b'\n') {
        return None;
    }
    let mut out = Rows {
        rows: Default::default(),
        cursor: None,
    };
    let mut at = start + CLEAR.len();
    // The row and the position of the segment being read.
    let mut open: Option<(u32, usize, usize)> = None;
    while at < frame.len() {
        match frame[at] {
            b'\n' | b'\r' | b'\t' => return None,
            0x1b => {}
            _ => {
                open?;
                at += 1;
                continue;
            }
        }
        if frame.get(at + 1) != Some(&b'[') {
            return None;
        }
        let end = at
            + 2
            + frame[at + 2..]
                .iter()
                .position(|b| (0x40..=0x7e).contains(b))?;
        let parameters = &frame[at + 2..end];
        match frame[end] {
            b'm' => {}
            b'h' if parameters == b"?25" => out.cursor = open.map(|(_, from, to)| &frame[from..to]),
            b'l' if parameters == b"?25" => out.cursor = None,
            b'H' => {
                let row = std::str::from_utf8(parameters)
                    .ok()?
                    .split(';')
                    .next()?
                    .parse()
                    .ok()?;
                if let Some((row, from, _)) = open {
                    out.rows.entry(row).or_default().push(&frame[from..at]);
                }
                open = Some((row, at, end + 1));
            }
            _ => return None,
        }
        at = end + 1;
    }
    if let Some((row, from, _)) = open {
        out.rows.entry(row).or_default().push(&frame[from..]);
    }
    Some(out)
}
fn memchr_clear(frame: &[u8], clear: &[u8]) -> Option<usize> {
    // Only the start of a frame may clear: hide-cursor and the like come first.
    let limit = frame.len().min(64);
    frame[..limit].windows(clear.len()).position(|w| w == clear)
}
/// The bytes that turn the screen showing `shown` into `next`.
fn delta(shown: &[u8], next: &[u8]) -> Option<Vec<u8>> {
    let (old, new) = (rows(shown)?, rows(next)?);
    let mut out = b"\x1b[?25l".to_vec();
    let visible = |parts: &[&[u8]]| -> Vec<u8> {
        let mut bytes = parts.concat();
        // Cursor visibility is applied once, at the end.
        for hide in [b"\x1b[?25h".as_slice(), b"\x1b[?25l"] {
            while let Some(at) = bytes.windows(hide.len()).position(|w| w == hide) {
                bytes.drain(at..at + hide.len());
            }
        }
        bytes
    };
    let erase = |out: &mut Vec<u8>, row: u32| {
        out.extend_from_slice(format!("\x1b[{row};1H\x1b[0m\x1b[2K").as_bytes());
    };
    for (row, parts) in &new.rows {
        let bytes = visible(parts);
        if old.rows.get(row).is_none_or(|p| visible(p) != bytes) {
            erase(&mut out, *row);
            out.extend_from_slice(&bytes);
        }
    }
    for row in old.rows.keys().filter(|r| !new.rows.contains_key(r)) {
        erase(&mut out, *row);
    }
    if let Some(cursor) = new.cursor {
        out.extend_from_slice(cursor);
        out.extend_from_slice(b"\x1b[?25h");
    }
    Some(out)
}
const FRAME_LIMIT: usize = 4 << 20;
const KEPT_ROWS: usize = 4096;
fn frame_state() -> std::sync::MutexGuard<'static, Frame> {
    FRAME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
fn write(stream: i64, bytes: &[u8], styled: bool, ansi_only: bool) -> i64 {
    if let Some((held, buffer)) = frame_state().open.as_mut() {
        if *held == stream {
            if buffer.len() + bytes.len() > FRAME_LIMIT {
                return LIMIT;
            }
            buffer.extend_from_slice(bytes);
            return 0;
        }
    }
    // The screen no longer matches the last frame.
    if !bytes.is_empty() {
        frame_state().shown.clear();
    }
    send(stream, bytes, styled, ansi_only)
}
/// Appends what `key` drew before to the open frame and returns 1, or marks
/// where its drawing starts and returns 0; `keep_row` then remembers it. A key
/// must name everything that changes the bytes, the position included.
/// Appends `bytes` with every cursor address moved down by `offset` rows. Text
/// is cleaned of control characters, so ESC only starts our own sequences.
fn move_rows(out: &mut Vec<u8>, mut bytes: &[u8], offset: i64) {
    while let Some(at) = bytes.windows(2).position(|pair| pair == b"\x1b[") {
        let (head, tail) = bytes.split_at(at + 2);
        out.extend_from_slice(head);
        let digits = tail.iter().take_while(|byte| byte.is_ascii_digit()).count();
        let end = tail
            .iter()
            .position(|byte| byte.is_ascii_alphabetic())
            .unwrap_or(tail.len());
        bytes = tail;
        if tail.get(end) != Some(&b'H') || digits == 0 {
            continue;
        }
        if let Some(row) = std::str::from_utf8(&tail[..digits])
            .ok()
            .and_then(|text| text.parse::<i64>().ok())
        {
            out.extend_from_slice((row + offset).to_string().as_bytes());
            bytes = &tail[digits..];
        }
    }
    out.extend_from_slice(bytes);
}
pub(crate) fn reuse_row(stream: i64, key: &str, row: i64) -> i64 {
    let mut frame = frame_state();
    let Frame {
        open,
        kept,
        pending,
        ..
    } = &mut *frame;
    *pending = None;
    let Some((held, buffer)) = open.as_mut() else {
        return 0;
    };
    if *held != stream {
        return 0;
    }
    if let Some((bytes, from)) = kept.get(key) {
        if buffer.len() + bytes.len() > FRAME_LIMIT {
            return LIMIT;
        }
        if row > 0 && *from > 0 && row != *from {
            move_rows(buffer, bytes, row - *from);
        } else {
            buffer.extend_from_slice(bytes);
        }
        return 1;
    }
    *pending = Some((key.to_owned(), buffer.len(), row));
    0
}
fn keep_row(stream: i64) -> i64 {
    let mut frame = frame_state();
    let Frame {
        open,
        kept,
        pending,
        ..
    } = &mut *frame;
    if let (Some((held, buffer)), Some((key, start, row))) = (open.as_ref(), pending.take()) {
        if *held == stream && start <= buffer.len() {
            if kept.len() >= KEPT_ROWS {
                kept.clear();
            }
            kept.insert(key, (buffer[start..].to_vec(), row));
        }
    }
    0
}
fn begin_frame(stream: i64) -> i64 {
    let ansi = (interactive(stream), colors(stream));
    let mut frame = frame_state();
    frame.ansi = ansi;
    frame.open = Some((stream, Vec::with_capacity(32 << 10)));
    0
}
fn end_frame(stream: i64) -> i64 {
    let mut frame = frame_state();
    let Some((held, buffer)) = frame.open.take() else {
        return 0;
    };
    let size = (terminal_size_axis(stream, 0), terminal_size_axis(stream, 1));
    let resized = size != frame.size;
    if held != stream || (buffer == frame.shown && !resized) {
        return 0;
    }
    let changes = if resized {
        None
    } else {
        delta(&frame.shown, &buffer)
    };
    // Synchronized output: a terminal that knows the mode paints it at once.
    let body = changes.as_deref().unwrap_or(&buffer);
    let bytes = [b"\x1b[?2026h".as_slice(), body, b"\x1b[?2026l"].concat();
    frame.shown = buffer;
    frame.size = size;
    drop(frame);
    send(stream, &bytes, false, true)
}
fn send(stream: i64, bytes: &[u8], styled: bool, ansi_only: bool) -> i64 {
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
/// The same colors as `paint`: -1, the 256-color palette, or an `rgb` value.
pub(crate) fn terminal_styled(stream: i64, text: &str, fg: i64, bg: i64, flags: i64) -> i64 {
    terminal_paint(stream, text, fg, bg, flags)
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
        7 => "\x1b[?1049h\x1b[2J\x1b[H",
        8 => "\x1b[?1049l",
        9..=13 => "",
        _ => return BAD,
    };
    if !interactive(stream) {
        return 0;
    }
    match action {
        9 => return begin_frame(stream),
        10 => return end_frame(stream),
        13 => return keep_row(stream),
        11 => return set_mouse(stream, true),
        12 => return set_mouse(stream, false),
        // The other screen starts empty, so the next frame must be sent.
        7 | 8 => frame_state().shown.clear(),
        _ => {}
    }
    write(stream, bytes.as_bytes(), false, true)
}
pub(crate) fn terminal_cursor_to(stream: i64, row: i64, column: i64) -> i64 {
    if !(1..=65535).contains(&row) || !(1..=65535).contains(&column) {
        return BAD;
    }
    if !abilities(stream).0 {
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

// One compact, validated wire representation works for both native and Rust.
// -1 = default, 0..255 = ANSI palette, 0x1000000..0x1ffffff = RGB.
const RGB: i64 = 1 << 24;
const TIMEOUT: i64 = -8;
const UNAVAILABLE: i64 = -7;
const CANCELLED: i64 = -6;

fn valid_color(value: i64) -> bool {
    (-1..=255).contains(&value) || (RGB..=RGB + 0xffffff).contains(&value)
}
fn rgb_value(r: i64, g: i64, b: i64) -> i64 {
    if [r, g, b].iter().all(|v| (0..=255).contains(v)) {
        RGB + r * 65536 + g * 256 + b
    } else {
        -2
    }
}
fn styled_bytes(text: &str, fg: i64, bg: i64, flags: i64, enabled: bool) -> Result<String, i64> {
    if text.len() > 65536 {
        return Err(LIMIT);
    }
    if !valid_color(fg) || !valid_color(bg) {
        return Err(BAD);
    }
    let mut seq = sgr(flags).ok_or(BAD)?;
    if !enabled {
        return Ok(clean(text).into_owned());
    }
    use std::fmt::Write as _;
    for (value, kind) in [(fg, 38), (bg, 48)] {
        if value >= RGB {
            let rgb = value - RGB;
            let _ = write!(
                seq,
                ";{kind};2;{};{};{}",
                (rgb >> 16) & 255,
                (rgb >> 8) & 255,
                rgb & 255
            );
        } else if value >= 0 {
            let _ = write!(seq, ";{kind};5;{value}");
        }
    }
    seq.push('m');
    seq.push_str(&clean(text));
    seq.push_str("\x1b[0m");
    Ok(seq)
}
pub(crate) fn terminal_paint(stream: i64, text: &str, fg: i64, bg: i64, flags: i64) -> i64 {
    let enabled = abilities(stream).1;
    match styled_bytes(text, fg, bg, flags, enabled) {
        Ok(text) => write(stream, text.as_bytes(), enabled, false),
        Err(code) => code,
    }
}

fn fit(text: &str, width: usize) -> String {
    use unicode_width::UnicodeWidthChar;
    let mut output = String::new();
    let mut used = 0;
    for c in clean(text).chars() {
        let c = if c == '\n' || c == '\t' { ' ' } else { c };
        let w = c.width().unwrap_or(0);
        if used + w > width {
            break;
        }
        output.push(c);
        used += w;
    }
    output.extend(std::iter::repeat_n(' ', width - used));
    output
}
fn frame(text: &str, width: usize) -> Result<String, i64> {
    if !(4..=240).contains(&width) || text.len() > 65536 {
        return Err(BAD);
    }
    let inner = width - 4;
    let mut out = format!("┌{}┐\n", "─".repeat(width - 2));
    for line in text.split('\n') {
        if out.len() > 65536 {
            return Err(LIMIT);
        }
        out.push_str(&format!("│ {} │\n", fit(line, inner)));
    }
    out.push_str(&format!("└{}┘\n", "─".repeat(width - 2)));
    Ok(out)
}
fn table(text: &str, width: usize) -> Result<String, i64> {
    if !(8..=240).contains(&width) || text.len() > 65536 {
        return Err(BAD);
    }
    let columns = text
        .lines()
        .map(|line| line.split('\t').count())
        .max()
        .unwrap_or(1);
    if columns > 12 || width < columns * 4 + 1 {
        return Err(BAD);
    }
    let inner = (width - columns - 1) / columns;
    let separator = format!("+{}+\n", vec!["-".repeat(inner); columns].join("+"));
    let mut out = separator.clone();
    for (row, line) in text.lines().enumerate() {
        let mut values = line.split('\t');
        out.push('|');
        for _ in 0..columns {
            out.push_str(&fit(values.next().unwrap_or(""), inner));
            out.push('|');
        }
        out.push('\n');
        if row == 0 {
            out.push_str(&separator);
        }
        if out.len() > 65536 {
            return Err(LIMIT);
        }
    }
    out.push_str(&separator);
    Ok(out)
}
fn progress(current: i64, total: i64, width: usize) -> Result<String, i64> {
    if total <= 0 || current < 0 || current > total || !(5..=120).contains(&width) {
        return Err(BAD);
    }
    let n = ((current as i128 * width as i128) / total as i128) as usize;
    let percent = (current as i128 * 100 / total as i128) as u32;
    Ok(format!(
        "[{}{}] {percent}%",
        "=".repeat(n),
        "-".repeat(width - n)
    ))
}
pub(crate) fn terminal_widget(stream: i64, kind: i64, text: &str, width: i64, extra: i64) -> i64 {
    let Ok(width) = usize::try_from(width) else {
        return BAD;
    };
    let result = match kind {
        0 => frame(text, width),
        1 => table(text, width),
        2 => progress(extra, text.parse().unwrap_or(0), width),
        _ => Err(BAD),
    };
    match result {
        Ok(text) => terminal_write(stream, &text, false),
        Err(code) => code,
    }
}
pub(crate) fn terminal_progress(stream: i64, current: i64, total: i64, width: i64) -> i64 {
    let Ok(width) = usize::try_from(width) else {
        return BAD;
    };
    match progress(current, total, width) {
        Ok(text) => terminal_write(stream, &text, true),
        Err(code) => code,
    }
}

// Scoped lease: never leave raw input mode enabled after timeout, cancellation,
// ordinary errors, or unwinding. Refuse concurrent leases and non-console input.
struct RawLease {
    _guard: std::sync::MutexGuard<'static, ()>,
    restore: bool,
}
impl RawLease {
    fn acquire(stream: i64) -> Result<Self, i64> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        if !interactive(stream) || !io::stdin().is_terminal() {
            return Err(UNAVAILABLE);
        }
        let guard = LOCK.try_lock().map_err(|_| UNAVAILABLE)?;
        let restore = !crossterm::terminal::is_raw_mode_enabled().map_err(|_| IO)?;
        if restore {
            crossterm::terminal::enable_raw_mode().map_err(|_| IO)?;
        }
        Ok(Self {
            _guard: guard,
            restore,
        })
    }
}
impl Drop for RawLease {
    fn drop(&mut self) {
        if self.restore {
            let _ = crossterm::terminal::disable_raw_mode();
        }
    }
}
struct Screen {
    stream: i64,
}
impl Screen {
    fn open(stream: i64) -> Result<Self, i64> {
        let ansi = match stream {
            1 => {
                anstream::AutoStream::always(io::stdout().lock()).current_choice()
                    == anstream::ColorChoice::AlwaysAnsi
            }
            2 => {
                anstream::AutoStream::always(io::stderr().lock()).current_choice()
                    == anstream::ColorChoice::AlwaysAnsi
            }
            _ => false,
        };
        if !ansi {
            return Err(UNAVAILABLE);
        }
        let screen = Self { stream };
        let result = write(stream, b"\x1b[?1049h\x1b[?25l", false, true);
        if result < 0 {
            return Err(result);
        }
        Ok(screen)
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = write(self.stream, b"\x1b[0m\x1b[?25h\x1b[?1049l", false, true);
    }
}
const UP: i64 = 0x110001;
const DOWN: i64 = 0x110002;
const LEFT: i64 = 0x110003;
const RIGHT: i64 = 0x110004;
const ENTER: i64 = 0x110005;
const ESCAPE: i64 = 0x110006;
const BACKSPACE: i64 = 0x110007;
const TAB: i64 = 0x110008;
const HOME: i64 = 0x11_0009;
const END: i64 = 0x11_000a;
const PAGE_UP: i64 = 0x11_000b;
const PAGE_DOWN: i64 = 0x11_000c;
const DELETE: i64 = 0x11_000d;
/// F1 is `F_KEYS + 1`.
const F_KEYS: i64 = 0x11_0010;
// Added to a key while the mouse is on: a full-screen app tells chords apart.
const SHIFT: i64 = 0x20_0000;
const ALT: i64 = 0x40_0000;
const CTRL: i64 = 0x80_0000;
/// Mouse events, once enabled, share `read_key`'s result:
/// `MOUSE + kind * 1_000_000 + row * 1000 + column`, counted from 1.
/// Kinds: 1 move or drag, 2 left press, 3 right press, 4 wheel up, 5 wheel down,
/// 6 left release.
const MOUSE: i64 = 0x200_0000;
static MOUSE_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static MOUSE_AT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
/// The event that ended a run of moves, delivered by the next read.
static PENDING: std::sync::Mutex<Option<crossterm::event::Event>> = std::sync::Mutex::new(None);

fn set_mouse(stream: i64, on: bool) -> i64 {
    use std::sync::atomic::Ordering::Relaxed;
    if stream != 1 || !io::stdin().is_terminal() {
        return UNAVAILABLE;
    }
    // Raw mode stays on between reads, so queued input is never echoed.
    let done = if on {
        crossterm::terminal::enable_raw_mode()
            .and_then(|()| crossterm::execute!(io::stdout(), crossterm::event::EnableMouseCapture))
    } else {
        crossterm::execute!(io::stdout(), crossterm::event::DisableMouseCapture)
            .and_then(|()| crossterm::terminal::disable_raw_mode())
    };
    if done.is_err() {
        return IO;
    }
    MOUSE_ON.store(on, Relaxed);
    // A terminal behind a pseudo console reports moves only when asked in VT.
    let request: &[u8] = if on {
        b"\x1b[?1003h\x1b[?1006h"
    } else {
        b"\x1b[?1006l\x1b[?1003l"
    };
    write(stream, request, false, true)
}
fn mouse_code(mouse: crossterm::event::MouseEvent) -> Option<i64> {
    use crossterm::event::{MouseButton, MouseEventKind};
    let kind = match mouse.kind {
        MouseEventKind::Moved | MouseEventKind::Drag(_) => 1,
        MouseEventKind::Down(MouseButton::Left) => 2,
        MouseEventKind::Down(MouseButton::Right) => 3,
        MouseEventKind::ScrollUp => 4,
        MouseEventKind::ScrollDown => 5,
        MouseEventKind::Up(MouseButton::Left) => 6,
        _ => return None,
    };
    let row = i64::from(mouse.row.min(998)) + 1;
    let column = i64::from(mouse.column.min(998)) + 1;
    Some(MOUSE + kind * 1_000_000 + row * 1000 + column)
}
/// Skips to the last of the queued moves and drops those within one cell.
fn last_move(mut code: i64) -> Option<i64> {
    use crossterm::event::{self, Event};
    while event::poll(std::time::Duration::ZERO).unwrap_or(false) {
        let Ok(next) = event::read() else { break };
        match next {
            Event::Mouse(mouse)
                if mouse_code(mouse).is_some_and(|c| c / 1_000_000 == code / 1_000_000) =>
            {
                code = mouse_code(mouse)?;
            }
            other => {
                *PENDING
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(other);
                break;
            }
        }
    }
    (MOUSE_AT.swap(code, std::sync::atomic::Ordering::Relaxed) != code).then_some(code)
}
/// The codes only a full-screen app gets: F keys and chords.
fn chord(code: crossterm::event::KeyCode, held: crossterm::event::KeyModifiers) -> Option<i64> {
    use crossterm::event::{KeyCode, KeyModifiers};
    let ctrl = held.contains(KeyModifiers::CONTROL);
    let alt = held.contains(KeyModifiers::ALT);
    let shift = held.contains(KeyModifiers::SHIFT);
    let flags =
        if shift { SHIFT } else { 0 } + if alt { ALT } else { 0 } + if ctrl { CTRL } else { 0 };
    let special = match code {
        KeyCode::F(n) => return Some(F_KEYS + i64::from(n.min(24)) + flags),
        KeyCode::BackTab => return Some(TAB + SHIFT),
        KeyCode::Up => UP,
        KeyCode::Down => DOWN,
        KeyCode::Left => LEFT,
        KeyCode::Right => RIGHT,
        KeyCode::Enter => ENTER,
        KeyCode::Tab => TAB,
        KeyCode::Backspace => BACKSPACE,
        KeyCode::Home => HOME,
        KeyCode::End => END,
        KeyCode::PageUp => PAGE_UP,
        KeyCode::PageDown => PAGE_DOWN,
        KeyCode::Delete => DELETE,
        KeyCode::Char(' ') if ctrl => return Some(CTRL + 32),
        // Terminals report Ctrl+/ as '/', '_' or '7'.
        KeyCode::Char('/' | '_' | '7') if ctrl && !alt => return Some(CTRL + 47),
        KeyCode::Char(c) if ctrl && shift && !alt && c.is_ascii_alphabetic() => {
            return Some(SHIFT + i64::from(c.to_ascii_lowercase() as u8 - b'a') + 1);
        }
        // Alt+letter; AltGr is Ctrl+Alt and stays the character it types.
        KeyCode::Char(c) if alt && !ctrl && c.is_ascii_alphabetic() => {
            return Some(ALT + i64::from(c.to_ascii_lowercase() as u8));
        }
        _ => return None,
    };
    (flags != 0).then_some(special + flags)
}
fn key_until(deadline: std::time::Instant) -> i64 {
    use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
    loop {
        let pending = PENDING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        let next = match pending {
            Some(event) => Ok(event),
            None => {
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                if remaining.is_zero() {
                    return TIMEOUT;
                }
                match event::poll(remaining) {
                    Ok(false) => return TIMEOUT,
                    Err(_) => return IO,
                    Ok(true) => {}
                }
                event::read()
            }
        };
        let mouse_on = MOUSE_ON.load(std::sync::atomic::Ordering::Relaxed);
        match next {
            Err(_) => return IO,
            Ok(Event::Mouse(mouse)) if mouse_on => match mouse_code(mouse) {
                Some(code) if code / 1_000_000 == (MOUSE + 1_000_000) / 1_000_000 => {
                    if let Some(code) = last_move(code) {
                        return code;
                    }
                }
                Some(code) => return code,
                None => {}
            },
            // Lets a full-screen app redraw at the new size at once.
            Ok(Event::Resize(..)) if mouse_on => return TIMEOUT,
            Ok(Event::Key(key)) if key.kind != KeyEventKind::Release => {
                if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                    return CANCELLED;
                }
                if mouse_on {
                    if let Some(code) = chord(key.code, key.modifiers) {
                        return code;
                    }
                }
                // Ctrl+letter is its control code, 1..=26. AltGr arrives as
                // Ctrl+Alt and keeps the character it types.
                if let KeyCode::Char(c) = key.code {
                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && !key.modifiers.contains(KeyModifiers::ALT)
                        && c.is_ascii_alphabetic()
                    {
                        return i64::from(c.to_ascii_lowercase() as u8 - b'a') + 1;
                    }
                }
                let code = match key.code {
                    KeyCode::Up => UP,
                    KeyCode::Down => DOWN,
                    KeyCode::Left => LEFT,
                    KeyCode::Right => RIGHT,
                    KeyCode::Enter => ENTER,
                    KeyCode::Esc => ESCAPE,
                    KeyCode::Backspace => BACKSPACE,
                    KeyCode::Tab | KeyCode::BackTab => TAB,
                    KeyCode::Home => HOME,
                    KeyCode::End => END,
                    KeyCode::PageUp => PAGE_UP,
                    KeyCode::PageDown => PAGE_DOWN,
                    KeyCode::Delete => DELETE,
                    KeyCode::Char(c) => i64::from(u32::from(c)),
                    _ => continue,
                };
                return code;
            }
            _ => continue,
        }
    }
}
fn deadline(ms: i64) -> Result<std::time::Instant, i64> {
    if !(1..=300000).contains(&ms) {
        return Err(BAD);
    }
    Ok(std::time::Instant::now() + std::time::Duration::from_millis(ms as u64))
}
pub(crate) fn terminal_key(stream: i64, timeout: i64) -> i64 {
    let end = match deadline(timeout) {
        Ok(v) => v,
        Err(c) => return c,
    };
    let _raw = match RawLease::acquire(stream) {
        Ok(v) => v,
        Err(c) => return c,
    };
    key_until(end)
}
pub(crate) fn terminal_menu(stream: i64, items: &str, selected: i64, timeout: i64) -> i64 {
    let end = match deadline(timeout) {
        Ok(v) => v,
        Err(c) => return c,
    };
    let rows: Vec<_> = items.lines().collect();
    if items.len() > 4096
        || rows.is_empty()
        || rows.len() > 20
        || selected < 0
        || selected as usize >= rows.len()
    {
        return BAD;
    }
    let _raw = match RawLease::acquire(stream) {
        Ok(v) => v,
        Err(c) => return c,
    };
    let _screen = match Screen::open(stream) {
        Ok(v) => v,
        Err(c) => return c,
    };
    let mut selected = selected as usize;
    loop {
        if terminal_action(stream, 0) < 0 {
            return IO;
        }
        let mut view = String::from("Choose an item (↑/↓, Enter, Esc)\r\n");
        for (i, row) in rows.iter().enumerate() {
            view.push_str(if i == selected { "> " } else { "  " });
            view.push_str(&fit(row, 60));
            view.push_str("\r\n");
        }
        if write(stream, view.as_bytes(), false, false) < 0 {
            return IO;
        }
        match key_until(end) {
            UP => selected = (selected + rows.len() - 1) % rows.len(),
            DOWN => selected = (selected + 1) % rows.len(),
            ENTER => return selected as i64,
            ESCAPE => return CANCELLED,
            n if n < 0 => return n,
            _ => {}
        }
    }
}
pub(crate) fn terminal_picker(stream: i64, initial: i64, timeout: i64) -> i64 {
    let end = match deadline(timeout) {
        Ok(v) => v,
        Err(c) => return c,
    };
    if !(RGB..=RGB + 0xffffff).contains(&initial) {
        return BAD;
    }
    let _raw = match RawLease::acquire(stream) {
        Ok(v) => v,
        Err(c) => return c,
    };
    let _screen = match Screen::open(stream) {
        Ok(v) => v,
        Err(c) => return c,
    };
    let raw = initial - RGB;
    let mut channels = [(raw >> 16) & 255, (raw >> 8) & 255, raw & 255];
    let mut active = 0;
    loop {
        if terminal_action(stream, 0) < 0 {
            return IO;
        }
        let header=format!("RGB picker — ↑/↓ channel, ←/→ value, Enter, Esc\r\n{} R {:3}\r\n{} G {:3}\r\n{} B {:3}\r\n",if active==0{">"}else{" "},channels[0],if active==1{">"}else{" "},channels[1],if active==2{">"}else{" "},channels[2]);
        if write(stream, header.as_bytes(), false, false) < 0 {
            return IO;
        }
        let value = rgb_value(channels[0], channels[1], channels[2]);
        let swatch = format!(
            " #{:02X}{:02X}{:02X} ",
            channels[0], channels[1], channels[2]
        );
        if terminal_paint(stream, &swatch, -1, value, 1) < 0 {
            return IO;
        }
        match key_until(end) {
            UP => active = (active + 2) % 3,
            DOWN | TAB => active = (active + 1) % 3,
            LEFT => channels[active] = (channels[active] - 1).max(0),
            RIGHT => channels[active] = (channels[active] + 1).min(255),
            ENTER => return value,
            ESCAPE => return CANCELLED,
            n if n < 0 => return n,
            _ => {}
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Terminal {
    pub stream: i64,
}
#[derive(Clone, Copy, Debug)]
pub struct Color {
    pub value: i64,
}
#[allow(non_snake_case)]
impl Color {
    pub fn rgb(r: i64, g: i64, b: i64) -> Self {
        Self {
            value: rgb_value(r, g, b),
        }
    }
    pub fn palette(index: i64) -> Self {
        Self {
            value: if (0..=255).contains(&index) {
                index
            } else {
                -2
            },
        }
    }
    pub fn default_color() -> Self {
        Self { value: -1 }
    }
    pub fn black() -> Self {
        Self::palette(0)
    }
    pub fn red() -> Self {
        Self::palette(9)
    }
    pub fn green() -> Self {
        Self::palette(10)
    }
    pub fn yellow() -> Self {
        Self::palette(11)
    }
    pub fn blue() -> Self {
        Self::palette(12)
    }
    pub fn magenta() -> Self {
        Self::palette(13)
    }
    pub fn cyan() -> Self {
        Self::palette(14)
    }
    pub fn white() -> Self {
        Self::palette(15)
    }
    pub fn gray() -> Self {
        Self::palette(8)
    }
    pub fn orange() -> Self {
        Self::rgb(255, 165, 0)
    }
    pub fn pink() -> Self {
        Self::rgb(255, 105, 180)
    }
    pub fn purple() -> Self {
        Self::rgb(128, 0, 128)
    }
    pub fn valid(&self) -> bool {
        valid_color(self.value)
    }
    pub fn code(&self) -> i64 {
        self.value
    }
    pub fn red_value(&self) -> i64 {
        if self.value >= RGB && self.value <= RGB + 0xffffff {
            ((self.value - RGB) >> 16) & 255
        } else {
            BAD
        }
    }
    pub fn green_value(&self) -> i64 {
        if self.value >= RGB && self.value <= RGB + 0xffffff {
            ((self.value - RGB) >> 8) & 255
        } else {
            BAD
        }
    }
    pub fn blue_value(&self) -> i64 {
        if self.value >= RGB && self.value <= RGB + 0xffffff {
            (self.value - RGB) & 255
        } else {
            BAD
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub foreground: i64,
    pub background: i64,
    pub flags: i64,
}
#[allow(non_snake_case)]
impl Style {
    pub fn plain() -> Self {
        Self {
            foreground: -1,
            background: -1,
            flags: 0,
        }
    }
    pub fn of(fg: Color, bg: Color, flags: i64) -> Self {
        Self {
            foreground: fg.value,
            background: bg.value,
            flags,
        }
    }
    pub fn text(color: Color) -> Self {
        Self::plain().fg(color)
    }
    pub fn fg(&self, color: Color) -> Self {
        Self {
            foreground: color.value,
            ..*self
        }
    }
    pub fn bg(&self, color: Color) -> Self {
        Self {
            background: color.value,
            ..*self
        }
    }
    pub fn valid(&self) -> bool {
        Color {
            value: self.foreground,
        }
        .valid()
            && Color {
                value: self.background,
            }
            .valid()
            && (0..=63).contains(&self.flags)
    }
    pub fn has(&self, bit: i64) -> bool {
        self.valid() && [1, 2, 4, 8, 16, 32].contains(&bit) && self.flags & bit != 0
    }
    pub fn without(&self, bit: i64) -> Self {
        Self {
            flags: if self.valid() && [1, 2, 4, 8, 16, 32].contains(&bit) {
                self.flags & !bit
            } else {
                -1
            },
            ..*self
        }
    }
    pub fn flag(&self, bit: i64) -> Self {
        Self {
            flags: if (0..=63).contains(&self.flags) && [1, 2, 4, 8, 16, 32].contains(&bit) {
                self.flags | bit
            } else {
                -1
            },
            ..*self
        }
    }
    pub fn bold(&self) -> Self {
        self.flag(1)
    }
    pub fn dim(&self) -> Self {
        self.flag(2)
    }
    pub fn italic(&self) -> Self {
        self.flag(4)
    }
    pub fn underline(&self) -> Self {
        self.flag(8)
    }
    pub fn reverse(&self) -> Self {
        self.flag(16)
    }
    pub fn strike(&self) -> Self {
        self.flag(32)
    }
    pub fn success() -> Self {
        Self::plain().fg(Color::green()).bold()
    }
    pub fn warning() -> Self {
        Self::plain().fg(Color::yellow()).bold()
    }
    pub fn error() -> Self {
        Self::plain().fg(Color::red()).bold()
    }
}
pub struct Key;
#[allow(non_snake_case)]
impl Key {
    pub fn up() -> i64 {
        UP
    }
    pub fn down() -> i64 {
        DOWN
    }
    pub fn left() -> i64 {
        LEFT
    }
    pub fn right() -> i64 {
        RIGHT
    }
    pub fn enter() -> i64 {
        ENTER
    }
    pub fn escape() -> i64 {
        ESCAPE
    }
    pub fn backspace() -> i64 {
        BACKSPACE
    }
    pub fn tab() -> i64 {
        TAB
    }
}
#[allow(non_snake_case)]
impl Terminal {
    pub fn stdout() -> Self {
        Self { stream: 1 }
    }
    pub fn stderr() -> Self {
        Self { stream: 2 }
    }
    pub fn is_tty(&self) -> bool {
        terminal_is_tty(self.stream) == 1
    }
    pub fn supports_color(&self) -> bool {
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
    pub fn write_line(&self, text: &str) -> i64 {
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
    pub fn clear_line(&self) -> i64 {
        terminal_action(self.stream, 1)
    }
    pub fn reset(&self) -> i64 {
        terminal_action(self.stream, 2)
    }
    pub fn hide_cursor(&self) -> i64 {
        terminal_action(self.stream, 3)
    }
    pub fn show_cursor(&self) -> i64 {
        terminal_action(self.stream, 4)
    }
    pub fn save_cursor(&self) -> i64 {
        terminal_action(self.stream, 5)
    }
    pub fn restore_cursor(&self) -> i64 {
        terminal_action(self.stream, 6)
    }
    pub fn alternate_screen(&self) -> i64 {
        terminal_action(self.stream, 7)
    }
    pub fn main_screen(&self) -> i64 {
        terminal_action(self.stream, 8)
    }
    pub fn begin_frame(&self) -> i64 {
        terminal_action(self.stream, 9)
    }
    pub fn end_frame(&self) -> i64 {
        terminal_action(self.stream, 10)
    }
    pub fn enable_mouse(&self) -> i64 {
        terminal_action(self.stream, 11)
    }
    pub fn disable_mouse(&self) -> i64 {
        terminal_action(self.stream, 12)
    }
    pub fn cursor_to(&self, row: i64, column: i64) -> i64 {
        terminal_cursor_to(self.stream, row, column)
    }
    pub fn cursor_move(&self, dx: i64, dy: i64) -> i64 {
        terminal_cursor_move(self.stream, dx, dy)
    }
    pub fn flush(&self) -> i64 {
        terminal_flush(self.stream)
    }
    pub fn paint(&self, text: &str, style: Style) -> i64 {
        terminal_paint(
            self.stream,
            text,
            style.foreground,
            style.background,
            style.flags,
        )
    }
    pub fn paint_line(&self, text: &str, style: Style) -> i64 {
        if !style.valid() {
            return BAD;
        }
        let code = self.paint(text, style);
        if code != 0 {
            return code;
        }
        self.write_line("")
    }
    pub fn rule(&self, width: i64, style: Style) -> i64 {
        if !(1..=240).contains(&width) || !style.valid() {
            return BAD;
        }
        self.paint_line(&"-".repeat(width as usize), style)
    }
    pub fn box_text(&self, text: &str, width: i64) -> i64 {
        terminal_widget(self.stream, 0, text, width, 0)
    }
    pub fn table(&self, rows: &str, width: i64) -> i64 {
        terminal_widget(self.stream, 1, rows, width, 0)
    }
    pub fn progress(&self, current: i64, total: i64, width: i64) -> i64 {
        terminal_progress(self.stream, current, total, width)
    }
    pub fn read_key(&self, timeout_ms: i64) -> i64 {
        terminal_key(self.stream, timeout_ms)
    }
    pub fn menu(&self, items: &str, selected: i64, timeout_ms: i64) -> i64 {
        terminal_menu(self.stream, items, selected, timeout_ms)
    }
    pub fn pick_color(&self, initial: Color, timeout_ms: i64) -> Color {
        let value = terminal_picker(self.stream, initial.value, timeout_ms);
        Color {
            value: if value == BAD { -2 } else { value },
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn a_kept_row_is_replayed_into_a_later_frame() {
        let open = || frame_state().open = Some((1, Vec::new()));
        open();
        assert_eq!(reuse_row(1, "row", 3), 0);
        assert_eq!(write(1, b"abc", false, false), 0);
        assert_eq!(keep_row(1), 0);
        open();
        assert_eq!(reuse_row(1, "row", 3), 1);
        assert_eq!(frame_state().open.take().unwrap().1, b"abc");
    }

    #[test]
    fn a_kept_row_can_be_replayed_on_another_row() {
        let mut out = Vec::new();
        move_rows(&mut out, b"\x1b[3;1Ha\x1b[0;38;5;1mb\x1b[3;12Hc", 2);
        assert_eq!(out, b"\x1b[5;1Ha\x1b[0;38;5;1mb\x1b[5;12Hc");
    }

    #[test]
    fn a_frame_sends_only_the_rows_that_changed() {
        let frame = |second: &str| {
            format!("\x1b[?25l\x1b[2J\x1b[H\x1b[1;1Htitle\x1b[2;1H\x1b[0;38;5;1m{second}\x1b[0m\x1b[2;3H\x1b[?25h")
        };
        let out = super::delta(frame("old").as_bytes(), frame("new").as_bytes()).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(out.contains("new") && !out.contains("title"));
        assert!(out.ends_with("\x1b[2;3H\x1b[?25h"));
        assert!(super::delta(b"no clear", frame("x").as_bytes()).is_none());
    }
    use super::*;
    #[test]
    fn control_characters_and_color_ranges() {
        assert_eq!(clean("x\x1b[2J\r\n"), "x\\u{1b}[2J\\r\n");
        assert_eq!(sgr(1 | 8).unwrap(), "\x1b[0;1;4");
        assert_eq!(terminal_styled(1, "text", 256, -1, 0), BAD);
        assert_eq!(terminal_styled(1, "", rgb_value(1, 2, 3), -1, 0), 0);
        assert_eq!(terminal_cursor_to(1, 0, 5), BAD);
    }
    #[test]
    fn rgb_background_palette_and_widgets_have_exact_bytes() {
        assert_eq!(
            styled_bytes("x", rgb_value(1, 2, 3), 17, 9, true).unwrap(),
            "\x1b[0;1;4;38;2;1;2;3;48;5;17mx\x1b[0m"
        );
        assert_eq!(
            styled_bytes("x", 9, rgb_value(10, 20, 30), 0, true).unwrap(),
            "\x1b[0;38;5;9;48;2;10;20;30mx\x1b[0m"
        );
        assert_eq!(
            styled_bytes("x\x1b", 9, rgb_value(10, 20, 30), 0, false).unwrap(),
            "x\\u{1b}"
        );
        assert!(!Color::rgb(256, 0, 0).valid());
        assert!(!Color::palette(-1).valid());
        assert_eq!(
            frame("猫\nx", 8).unwrap(),
            "┌──────┐\n│ 猫   │\n│ x    │\n└──────┘\n"
        );
        assert_eq!(
            table("A\tB\n1\t2", 9).unwrap(),
            "+---+---+\n|A  |B  |\n+---+---+\n|1  |2  |\n+---+---+\n"
        );
        assert_eq!(progress(1, 2, 6).unwrap(), "[===---] 50%");
        assert_eq!(progress(i64::MAX, i64::MAX, 5).unwrap(), "[=====] 100%");
        assert!(frame("x", 3).is_err());
        assert!(progress(-1, 2, 6).is_err());
    }
}

