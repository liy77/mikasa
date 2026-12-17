//! Terminal styling shared by the Mikasa CLI: a branded accent,
//! box-drawn banner, status glyphs, and a spinner for long-running steps.
//!
//! Output degrades to plain ASCII when stdout is not a
//! TTY or `NO_COLOR` is set.

use std::collections::BTreeMap;
use std::io::{IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use colored::Colorize;

/// Mikasa accent (matches `_pretty.py`'s 256-colour 208).
fn mikasa(s: &str) -> String {
    if color() {
        s.truecolor(255, 135, 0).bold().to_string()
    } else {
        s.to_string()
    }
}

fn dim(s: &str) -> String {
    if color() {
        s.truecolor(150, 150, 150).to_string()
    } else {
        s.to_string()
    }
}

/// Style each stream independently: stderr may be redirected while stdout is interactive.
fn color() -> bool {
    astra_vm::terminal::use_color(std::io::stdout().is_terminal())
}

pub(crate) fn stderr_color() -> bool {
    astra_vm::terminal::use_color(std::io::stderr().is_terminal())
}

fn style(s: &str, sgr: &str, enabled: bool) -> String {
    if enabled {
        format!("\x1b[{sgr}m{s}\x1b[0m")
    } else {
        s.to_owned()
    }
}

pub(crate) fn stderr_emphasis(s: &str, warning: bool) -> String {
    style(s, if warning { "1;33" } else { "1;31" }, stderr_color())
}

pub(crate) fn emphasis(s: &str) -> String {
    style(s, "1", color())
}

pub(crate) fn field(label: &str, value: impl std::fmt::Display) {
    astra_vm::terminal::success(format!("{label}: {value}"));
}

/// True when stdout is an interactive terminal (animations + ANSI allowed).
pub fn is_tty() -> bool {
    color()
}

fn unicode() -> bool {
    // Best-effort: assume UTF-8 on a TTY; mikasa already prints emoji elsewhere.
    std::io::stdout().is_terminal()
}

/// A boxed banner: title with an optional subtitle, framed in mikasa.
pub fn banner(title: &str, subtitle: &str) {
    let (tl, tr, bl, br, h, v) = if unicode() {
        ("╭", "╮", "╰", "╯", "─", "│")
    } else {
        ("+", "+", "+", "+", "-", "|")
    };
    let inner = title.len().max(subtitle.len()) + 2;
    let bar = h.repeat(inner);
    println!("{}", mikasa(&format!("{tl}{bar}{tr}")));
    println!(
        "{} {} {}",
        mikasa(v),
        pad(&mikasa(title), inner - 1),
        mikasa(v)
    );
    if !subtitle.is_empty() {
        println!(
            "{} {} {}",
            mikasa(v),
            pad(&dim(subtitle), inner - 1),
            mikasa(v)
        );
    }
    println!("{}", mikasa(&format!("{bl}{bar}{br}")));
}

fn pad(s: &str, _width: usize) -> String {
    // Padding by display width is approximate (ANSI codes inflate len); keep it
    // simple — the box doesn't need to be pixel-perfect.
    s.to_string()
}

/// The mikasa arrow glyph, for inline use (e.g. "▸ name v1.2").
pub fn arrow() -> String {
    mikasa(if unicode() { "▸" } else { ">" })
}

/// A section heading (▸ mikasa).
pub fn head(msg: &str) {
    println!("{} {}", arrow(), emphasis(msg));
}

/// A sub-step (· dim).
pub fn step(msg: &str) {
    let g = if unicode() { "·" } else { "-" };
    println!("  {} {}", dim(g), msg);
}

/// Success line (✔ green).
pub fn ok(msg: &str) {
    let g = if unicode() { "✔" } else { "+" };
    println!("{} {}", style(g, "1;32", color()), msg);
}

/// Warning line (! yellow).
pub fn warn(msg: &str) {
    println!("{} {}", style("!", "1;33", color()), msg);
}

/// Failure line (✗ red).
pub fn fail(msg: &str) {
    let g = if std::io::stderr().is_terminal() {
        "✗"
    } else {
        "x"
    };
    eprintln!("{} {}", stderr_emphasis(g, false), msg);
}

// ---- file tree ----

#[derive(Default)]
struct TreeNode {
    children: BTreeMap<String, TreeNode>,
}

/// Print a file tree under `label`. `paths` are display paths (relative to the
/// project) using `/` or `\` separators; common directories are merged into
/// branches with `├─ / └─ / │` connectors.
pub fn tree(label: &str, paths: &[String]) {
    head(label);
    let mut root = TreeNode::default();
    for p in paths {
        let mut node = &mut root;
        for part in p.split(['/', '\\']).filter(|s| !s.is_empty()) {
            node = node.children.entry(part.to_string()).or_default();
        }
    }
    render_tree(&root, "");
}

fn render_tree(node: &TreeNode, prefix: &str) {
    let (tee, ell, bar) = if unicode() {
        ("├─ ", "└─ ", "│  ")
    } else {
        ("|- ", "`- ", "|  ")
    };
    let n = node.children.len();
    for (i, (name, child)) in node.children.iter().enumerate() {
        let last = i == n - 1;
        let connector = if last { ell } else { tee };
        let is_dir = !child.children.is_empty();
        let shown = if is_dir {
            mikasa(&format!("{name}/"))
        } else {
            name.clone()
        };
        println!("  {}{}{}", dim(prefix), dim(connector), shown);
        let next = format!("{prefix}{}", if last { "   " } else { bar });
        render_tree(child, &next);
    }
}

// ---- progress bar (determinate) ----

/// A determinate progress bar for a step with a known count (downloading N
/// dependencies, writing N files). On a non-TTY it prints discrete `· item`
/// lines instead of animating, so logs stay readable.
pub struct ProgressBar {
    total: usize,
    label: String,
    animated: bool,
    width: usize,
}

impl ProgressBar {
    pub fn new(total: usize, label: &str) -> Self {
        Self {
            total: total.max(1),
            label: label.to_string(),
            animated: color(),
            width: 22,
        }
    }

    /// Redraw the bar at `current`/total with the current `item` shown.
    pub fn set(&self, current: usize, item: &str) {
        let cur = current.min(self.total);
        if !self.animated {
            // Non-TTY: one line per item so logs are clean.
            if !item.is_empty() {
                println!(
                    "  {} {} ({}/{})",
                    dim(if unicode() { "·" } else { "-" }),
                    item,
                    cur,
                    self.total
                );
            }
            return;
        }
        let filled = self.width * cur / self.total;
        let bar = format!("{}{}", "█".repeat(filled), "░".repeat(self.width - filled));
        let bar = if color() {
            bar.truecolor(255, 135, 0).to_string()
        } else {
            bar
        };
        print!(
            "\r\x1b[2K{} [{}] {}/{}  {}",
            self.label,
            bar,
            cur,
            self.total,
            dim(item)
        );
        let _ = std::io::stdout().flush();
    }

    /// Finish: clear the bar and print a success line.
    pub fn finish(self, msg: &str) {
        if self.animated {
            print!("\r\x1b[2K");
            let _ = std::io::stdout().flush();
        }
        ok(msg);
    }
}

/// An animated spinner for a long-running step. Drop it (or call `done`) to
/// stop. On a non-TTY it just prints the label once and animates nothing, so
/// logs and CI stay clean.
pub struct Spinner {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    /// Live label, updatable mid-spin via [`Spinner::set`] (e.g. the crate
    /// currently compiling), read by the animation thread each frame.
    label: Arc<Mutex<String>>,
    animated: bool,
}

impl Spinner {
    /// Start spinning with `label`.
    pub fn start(label: &str) -> Self {
        let animated = color();
        let label = Arc::new(Mutex::new(label.to_string()));
        if !animated {
            if let Ok(l) = label.lock() {
                println!("  {} {}", dim(if unicode() { "·" } else { "-" }), *l);
            }
            return Self {
                stop: Arc::new(AtomicBool::new(true)),
                handle: None,
                label,
                animated,
            };
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stop_t = stop.clone();
        let label_t = label.clone();
        let handle = std::thread::spawn(move || {
            let frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
            let mut i = 0usize;
            while !stop_t.load(Ordering::Relaxed) {
                let f = frames[i % frames.len()];
                let text = label_t.lock().map(|s| s.clone()).unwrap_or_default();
                // `\x1b[2K` clears the line so a shorter label leaves no tail.
                print!("\r\x1b[2K{} {} ", f.truecolor(255, 135, 0), text);
                let _ = std::io::stdout().flush();
                i += 1;
                std::thread::sleep(Duration::from_millis(80));
            }
        });
        Self {
            stop,
            handle: Some(handle),
            label,
            animated,
        }
    }

    /// Update the spinner's label while it spins (e.g. the current crate).
    pub fn set(&self, label: &str) {
        if let Ok(mut l) = self.label.lock() {
            *l = label.to_string();
        }
    }

    /// A clonable handle to the live label, so another thread (e.g. one reading
    /// `cargo`'s output) can update what the spinner shows.
    pub fn label_handle(&self) -> Arc<Mutex<String>> {
        self.label.clone()
    }

    fn stop_thread(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        if self.animated {
            // Clear the spinner line.
            print!("\r\x1b[2K");
            let _ = std::io::stdout().flush();
        }
    }

    /// Stop and replace the spinner with a success line.
    pub fn done(mut self, msg: &str) {
        self.stop_thread();
        ok(msg);
    }

    /// Stop and replace the spinner with a failure line.
    pub fn fail(mut self, msg: &str) {
        self.stop_thread();
        fail(msg);
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        // Make sure the thread is stopped even if neither done/fail was called.
        if self.handle.is_some() {
            self.stop_thread();
            // Leave the label as a plain step so the user still sees what ran.
            if let Ok(l) = self.label.lock() {
                step(&l);
            }
        }
    }
}

// ---- live cargo build progress ----

/// Shared state for [`BuildProgress`], updated by cargo stdout/stderr reader threads.
#[derive(Default)]
pub(crate) struct BuildProgressState {
    pub done: usize,
    pub total: Option<usize>,
    pub started: usize,
    pub active: Vec<String>,
    pub status: String,
    pub errors: usize,
    pub build_failed: bool,
}

/// Animated cargo build progress bar + spinner + active crate list + elapsed timer.
/// Falls back to concise discrete log lines when stdout is not a TTY.
pub(crate) struct BuildProgress {
    animation: Option<BuildAnimation>,
    started_at: std::time::Instant,
}

struct BuildAnimation {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
    state: Arc<Mutex<BuildProgressState>>,
}

impl BuildProgress {
    pub(crate) fn start(initial_status: &str, animated: bool) -> Self {
        let started_at = std::time::Instant::now();
        if !animated {
            step(initial_status);
            return Self {
                animation: None,
                started_at,
            };
        }

        let state = Arc::new(Mutex::new(BuildProgressState {
            status: initial_status.to_owned(),
            ..Default::default()
        }));

        let stop = Arc::new(AtomicBool::new(false));
        let stop_t = stop.clone();
        let state_t = state.clone();
        let handle = std::thread::spawn(move || {
            let frames = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
            let mut i = 0usize;
            while !stop_t.load(Ordering::Relaxed) {
                let f = frames[i % frames.len()];
                let line = if let Ok(s) = state_t.lock() {
                    format_progress_line(f, &s, started_at.elapsed())
                } else {
                    String::new()
                };
                print!("\r\x1b[2K{line}");
                let _ = std::io::stdout().flush();
                i += 1;
                std::thread::sleep(Duration::from_millis(80));
            }
        });

        Self {
            animation: Some(BuildAnimation {
                stop,
                handle,
                state,
            }),
            started_at,
        }
    }

    pub(crate) fn state_handle(&self) -> Option<Arc<Mutex<BuildProgressState>>> {
        self.animation.as_ref().map(|a| a.state.clone())
    }

    fn stop_thread(&mut self) {
        if let Some(animation) = self.animation.take() {
            animation.stop.store(true, Ordering::Relaxed);
            let _ = animation.handle.join();
            print!("\r\x1b[2K");
            let _ = std::io::stdout().flush();
        }
    }

    pub fn done(mut self, msg: &str) {
        let elapsed = format_elapsed(self.started_at.elapsed());
        self.stop_thread();
        ok(&format!("{msg} {}", dim(&format!("({elapsed})"))));
    }

    pub fn fail(mut self, msg: &str) {
        let elapsed = format_elapsed(self.started_at.elapsed());
        self.stop_thread();
        fail(&format!("{msg} {}", dim(&format!("({elapsed})"))));
    }
}

impl Drop for BuildProgress {
    fn drop(&mut self) {
        self.stop_thread();
    }
}

fn format_elapsed(d: Duration) -> String {
    let secs = d.as_secs();
    if secs < 60 {
        if secs < 10 && d.subsec_millis() >= 100 && secs > 0 {
            format!("{:.1}s", d.as_secs_f64())
        } else {
            format!("{secs}s")
        }
    } else {
        format!("{}m{:02}s", secs / 60, secs % 60)
    }
}

fn format_progress_line(frame: &str, s: &BuildProgressState, elapsed: Duration) -> String {
    let spin = if s.build_failed || s.errors > 0 {
        frame.red().bold().to_string()
    } else {
        frame.truecolor(255, 135, 0).to_string()
    };

    let denom = s.total.unwrap_or(s.started).max(s.done);
    let bar_part = if denom > 0 {
        let width = 18usize;
        let cur = s.done.min(denom);
        let filled = width * cur / denom;
        let bar = format!("{}{}", "█".repeat(filled), "░".repeat(width - filled));
        let colored_bar = if s.build_failed || s.errors > 0 {
            bar.red().to_string()
        } else {
            bar.truecolor(255, 135, 0).to_string()
        };
        format!("[{colored_bar}] {cur}/{denom} ")
    } else {
        String::new()
    };

    let detail = if s.build_failed {
        "build failed, waiting for other jobs".red().to_string()
    } else if !s.active.is_empty() {
        let shown: Vec<&str> = s.active.iter().take(2).map(String::as_str).collect();
        let extra = if s.active.len() > 2 {
            format!(" +{}", s.active.len() - 2)
        } else {
            String::new()
        };
        format!("compiling {}{}", shown.join(", "), dim(&extra))
    } else if !s.status.is_empty() {
        s.status.clone()
    } else {
        "building".to_string()
    };

    let err_part = if s.errors > 0 {
        format!(" {}", format!("✗ {} err", s.errors).red().bold())
    } else {
        String::new()
    };

    let time_part = dim(&format!("({})", format_elapsed(elapsed)));
    format!("{spin} {bar_part}{detail}{err_part} {time_part}")
}
