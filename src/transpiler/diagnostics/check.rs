//! `mikasa check` — fast static analysis (parse + lints), no cargo/rustc.
//!
//! Like `cargo clippy` for Mikasa: syntax errors, deprecations, unused
//! functions, unresolved imports, MUI parse errors. Exit 1 on errors (and on
//! warnings when `--deny-warnings`).
//!
//! Opt into the heavy Rust verifier with `--miri` / `--no-miri` (transpiles +
//! isolated nightly under `~/.astra/rustup`).

use std::collections::HashMap;
use std::fs;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

use mikasa_syntax::ast::Span;
use mikasa_syntax::program::{self, Item};

use crate::transpiler::diagnostics::pretty;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Severity {
    Error,
    Warning,
}

struct Diag {
    severity: Severity,
    path: String,
    line: usize,
    col: usize,
    message: String,
}

/// Fast check: parse + lints, no compile. `deny_warnings` → warnings also fail.
pub fn run_fast_check(paths: &[String], deny_warnings: bool) -> i32 {
    run_fast_check_at(paths, deny_warnings, Path::new("./dist/rust"))
}

pub fn run_fast_check_at(paths: &[String], deny_warnings: bool, build_dir: &Path) -> i32 {
    crate::transpiler::build::configuration::set_build_root(build_dir);
    let mut files: Vec<String> = Vec::new();
    for p in paths {
        collect(Path::new(p), &mut files);
    }
    if files.is_empty() {
        pretty::warn("no Mikasa / MocidaUI files found to check");
        return 0;
    }

    let mut diags: Vec<Diag> = Vec::new();
    for f in &files {
        check_file(f, &mut diags);
    }

    let mut errors = 0usize;
    let mut warnings = 0usize;
    let mut preview = std::io::stderr().is_terminal().then(PreviewFile::default);
    for d in &diags {
        emit(d, preview.as_mut());
        match d.severity {
            Severity::Error => errors += 1,
            Severity::Warning => warnings += 1,
        }
    }

    if errors == 0 && warnings == 0 {
        pretty::ok(&format!(
            "check passed — {} file(s), no issues",
            files.len()
        ));
        return 0;
    }

    eprintln!();
    if errors > 0 {
        pretty::fail(&format!(
            "check: {errors} error(s), {warnings} warning(s) in {} file(s)",
            files.len()
        ));
    } else {
        pretty::warn(&format!(
            "check: {warnings} warning(s) in {} file(s)",
            files.len()
        ));
    }

    if errors > 0 || (deny_warnings && warnings > 0) {
        1
    } else {
        0
    }
}

fn check_file(path: &str, diags: &mut Vec<Diag>) {
    let src = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            diags.push(Diag {
                severity: Severity::Error,
                path: path.to_string(),
                line: 1,
                col: 1,
                message: format!("could not read file: {e}"),
            });
            return;
        }
    };

    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if let Some(w) = mikasa_syntax::ext::deprecation_warning(&ext) {
        diags.push(Diag {
            severity: Severity::Warning,
            path: path.to_string(),
            line: 1,
            col: 1,
            message: w,
        });
    }

    if mikasa_syntax::ext::is_mui(&ext) || mikasa_syntax::ext::is_mui_legacy(&ext) {
        check_mui(path, &src, diags);
        return;
    }

    let misspelled = mikasa_syntax::spelling::check(&src);
    if !misspelled.is_empty() {
        let lines = SourceLines::new(&src);
        diags.extend(misspelled.into_iter().map(|one| {
            let (line, col) = lines.locate(one.span.start as usize);
            Diag {
                severity: Severity::Error,
                path: path.to_owned(),
                line,
                col,
                message: one.message,
            }
        }));
        return;
    }

    let file = Path::new(path);
    let selected = crate::transpiler::build::configuration::with_target(
        Path::new("./dist/rust"),
        |target| -> Result<_, String> {
            let (selected, deprecations) = target.select_mikasa_for_check(file, &src)?;
            let lines = SourceLines::new(&src);
            for warning in deprecations {
                let (line, col) = lines.locate(warning.span.start as usize);
                diags.push(Diag {
                    severity: Severity::Warning,
                    path: path.to_owned(),
                    line,
                    col,
                    message: warning.message,
                });
            }
            // Check opted-in contracts on the same selected textual call graph
            // as build. Keep offsets from the entry file for ordinary linting.
            if (selected.contains('#') && selected.contains("needs"))
                || selected.contains("import(")
            {
                crate::transpiler::build::configuration::source_text(
                    target,
                    file,
                    &selected,
                    &mut crate::transpiler::source::interop::CargoImports::default(),
                )?;
            }
            match mikasa_syntax::capabilities::strip_declarations(&selected)
                .map_err(|e| format!("{path}: {e}"))?
                .0
            {
                std::borrow::Cow::Owned(checked) => Ok(std::borrow::Cow::Owned(checked)),
                std::borrow::Cow::Borrowed(_) => Ok(selected),
            }
        },
    );
    match selected {
        Ok(src) if mikasa_syntax::ext::source_is_mui(&src) => check_mui(path, &src, diags),
        Ok(src) => check_mika(path, &src, diags),
        Err(message) => diags.push(Diag {
            severity: Severity::Error,
            path: path.to_string(),
            line: 1,
            col: 1,
            message,
        }),
    }
}

fn check_mui(path: &str, src: &str, diags: &mut Vec<Diag>) {
    let doc = mui_syntax::parse(src);
    if doc.errors.is_empty() {
        return;
    }
    let lines = SourceLines::new(src);
    for e in &doc.errors {
        let (line, col) = lines.locate(e.span.start as usize);
        diags.push(Diag {
            severity: Severity::Error,
            path: path.to_string(),
            line,
            col,
            message: e.message.clone(),
        });
    }
}

fn check_mika(path: &str, src: &str, diags: &mut Vec<Diag>) {
    let lines = SourceLines::new(src);
    let macro_expansion = mikasa_syntax::macros::expand_source(src).ok();
    let original_span = |span: Span| {
        macro_expansion
            .as_ref()
            .map_or(span, |expansion| expansion.original_span(span))
    };
    let prog = program::parse_diagnostics(src);
    for e in &prog.errors {
        let (line, col) = lines.locate(e.span.start as usize);
        diags.push(Diag {
            severity: Severity::Error,
            path: path.to_string(),
            line,
            col,
            message: e.message.clone(),
        });
    }

    // Duplicate top-level function names.
    let mut seen: HashMap<&str, Span> = HashMap::new();
    let mut fn_names: Vec<(&str, Span)> = Vec::new();
    for item in &prog.items {
        if let Item::Function { name, span, .. } = item {
            let exported = is_exported(&prog.source, *span);
            let span = original_span(*span);
            // Other modules call a `pub` function; not seeing a call here says nothing.
            if !exported {
                fn_names.push((name.as_str(), span));
            }
            if let Some(prev) = seen.insert(name.as_str(), span) {
                let (line, col) = lines.locate(span.start as usize);
                let (pline, _) = lines.locate(prev.start as usize);
                diags.push(Diag {
                    severity: Severity::Error,
                    path: path.to_string(),
                    line,
                    col,
                    message: format!("duplicate function `{name}` — also defined at line {pline}"),
                });
            }
        }
        if let Item::Import {
            path: mod_path,
            span,
            kind,
        } = item
        {
            if *kind == program::ImportKind::File {
                let base = Path::new(path).parent().unwrap_or_else(|| Path::new("."));
                if let Err(message) =
                    mikasa_syntax::file_import::resolve_import_path(base, mod_path)
                {
                    let (line, col) = lines.locate(original_span(*span).start as usize);
                    diags.push(Diag {
                        severity: Severity::Error,
                        path: path.to_string(),
                        line,
                        col,
                        message,
                    });
                }
            } else {
                // Program imports retain stable module identities. Recover the
                // source spelling only to apply reserved-namespace diagnostics.
                let declaration = prog
                    .source
                    .get(span.start as usize..span.end as usize)
                    .unwrap_or("");
                let written = declaration
                    .split_whitespace()
                    .last()
                    .unwrap_or(mod_path.as_str());
                check_import(path, &lines, mod_path, written, original_span(*span), diags);
                let explicit = declaration
                    .split_whitespace()
                    .any(|word| word.starts_with('@'));
                if explicit {
                    let names: Vec<&str> = match kind {
                        program::ImportKind::Items(names) => {
                            names.iter().map(String::as_str).collect()
                        }
                        program::ImportKind::AliasedItems(bindings) => {
                            bindings.iter().map(|b| b.name.as_str()).collect()
                        }
                        _ => vec![],
                    };
                    if let Some(lib) = mikasa_syntax::builtin_catalog::get(mod_path) {
                        for name in names {
                            if let Some(message) = lib.missing_export(name) {
                                let start = declaration.find(name).unwrap_or(0);
                                let at = span.start + start as u32;
                                let (line, col) = lines.locate(
                                    original_span(Span::new(at, at + name.len() as u32)).start
                                        as usize,
                                );
                                diags.push(Diag {
                                    severity: if lib.closed_exports {
                                        Severity::Error
                                    } else {
                                        Severity::Warning
                                    },
                                    path: path.to_string(),
                                    line,
                                    col,
                                    message: format!("{message} in `{mod_path}`"),
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    for hint in mikasa_syntax::analyze::analyze_program(&prog) {
        let arity = hint.message.contains(" argument(s), got ");
        if arity || hint.message.contains("did you mean") {
            let (line, col) = lines.locate(original_span(hint.span).start as usize);
            diags.push(Diag {
                severity: if arity {
                    Severity::Error
                } else {
                    Severity::Warning
                },
                path: path.to_string(),
                line,
                col,
                message: hint.message,
            });
        }
    }

    // Count all candidate identifiers (and braces) in one pass.
    let mut counts: HashMap<&[u8], u8> = fn_names
        .iter()
        .filter(|(name, _)| *name != "main" && !name.starts_with('_'))
        .map(|(name, _)| (name.as_bytes(), 0))
        .collect();
    let (opens, closes) = inspect_source(&prog.source, &mut counts);
    for (name, span) in fn_names {
        if counts.get(name.as_bytes()).is_some_and(|&n| n <= 1) {
            let (line, col) = lines.locate(span.start as usize);
            diags.push(Diag {
                severity: Severity::Warning,
                path: path.to_string(),
                line,
                col,
                message: format!(
                    "function `{name}` is never used — prefix with `_` if intentional"
                ),
            });
        }
    }

    // Brace balance (quick structural hint when the parser recovered).
    if opens != closes {
        diags.push(Diag {
            severity: Severity::Error,
            path: path.to_string(),
            line: 1,
            col: 1,
            message: format!("unbalanced braces: {opens} `{{` vs {closes} `}}`"),
        });
    }
}

fn check_import(
    file: &str,
    lines: &SourceLines<'_>,
    module: &str,
    written: &str,
    span: Span,
    diags: &mut Vec<Diag>,
) {
    let module = module.trim().trim_matches('"');
    if module.is_empty()
        || (module.starts_with('@') && mikasa_syntax::builtin_imports::resolve(module).is_none())
    {
        return;
    }
    let sibling = || {
        let name = written.trim().trim_matches(['"', '\'']);
        let dir = Path::new(file).parent().unwrap_or_else(|| Path::new("."));
        ["mika", "crs", "rs", "mui"]
            .iter()
            .any(|ext| dir.join(format!("{name}.{ext}")).is_file())
    };
    if mikasa_syntax::builtin_imports::is_bare_utility(written) && !sibling() {
        if let Some(message) = mikasa_syntax::builtin_imports::bare_message(written) {
            let (line, col) = lines.locate(span.start as usize);
            diags.push(Diag {
                severity: Severity::Error,
                path: file.to_string(),
                line,
                col,
                message,
            });
            return;
        }
    }
    if is_missing_file(module, file) {
        let (line, col) = lines.locate(span.start as usize);
        diags.push(Diag {
            severity: Severity::Error,
            path: file.to_string(),
            line,
            col,
            message: format!("import `{module}`: file not found"),
        });
        return;
    }
    if is_known_module(module, file) {
        return;
    }
    let (line, col) = lines.locate(span.start as usize);
    diags.push(Diag {
        severity: Severity::Warning,
        path: file.to_string(),
        line,
        col,
        message: format!(
            "import `{module}` not found — no sibling \
             `.mika`/`.crs`/`.rs`, and not in properties.kson. Try `mikasa install {module}`."
        ),
    });
}

/// An import spelled as a file of the project that is not there; `run` and
/// `build` refuse it.
fn is_missing_file(module: &str, from_file: &str) -> bool {
    let path = Path::new(module);
    let spelled = match path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) => ext == "rs" || mikasa_syntax::ext::is_source(ext),
        None => module.starts_with("./") || module.starts_with("../"),
    };
    if !spelled {
        return false;
    }
    let at = Path::new(from_file)
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(path);
    !at.is_file()
        && !at.join("Cargo.toml").is_file()
        && !["mika", "crs", "rs"]
            .iter()
            .any(|ext| at.with_extension(ext).is_file())
}

fn is_known_module(module: &str, from_file: &str) -> bool {
    if matches!(
        module,
        "std" | "core" | "alloc" | "crate" | "super" | "self"
    ) || mikasa_syntax::builtin_imports::bundled_module(module).is_some()
    {
        return true;
    }
    // Path-style / crate:: imports are left alone.
    if module.contains('/') || module.contains('\\') || module.contains("::") {
        return true;
    }
    is_local_module(module, from_file)
}

fn is_local_module(module: &str, from_file: &str) -> bool {
    let module = module.trim().trim_matches(['"', '\'']);
    let dir = Path::new(from_file)
        .parent()
        .unwrap_or_else(|| Path::new("."));
    if (module.starts_with("./") || module.starts_with("../"))
        && dir.join(module).join("Cargo.toml").is_file()
    {
        return true;
    }
    for ext in ["mika", "crs", "rs", "mui"] {
        if dir.join(format!("{module}.{ext}")).is_file() {
            return true;
        }
    }
    // properties.kson deps (best-effort, no full parse).
    if let Some(root) = find_project_root(dir) {
        if let Ok(kson) = fs::read_to_string(root.join("properties.kson")) {
            // crude: look for the crate name as a key-ish token
            if kson.contains(module) {
                return true;
            }
        }
    }
    false
}

fn find_project_root(start: &Path) -> Option<PathBuf> {
    let mut cur = start.to_path_buf();
    loop {
        if cur.join("properties.kson").is_file() || cur.join("Cargo.toml").is_file() {
            return Some(cur);
        }
        if !cur.pop() {
            return None;
        }
    }
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_exported(source: &str, span: Span) -> bool {
    let Some(before) = source.get(..span.start as usize) else {
        return false;
    };
    let line = before.rfind('\n').map_or(0, |at| at + 1);
    let head = source[line..].trim_start();
    head.starts_with("pub ") || head.starts_with("public ")
}

fn inspect_source(src: &str, counts: &mut HashMap<&[u8], u8>) -> (usize, usize) {
    let mut opens = 0;
    let mut closes = 0;
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() {
                    match b[i] {
                        b'\\' => i += 2,
                        b'"' => {
                            i += 1;
                            break;
                        }
                        _ => i += 1,
                    }
                }
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(b.len());
            }
            b'{' => {
                opens += 1;
                i += 1;
            }
            b'}' => {
                closes += 1;
                i += 1;
            }
            c if (is_ident_byte(c) || !c.is_ascii()) && !counts.is_empty() => {
                let start = i;
                // Fast byte-based ASCII handling; decode only extended
                // identifier bytes, never string/comment payload.
                while i < b.len() {
                    if is_ident_byte(b[i]) {
                        i += 1;
                    } else if !b[i].is_ascii() {
                        let ch = src[i..].chars().next().unwrap();
                        if ch.is_alphanumeric() {
                            i += ch.len_utf8();
                        } else {
                            if i == start {
                                i += ch.len_utf8();
                            }
                            break;
                        }
                    } else {
                        break;
                    }
                }
                if let Some(amount) = counts.get_mut(&b[start..i]) {
                    *amount = (*amount + 1).min(2);
                }
            }
            _ => i += 1,
        }
    }
    (opens, closes)
}

struct SourceLines<'src> {
    source: &'src str,
    starts: Vec<usize>,
    ascii: bool,
}

impl<'src> SourceLines<'src> {
    fn new(source: &'src str) -> Self {
        let mut starts = vec![0];
        starts.extend(source.match_indices('\n').map(|(i, _)| i + 1));
        Self {
            source,
            starts,
            ascii: source.is_ascii(),
        }
    }

    fn locate(&self, offset: usize) -> (usize, usize) {
        let offset = offset.min(self.source.len());
        let line = self.starts.partition_point(|&start| start <= offset);
        let start = self.starts[line - 1];
        if self.ascii {
            return (line, offset - start + 1);
        }
        // Parser offsets may point into a multibyte character; count that
        // character once, as the former char_indices scan did.
        let mut end = offset;
        while !self.source.is_char_boundary(end) {
            end += 1;
        }
        (line, self.source[start..end].chars().count() + 1)
    }
}

// The optional terminal preview never opens a source on a redirected stream,
// and holds only the current file (up to 1 MiB) even for recursive checks.
#[derive(Default)]
struct PreviewFile {
    path: String,
    source: String,
    starts: Vec<usize>,
}

impl PreviewFile {
    fn line(&mut self, path: &str, line: usize) -> Option<&str> {
        const LIMIT: u64 = 1024 * 1024;
        if self.path != path {
            path.clone_into(&mut self.path);
            self.source.clear();
            self.starts.clear();
            if let Ok(file) = fs::File::open(path) {
                if file
                    .take(LIMIT + 1)
                    .read_to_string(&mut self.source)
                    .is_ok()
                    && self.source.len() as u64 <= LIMIT
                {
                    self.starts.push(0);
                    self.starts
                        .extend(self.source.match_indices('\n').map(|(i, _)| i + 1));
                }
            }
        }
        let i = line.checked_sub(1)?;
        let start = *self.starts.get(i)?;
        let end = self.starts.get(i + 1).copied().unwrap_or(self.source.len());
        Some(self.source[start..end].trim_end_matches(['\r', '\n']))
    }
}

fn preview_line(line: &str, column: usize) -> (String, Option<usize>) {
    const WIDTH: usize = 104;
    let column = column.saturating_sub(1);
    let start = column.saturating_sub(WIDTH / 2);
    let mut shown = if start == 0 {
        String::new()
    } else {
        "...".into()
    };
    let mut caret = shown.len();
    let mut accurate = true;
    let mut count = start;
    for (i, ch) in line.chars().enumerate().skip(start) {
        if i - start == WIDTH {
            shown.push_str("...");
            break;
        }
        count = i + 1;
        if ch == '\t' {
            shown.push_str("    ");
            if i < column {
                caret += 4;
            }
        } else {
            // Never replay source control bytes or bidirectional formatting
            // controls into the user's terminal.
            let ch = if ch.is_control()
                || matches!(ch, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            {
                '?'
            } else {
                ch
            };
            shown.push(ch);
            if i < column {
                caret += 1;
                // Wide and combining characters vary by terminal. In that
                // case omit a misleading caret; the source location remains.
                accurate &= ch.is_ascii();
            }
        }
    }
    (shown, (accurate && column <= count).then_some(caret))
}

fn emit(d: &Diag, preview: Option<&mut PreviewFile>) {
    let warning = d.severity == Severity::Warning;
    if warning {
        astra_vm::terminal::warning(&d.message);
    } else {
        astra_vm::terminal::error("error", &d.message);
    }
    astra_vm::terminal::detail(format_args!("  --> {}:{}:{}", d.path, d.line, d.col));
    if let Some(line) = preview.and_then(|file| file.line(&d.path, d.line)) {
        let (source, caret) = preview_line(line, d.col);
        let width = d.line.to_string().len();
        eprintln!("  {:width$} |", "");
        eprintln!("  {} | {source}", d.line);
        if let Some(caret) = caret {
            eprintln!(
                "  {:width$} | {:caret$}{}",
                "",
                "",
                pretty::stderr_emphasis("^", warning)
            );
        }
    }
}

fn collect(path: &Path, out: &mut Vec<String>) {
    if path.is_file() {
        if let Some(s) = path.to_str() {
            if is_checkable(s) {
                out.push(s.to_string());
            }
        }
        return;
    }
    if path.is_dir() {
        for entry in walkdir::WalkDir::new(path)
            .follow_links(true)
            .into_iter()
            .filter_entry(|e| {
                !matches!(
                    e.file_name().to_str(),
                    Some("dist") | Some("target") | Some(".git") | Some("node_modules")
                )
            })
            .filter_map(Result::ok)
            .filter(|e| e.path().is_file())
        {
            if let Some(s) = entry.path().to_str() {
                if is_checkable(s) {
                    out.push(s.to_string());
                }
            }
        }
    }
}

fn is_checkable(path: &str) -> bool {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    mikasa_syntax::ext::is_source(&ext)
        || mikasa_syntax::ext::is_mui(&ext)
        || mikasa_syntax::ext::is_mui_legacy(&ext)
}

// ── Heavy path: transpile + rustc/Miri (`mikasa check --miri`) ───────────────

/// Directory of Astra's isolated rustup (does not touch the user's rustup).
fn astra_rustup_home() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home).join(".astra").join("rustup")
}

fn rustup_available() -> bool {
    Command::new("rustup")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Ensures nightly + `miri` component in the isolated rustup. Idempotent: only
/// downloads on first run. Returns the toolchain name to use (`nightly`).
pub fn ensure_miri() -> Result<String, String> {
    if !rustup_available() {
        return Err(
            "the checker uses rustup (the standard Rust installer), which is not in PATH.\n\
             Install it once from https://rustup.rs and try again."
                .into(),
        );
    }
    let home = astra_rustup_home();
    let _ = std::fs::create_dir_all(&home);

    eprintln!("mikasa check --miri: ensuring verification toolchain (nightly + miri)…");
    let r = Command::new("rustup")
        .env("RUSTUP_HOME", &home)
        .args(["toolchain", "install", "nightly", "--profile", "minimal"])
        .status()
        .map_err(|e| format!("failed to run rustup: {e}"))?;
    if !r.success() {
        return Err("could not install the nightly toolchain".into());
    }
    let r = Command::new("rustup")
        .env("RUSTUP_HOME", &home)
        .args(["component", "add", "miri", "--toolchain", "nightly"])
        .status()
        .map_err(|e| format!("failed to add miri: {e}"))?;
    if !r.success() {
        return Err("could not add the miri component".into());
    }
    Ok("nightly".into())
}

/// Runs verification on the already-transpiled crate in `dist/rust/`.
/// `no_miri = true` runs only `cargo +nightly check` (type + borrow), without Miri.
pub fn run_miri_check(no_miri: bool) -> i32 {
    run_miri_check_at(no_miri, Path::new("./dist/rust"))
}

pub fn run_miri_check_at(no_miri: bool, build_dir: &Path) -> i32 {
    let toolchain = match ensure_miri() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("mikasa check --miri: {e}");
            return 1;
        }
    };
    let home = astra_rustup_home();
    let mut cmd = Command::new("cargo");
    cmd.arg(format!("+{toolchain}"));
    if no_miri {
        cmd.arg("check");
    } else {
        cmd.arg("miri").arg("run");
    }
    if let Ok(target) = std::env::var("CFORGE_TARGET") {
        cmd.args(["--target", &target]);
    }
    cmd.current_dir(build_dir)
        .env("RUSTUP_HOME", &home)
        .stdin(std::process::Stdio::inherit())
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit());
    match cmd.status() {
        Ok(s) if s.success() => {
            eprintln!("mikasa check --miri: OK — passed the Rust verifier");
            0
        }
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            eprintln!("mikasa check --miri: failed to run the verifier: {e}");
            1
        }
    }
}

/// Back-compat alias used by older call sites.
pub fn run_check(no_miri: bool) -> i32 {
    run_miri_check(no_miri)
}
