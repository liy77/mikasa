use crate::ReportFormat;
use mikasa_syntax::{
    ast::Span,
    contracts::ClauseKind,
    expr::Stmt,
    program::{self, Item},
    tokenizer::{kind::TokenKind as K, tokenizer::Tokenizer, tokens::Token},
};
use serde::Serialize;
use std::{
    fmt::Write as _,
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    ops::Range,
    path::Path,
};

const MAX_BYTES: u64 = 256 * 1024;
const MAX_TOKENS: usize = 4096;
const MAX_DEPTH: usize = 64;
const MAX_OUTPUT: usize = 64 * 1024;
const SCOPE: &str = "top_level_free_functions";

#[derive(Serialize)]
struct Report {
    schema_version: u8,
    scope: &'static str,
    functions: Vec<Function>,
}

#[derive(Serialize)]
struct Function {
    name: String,
    signature: String,
    line: usize,
    column: usize,
    contracts: Vec<Clause>,
}

#[derive(Serialize)]
struct Clause {
    kind: &'static str,
    text: String,
}

struct Lexed {
    tokens: Vec<Token>,
    visible: Vec<Range<usize>>,
}

fn redirect(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT: reject junctions and even reparse
        // files that are not classified as symlinks by the standard library.
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}

fn regular_local(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    if let Some(std::path::Component::Prefix(prefix)) = path.components().next() {
        use std::path::Prefix;
        if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) {
            return Err("expected a local .mika file, not a network or device path".into());
        }
    }
    if path
        .extension()
        .and_then(|v| v.to_str())
        .is_none_or(|v| !v.eq_ignore_ascii_case("mika"))
    {
        return Err(
            "expected an explicit Mikasa language file (.mika), not a MocidaUI .mui file".into(),
        );
    }
    let metadata = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if redirect(&metadata) || !metadata.is_file() || metadata.len() > MAX_BYTES {
        return Err(
            "expected a regular .mika file (no final symlink or reparse point) of at most 256 KiB"
                .into(),
        );
    }
    Ok(())
}

pub(crate) fn read_source(path: &Path) -> Result<String, String> {
    regular_local(path)?;
    let file = File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err("expected an opened regular .mika file".into());
    }
    let mut source = String::new();
    file.take(MAX_BYTES + 1)
        .read_to_string(&mut source)
        .map_err(|e| e.to_string())?;
    if source.len() as u64 > MAX_BYTES {
        return Err("source exceeds the 256 KiB limit".into());
    }
    Ok(source)
}

fn line_col(source: &str, at: usize) -> (usize, usize) {
    let prefix = &source[..source.floor_char_boundary(at.min(source.len()))];
    let before = prefix.rsplit('\n').next().unwrap_or("");
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let column = before.trim_start_matches('\u{feff}').chars().count() + 1;
    (line, column)
}

fn error_at(source: &str, at: usize, message: &str) -> String {
    let (line, column) = line_col(source, at);
    format!("{line}:{column}: {message}")
}

fn lex(source: &str) -> Result<Lexed, String> {
    let mut tokens = Vec::new();
    let mut visible = Vec::new();
    let mut stack = Vec::new();
    let mut top = [("", 0); 4];
    let (source_tokens, lexer_error) = Tokenizer::source_tokens_with_error(source);
    for (mut token, range) in source_tokens {
        let text = source.get(range.clone()).unwrap_or("");
        let trivia = matches!(
            token.kind,
            K::Eof | K::Whitespace | K::Newline | K::Comment | K::DocComment
        ) || token.value.trim().is_empty();
        if !trivia {
            if visible.len() >= MAX_TOKENS {
                return Err(error_at(
                    source,
                    range.start,
                    "source exceeds the 4096-token limit",
                ));
            }
            if token.kind == K::Unknown || text.is_empty() {
                return Err(error_at(source, range.start, "unrecognized source token"));
            }
            if stack.is_empty()
                || (top[2].0 == "App" && top[3].0 == "(" && stack.len() == 1 && text == ")")
            {
                top.rotate_left(1);
                top[3] = (text, range.start);
                let leading = |byte| {
                    source.get(..byte).is_some_and(|prefix| {
                        prefix
                            .rsplit('\n')
                            .next()
                            .unwrap_or("")
                            .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                            .is_empty()
                    })
                };
                let app = top.map(|token| token.0) == ["App", "(", ")", "{"] && leading(top[0].1);
                let view = top[1].0 == "view"
                    && top[2]
                        .0
                        .chars()
                        .next()
                        .is_some_and(|c| c == '_' || c.is_alphabetic())
                    && text == "("
                    && leading(top[1].1);
                if app || view {
                    return Err(error_at(
                        source,
                        range.start,
                        "MocidaUI documents are not supported by inspect",
                    ));
                }
            }
            match token.kind {
                K::BraceStart => stack.push("}"),
                K::BracketStart => stack.push("]"),
                K::ParametersStart | K::ParenthesesStart => stack.push(")"),
                K::BraceEnd | K::BracketEnd | K::ParametersEnd | K::ParenthesesEnd
                    if stack.pop() != Some(text) =>
                {
                    return Err(error_at(source, range.start, "mismatched delimiters"));
                }
                _ => {}
            }
            if stack.len() > MAX_DEPTH {
                return Err(error_at(
                    source,
                    range.start,
                    "source exceeds the 64-level delimiter limit",
                ));
            }
            visible.push(range.clone());
        }
        if !matches!(token.kind, K::DocComment) {
            if let Some(location) = &mut token.location_data {
                location.range = (range.start, range.end);
            }
            tokens.push(token);
        }
    }
    if !stack.is_empty() {
        return Err(error_at(source, source.len(), "unclosed delimiter"));
    }
    if let Some(error) = lexer_error {
        // The legacy message may include character-oriented Origin/Line
        // details which are not the same as the byte-accurate source ranges.
        let first_line = error.lines().next().unwrap_or("invalid source");
        return Err(format!(
            "lexer: {}",
            safe_text(&first_line.chars().take(160).collect::<String>())
        ));
    }
    Ok(Lexed { tokens, visible })
}

/// Check local-source bounds before handing it to a recursive AST consumer.
pub(crate) fn check_source_limits(source: &str) -> Result<(), String> {
    let lexed = lex(source)?;
    if lexed.tokens.iter().any(|token| {
        matches!(
            token.data,
            mikasa_syntax::tokenizer::tokens::Data::Interpolation { .. }
        )
    }) {
        return Err("cannot map interpolated expressions to original source bytes".into());
    }
    Ok(())
}

fn safe_text(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    for c in value.chars() {
        if c.is_control()
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            text.extend(c.escape_default());
        } else {
            text.push(c);
        }
    }
    text
}

// Preserve token spelling and adjacency, not raw trivia: comments and leading
// indentation aren't part of the signature or clause and can contain arbitrary text.
fn excerpt(source: &str, visible: &[Range<usize>], region: Range<usize>) -> String {
    let start = visible.partition_point(|range| range.start < region.start);
    let mut previous = None;
    let mut text = String::new();
    for range in visible[start..]
        .iter()
        .take_while(|range| range.end <= region.end)
    {
        if previous.is_some_and(|end| end < range.start) {
            text.push(' ');
        }
        if let Some(value) = source.get(range.clone()) {
            text.push_str(&safe_text(value));
        }
        previous = Some(range.end);
    }
    text
}

fn start_with_modifiers(source: &str, visible: &[Range<usize>], span: Span) -> usize {
    let mut first = span.start as usize;
    let index = visible.partition_point(|range| range.start < first);
    for previous in visible[..index].iter().rev().take(2) {
        if source
            .get(previous.end..first)
            .is_none_or(|gap| gap.contains('\n'))
            || !matches!(
                source.get(previous.clone()),
                Some("pub" | "public" | "unsafe")
            )
        {
            break;
        }
        first = previous.start;
    }
    first
}

fn inspect_source(source: &str, selected: Option<&str>) -> Result<Report, String> {
    let Lexed { tokens, visible } = lex(source)?;
    let program = program::parse_tokenized(source, tokens);
    if let Some(error) = program.errors.first() {
        let message = safe_text(&error.message.chars().take(160).collect::<String>());
        return Err(error_at(source, error.span.start as usize, &message));
    }
    let mut functions = Vec::new();
    for item in program.items {
        let (name, span, body) = match item {
            Item::Function {
                name, span, body, ..
            }
            | Item::GenericFunction {
                name, span, body, ..
            } => (name, span, body),
            _ => continue,
        };
        let start = start_with_modifiers(source, &visible, span);
        let body_at = body.span.start as usize;
        let rest = source.get(body_at..span.end as usize).unwrap_or_default();
        if body_at < start || !(rest.starts_with('{') || rest.starts_with("=>")) {
            return Err(error_at(
                source,
                start,
                "expected a recognizable function body delimiter",
            ));
        }
        if selected.is_some_and(|selected| selected != name) {
            continue;
        }
        let (end, contracts) = match body.stmts.first() {
            Some(Stmt::Contracts { clauses, .. }) => {
                let first = clauses.first().ok_or("empty contract metadata")?;
                let list = clauses
                    .iter()
                    .map(|clause| Clause {
                        kind: match clause.kind {
                            ClauseKind::Requires => "requires",
                            ClauseKind::Ensures => "ensures",
                            ClauseKind::Ghost(_) => "ghost",
                        },
                        text: excerpt(
                            source,
                            &visible,
                            clause.span.start as usize..clause.span.end as usize,
                        ),
                    })
                    .collect();
                (first.span.start as usize, list)
            }
            _ => (body_at, Vec::new()),
        };
        if !(start..=body_at).contains(&end) {
            return Err(error_at(
                source,
                start,
                "cannot identify the function header",
            ));
        }
        let signature = excerpt(source, &visible, start..end);
        if signature.is_empty() {
            return Err(error_at(
                source,
                start,
                "cannot read the function signature",
            ));
        }
        let (line, column) = line_col(source, start);
        functions.push(Function {
            name,
            signature,
            line,
            column,
            contracts,
        });
    }
    if selected.is_some() && functions.len() != 1 {
        return Err(format!(
            "expected exactly one matching top-level free function, found {}",
            functions.len()
        ));
    }
    Ok(Report {
        schema_version: 1,
        scope: SCOPE,
        functions,
    })
}

fn render(report: &Report, format: ReportFormat) -> Result<Vec<u8>, String> {
    let mut output = if format == ReportFormat::Compact {
        let rows: Vec<_> = report
            .functions
            .iter()
            .map(|f| {
                let clauses: Vec<_> = f.contracts.iter().map(|c| (c.kind, &c.text)).collect();
                (&f.name, &f.signature, f.line, f.column, clauses)
            })
            .collect();
        serde_json::to_vec(&("mi1", rows)).map_err(|e| e.to_string())?
    } else if format == ReportFormat::Json {
        serde_json::to_vec(report).map_err(|error| error.to_string())?
    } else {
        let n = report.functions.len();
        let mut text =
            format!("inspect: {n} top-level free function(s) in this file (syntax only)\n");
        for function in &report.functions {
            writeln!(
                text,
                "{}:{} {}",
                function.line, function.column, function.signature
            )
            .unwrap();
            for clause in &function.contracts {
                writeln!(text, "  {}", clause.text).unwrap();
            }
        }
        text.pop(); // a single final newline is appended for both formats
        text.into_bytes()
    };
    output.push(b'\n');
    if output.len() > MAX_OUTPUT {
        return Err("summary exceeds 64 KiB; select a single function with --function".into());
    }
    Ok(output)
}

pub(crate) fn run(path: &Path, selected: Option<&str>, format: ReportFormat) -> i32 {
    let result = read_source(path).and_then(|source| {
        // Long expression chains can recurse in the shared parser without
        // delimiters. Bounds above limit the work, and the isolated in-process
        // stack avoids depending on the caller's (small on Windows) stack.
        let selected = selected.map(str::to_owned);
        let worker = std::thread::Builder::new()
            .stack_size(16 * 1024 * 1024)
            .spawn(move || {
                inspect_source(&source, selected.as_deref())
                    .and_then(|report| render(&report, format))
            })
            .map_err(|error| error.to_string())?;
        worker
            .join()
            .map_err(|_| "inspection parser failed".to_owned())?
    });
    match result {
        Ok(output) => match io::stdout().lock().write_all(&output) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("inspect: {error}");
                2
            }
        },
        Err(error) => {
            eprintln!("inspect: {error}");
            2
        }
    }
}
