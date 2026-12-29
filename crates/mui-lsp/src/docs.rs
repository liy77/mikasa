//! Per-URI document store: text buffer + cached MUI parse.
//!
//! The `Backend` owns one of these and refreshes it on every `didOpen` /
//! `didChange`. The whole file is re-parsed on each change — `mui-syntax` is
//! cheap, and these files are small.

use std::sync::Arc;

use dashmap::DashMap;
use mui_syntax::ast::Document as MuiDocument;
use ropey::Rope;
use tower_lsp::lsp_types::{Position, Range, Url};

use mikasa_syntax::ast::Span;

#[derive(Default)]
pub struct DocumentMap {
    docs: DashMap<Url, Arc<Document>>,
}

pub struct Document {
    pub source: String,
    /// `source` with comments and string contents blanked.
    pub code: String,
    pub hidden: Vec<(usize, usize)>,
    pub text: Rope,
    pub parsed: MuiDocument,
    /// A `.mika` file that shares this server with the Mikasa one.
    pub shared: bool,
}

impl Document {
    pub fn new(text: String) -> Self {
        Self::with_mode(text, false)
    }

    fn with_mode(text: String, shared: bool) -> Self {
        // A parser panic must not take the server down.
        let parsed = if shared && !declares_ui(&text) {
            mui_syntax::parse("")
        } else {
            std::panic::catch_unwind(|| mui_syntax::parse(&text))
                .unwrap_or_else(|_| mui_syntax::parse(""))
        };
        let (code, hidden) = mask(&text);
        Self {
            text: Rope::from_str(&text),
            source: text,
            code,
            hidden,
            parsed,
            shared,
        }
    }

    /// The whole document text (for regex-style scans).
    pub fn full_text(&self) -> &str {
        &self.source
    }

    /// Whether `byte` lies inside a comment or a string literal.
    pub fn is_hidden(&self, byte: usize) -> bool {
        let i = self.hidden.partition_point(|&(_, end)| end < byte);
        self.hidden
            .get(i)
            .is_some_and(|&(start, end)| start <= byte && byte <= end)
    }

    /// Byte-offset span → LSP `Range` (UTF-16 line/character per the spec).
    pub fn span_to_range(&self, span: Span) -> Range {
        let (start, end) = if span.start <= span.end {
            (span.start, span.end)
        } else {
            (span.end, span.start)
        };
        Range {
            start: self.byte_to_position(start as usize),
            end: self.byte_to_position(end as usize),
        }
    }

    /// Byte offset of an LSP position (UTF-8 byte index into the buffer).
    pub fn position_to_byte(&self, pos: Position) -> usize {
        let line = (pos.line as usize).min(self.text.len_lines().saturating_sub(1));
        let line_slice = self.text.line(line);
        let units = line_slice.len_utf16_cu();
        let unit = (pos.character as usize).min(units);
        let ch = line_slice.utf16_cu_to_char(unit);
        self.text.char_to_byte(self.text.line_to_char(line) + ch)
    }

    fn byte_to_position(&self, byte: usize) -> Position {
        let byte = byte.min(self.text.len_bytes());
        let char_idx = self.text.byte_to_char(byte);
        let line = self.text.char_to_line(char_idx);
        let line_start = self.text.char_to_utf16_cu(self.text.line_to_char(line));
        Position {
            line: line as u32,
            character: (self.text.char_to_utf16_cu(char_idx) - line_start) as u32,
        }
    }
}

/// Blanks comments and string contents, keeping every byte offset.
fn mask(text: &str) -> (String, Vec<(usize, usize)>) {
    let bytes = text.as_bytes();
    let mut out = bytes.to_vec();
    let mut hidden = Vec::new();
    let mut i = 0;
    let mut blank = |from: usize, to: usize, end: usize| {
        hidden.push((from, end));
        for b in &mut out[from..to] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
    };
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                let end = bytes[i..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .map_or(bytes.len(), |n| i + n);
                blank(i, end, end);
                i = end;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                let end = text[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |n| i + 2 + n + 2);
                blank(i, end, end.saturating_sub(1));
                i = end;
            }
            b'"' => {
                let mut j = i + 1;
                while j < bytes.len() && bytes[j] != b'"' {
                    j += if bytes[j] == b'\\' { 2 } else { 1 };
                }
                let end = j.min(bytes.len());
                blank(i + 1, end, end);
                i = (j + 1).min(bytes.len());
            }
            _ => i += 1,
        }
    }
    (
        String::from_utf8(out).unwrap_or_else(|_| text.to_owned()),
        hidden,
    )
}

/// Whether a `.mika` source declares a MocidaUI document.
pub fn declares_ui(text: &str) -> bool {
    text.lines().any(|line| {
        let line = line.strip_prefix("pub ").unwrap_or(line);
        line.starts_with("App(")
            || line.starts_with("App{")
            || line.starts_with("App {")
            || line.strip_prefix("view ").is_some_and(|rest| {
                let name: &str = rest
                    .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .next()
                    .unwrap_or("");
                name.chars().next().is_some_and(char::is_uppercase)
                    && rest[name.len()..].trim_start().starts_with(['(', '{', '<'])
            })
    })
}

impl DocumentMap {
    pub fn open(&self, uri: Url, text: String, shared: bool) {
        if shared && !declares_ui(&text) {
            self.docs.remove(&uri);
            return;
        }
        self.docs
            .insert(uri, Arc::new(Document::with_mode(text, shared)));
    }

    pub fn change(&self, uri: &Url, text: String) {
        let shared = match self.docs.get(uri) {
            Some(doc) => doc.shared,
            None => is_mikasa_path(uri),
        };
        self.open(uri.clone(), text, shared);
    }

    pub fn close(&self, uri: &Url) {
        self.docs.remove(uri);
    }

    pub fn get(&self, uri: &Url) -> Option<Arc<Document>> {
        self.docs.get(uri).map(|doc| Arc::clone(&doc))
    }
}

pub fn is_mikasa_path(uri: &Url) -> bool {
    let path = uri.path().to_ascii_lowercase();
    path.ends_with(".mika") || path.ends_with(".crs")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ui_documents_are_shared_with_mikasa() {
        assert!(declares_ui("import x from y\nview Main() {\n}\n"));
        assert!(declares_ui("App() {\n  title: \"x\"\n}\n"));
        assert!(!declares_ui("func view(x: int) {}\n// view Main()\n"));
    }

    #[test]
    fn positions_count_utf16_units() {
        let doc = Document::new("\"🚀\" x".into());
        assert_eq!(doc.position_to_byte(Position::new(0, 5)), 7);
        assert_eq!(doc.span_to_range(Span::new(7, 8)).start.character, 5);
    }
}
