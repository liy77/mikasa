//! Document store: per-URI text buffer + cached parse.
//!
//! `Backend` owns one of these and updates it on every `didOpen` /
//! `didChange`. Re-tokenizes the whole document on each change — fine for
//! files under a few thousand lines; incremental tokenization is a future
//! optimization.

use dashmap::DashMap;
use mikasa_syntax::ast::{ParsedFile, Span};
use ropey::Rope;
use tower_lsp::lsp_types::{Position, Range, TextDocumentContentChangeEvent, Url};

#[derive(Default)]
pub struct DocumentMap {
    docs: DashMap<Url, Document>,
}

pub struct Document {
    pub text: Rope,
    pub parsed: ParsedFile,
}

impl Document {
    fn new(text: String) -> Self {
        let parsed = mikasa_syntax::ast::parse(&text);
        Self {
            text: Rope::from_str(&text),
            parsed,
        }
    }

    /// Convert a byte-offset span into an LSP `Range` (line/character pair,
    /// UTF-16 code units per spec).
    pub fn span_to_range(&self, span: Span) -> Range {
        Range {
            start: self.byte_to_position(span.start as usize),
            end: self.byte_to_position(span.end as usize),
        }
    }

    pub fn byte_to_position_pub(&self, byte: usize) -> Position {
        self.byte_to_position(byte)
    }

    fn byte_to_position(&self, byte: usize) -> Position {
        let byte = byte.min(self.text.len_bytes());
        let char_idx = self.text.byte_to_char(byte);
        let line = self.text.char_to_line(char_idx);
        let line_start_char = self.text.line_to_char(line);
        let character: usize = self
            .text
            .slice(line_start_char..char_idx)
            .chars()
            .map(char::len_utf16)
            .sum();
        Position {
            line: line as u32,
            character: character as u32,
        }
    }

    fn position_to_char(&self, pos: Position) -> usize {
        let line = (pos.line as usize).min(self.text.len_lines().saturating_sub(1));
        let start = self.text.line_to_char(line);
        let mut utf16 = 0usize;
        let mut chars = 0usize;
        for ch in self.text.line(line).chars() {
            let next = utf16 + ch.len_utf16();
            if next > pos.character as usize {
                break;
            }
            utf16 = next;
            chars += 1;
        }
        start + chars
    }

    fn apply_change(&mut self, change: TextDocumentContentChangeEvent) {
        if let Some(range) = change.range {
            let start = self.position_to_char(range.start);
            let end = self.position_to_char(range.end);
            if start <= end {
                self.text.remove(start..end);
                self.text.insert(start, &change.text);
            }
        } else {
            self.text = Rope::from_str(&change.text);
        }
    }

    fn reparse(&mut self) {
        self.parsed = mikasa_syntax::ast::parse(&self.text.to_string());
    }
}

impl DocumentMap {
    pub fn open(&self, uri: Url, text: String) {
        self.docs.insert(uri, Document::new(text));
    }

    pub fn change(&self, uri: &Url, changes: Vec<TextDocumentContentChangeEvent>) {
        if let Some(mut entry) = self.docs.get_mut(uri) {
            for change in changes {
                entry.apply_change(change);
            }
            entry.reparse();
        } else {
            let mut doc = Document::new(String::new());
            for change in changes {
                doc.apply_change(change);
            }
            doc.reparse();
            self.docs.insert(uri.clone(), doc);
        }
    }

    pub fn close(&self, uri: &Url) {
        self.docs.remove(uri);
    }

    pub fn get(&self, uri: &Url) -> Option<dashmap::mapref::one::Ref<'_, Url, Document>> {
        self.docs.get(uri)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_use_utf16_units() {
        let doc = Document::new("a😀b\n".into());
        assert_eq!(
            doc.byte_to_position(5),
            Position {
                line: 0,
                character: 3
            }
        );
        assert_eq!(
            doc.position_to_char(Position {
                line: 0,
                character: 3
            }),
            2
        );
    }

    #[test]
    fn applies_all_incremental_changes_in_order() {
        let mut doc = Document::new("a😀b".into());
        let edit = |start, end, text: &str| TextDocumentContentChangeEvent {
            range: Some(Range {
                start: Position {
                    line: 0,
                    character: start,
                },
                end: Position {
                    line: 0,
                    character: end,
                },
            }),
            range_length: None,
            text: text.into(),
        };
        doc.apply_change(edit(1, 3, "x"));
        doc.apply_change(edit(2, 3, "y"));
        assert_eq!(doc.text.to_string(), "axy");
    }
}
