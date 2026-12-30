//! SQL highlighting and completion inside Mikasa string literals.
//! Queries passed to `Db` (or that start with a SQL verb) get keyword,
//! string, number and comment tokens, plus table and column names parsed
//! from `CREATE TABLE` statements in the same file.

use tower_lsp::lsp_types::{
    CompletionItem, CompletionItemKind, InsertTextFormat, Position, SemanticToken,
};

use crate::docs::Document;
use mikasa_syntax::tokenizer::kind::TokenKind;

const ST_KEYWORD: u32 = 0;
const ST_NUMBER: u32 = 4;
const ST_STRING: u32 = 5;
const ST_COMMENT: u32 = 6;
const ST_VARIABLE: u32 = 3;

const KEYWORDS: &[&str] = &[
    "ADD",
    "ALL",
    "ALTER",
    "AND",
    "AS",
    "ASC",
    "BEGIN",
    "BETWEEN",
    "BY",
    "CASE",
    "CAST",
    "CHECK",
    "COLUMN",
    "COMMIT",
    "CONFLICT",
    "CONSTRAINT",
    "CREATE",
    "CROSS",
    "DEFAULT",
    "DELETE",
    "DESC",
    "DISTINCT",
    "DO",
    "DROP",
    "ELSE",
    "END",
    "ESCAPE",
    "EXCEPT",
    "EXISTS",
    "FALSE",
    "FOREIGN",
    "FROM",
    "FULL",
    "GROUP",
    "HAVING",
    "IF",
    "IN",
    "INDEX",
    "INNER",
    "INSERT",
    "INTERSECT",
    "INTO",
    "IS",
    "JOIN",
    "KEY",
    "LEFT",
    "LIKE",
    "LIMIT",
    "NOT",
    "NULL",
    "OFFSET",
    "ON",
    "OR",
    "ORDER",
    "OUTER",
    "PRIMARY",
    "PRAGMA",
    "REFERENCES",
    "REPLACE",
    "RETURNING",
    "RIGHT",
    "ROLLBACK",
    "SELECT",
    "SET",
    "TABLE",
    "THEN",
    "TRUE",
    "UNION",
    "UNIQUE",
    "UPDATE",
    "USING",
    "VALUES",
    "VIEW",
    "WHEN",
    "WHERE",
    "WITH",
];

const VERBS: &[&str] = &[
    "SELECT", "INSERT", "UPDATE", "DELETE", "CREATE", "WITH", "PRAGMA", "ALTER", "DROP", "REPLACE",
];

#[derive(Clone, Copy)]
struct SqlSpan {
    start: usize,
    end: usize,
}

/// Completions when the cursor sits inside a SQL string.
pub fn completions(doc: &Document, pos: Position) -> Option<Vec<CompletionItem>> {
    let byte = position_to_byte(&doc.text, pos)?;
    let span = sql_string_at(doc, byte)?;
    let source = doc.source();
    let inner = source.get(span.start..span.end)?;
    let cursor = byte.saturating_sub(span.start).min(inner.len());
    let prefix = ident_prefix(inner, cursor);
    let mut items = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for keyword in KEYWORDS {
        if keyword.starts_with(&prefix.to_ascii_uppercase()) && seen.insert(keyword.to_string()) {
            items.push(item(keyword, CompletionItemKind::KEYWORD, "SQL keyword"));
        }
    }
    for table in tables(doc.source()) {
        if table
            .to_ascii_uppercase()
            .starts_with(&prefix.to_ascii_uppercase())
            && seen.insert(table.clone())
        {
            items.push(item(&table, CompletionItemKind::CLASS, "SQL table"));
        }
        for column in columns(doc.source(), &table) {
            if column
                .to_ascii_uppercase()
                .starts_with(&prefix.to_ascii_uppercase())
                && seen.insert(format!("{table}.{column}"))
            {
                items.push(item(
                    &column,
                    CompletionItemKind::FIELD,
                    &format!("{table}.{column}"),
                ));
            }
        }
    }
    Some(items)
}

/// Extra semantic tokens for SQL inside string literals. Offsets are absolute
/// source bytes; the caller converts them into the delta encoding.
pub fn highlight(doc: &Document) -> Vec<(usize, usize, u32)> {
    let source = doc.source();
    let mut out = Vec::new();
    for span in sql_strings(doc) {
        let Some(inner) = source.get(span.start..span.end) else {
            continue;
        };
        for (start, end, kind) in tokens(inner) {
            out.push((span.start + start, span.start + end, kind));
        }
    }
    out
}

fn item(label: &str, kind: CompletionItemKind, detail: &str) -> CompletionItem {
    CompletionItem {
        label: label.to_string(),
        kind: Some(kind),
        detail: Some(detail.to_string()),
        insert_text: Some(label.to_string()),
        insert_text_format: Some(InsertTextFormat::PLAIN_TEXT),
        sort_text: Some(format!("0{label}")),
        ..CompletionItem::default()
    }
}

fn position_to_byte(rope: &ropey::Rope, pos: Position) -> Option<usize> {
    let line = pos.line as usize;
    if line >= rope.len_lines() {
        return None;
    }
    let line_start = rope.line_to_char(line);
    let col = pos.character as usize;
    let line_chars = rope.line(line).len_chars();
    Some(rope.char_to_byte(line_start + col.min(line_chars)))
}

fn ident_prefix(text: &str, cursor: usize) -> String {
    let bytes = text.as_bytes();
    let mut start = cursor.min(bytes.len());
    while start > 0 {
        let b = bytes[start - 1];
        if b.is_ascii_alphanumeric() || b == b'_' {
            start -= 1;
        } else {
            break;
        }
    }
    text.get(start..cursor.min(text.len()))
        .unwrap_or("")
        .to_string()
}

fn sql_string_at(doc: &Document, byte: usize) -> Option<SqlSpan> {
    sql_strings(doc)
        .into_iter()
        .find(|span| byte > span.start && byte <= span.end)
}

fn sql_strings(doc: &Document) -> Vec<SqlSpan> {
    let source = doc.source();
    let tokens = doc.lexemes();
    let mut out = Vec::new();
    for (i, (token, range)) in tokens.iter().enumerate() {
        if token.kind != TokenKind::String {
            continue;
        }
        let Some(raw) = source.get(range.start..range.end) else {
            continue;
        };
        let inner = unquote(raw);
        if inner.1 <= inner.0 {
            continue;
        }
        let body = &raw[inner.0..inner.1];
        if looks_like_sql(body) || db_call_before(tokens, i, source) {
            out.push(SqlSpan {
                start: range.start + inner.0,
                end: range.start + inner.1,
            });
        }
    }
    out
}

fn unquote(raw: &str) -> (usize, usize) {
    let bytes = raw.as_bytes();
    if bytes.len() >= 2
        && (bytes[0] == b'"' || bytes[0] == b'\'')
        && bytes[bytes.len() - 1] == bytes[0]
    {
        (1, bytes.len() - 1)
    } else {
        (0, bytes.len())
    }
}

fn looks_like_sql(body: &str) -> bool {
    let trimmed = body.trim_start();
    let word: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    VERBS.iter().any(|verb| *verb == word)
}

fn db_call_before(
    tokens: &[(
        mikasa_syntax::tokenizer::tokens::Token,
        std::ops::Range<usize>,
    )],
    index: usize,
    _source: &str,
) -> bool {
    let mut seen_paren = false;
    let mut i = index;
    while i > 0 {
        i -= 1;
        let kind = tokens[i].0.kind;
        if matches!(
            kind,
            TokenKind::Whitespace | TokenKind::Newline | TokenKind::Comment
        ) {
            continue;
        }
        let value = tokens[i].0.value.as_str();
        if !seen_paren {
            if value == "(" || kind == TokenKind::ParenthesesStart {
                seen_paren = true;
                continue;
            }
            if value == "," {
                continue;
            }
            return false;
        }
        if matches!(
            value,
            "exec" | "query_into" | "query" | "open_sqlite" | "open_postgres" | "open"
        ) {
            return true;
        }
        if value == "Db" || value == "::" {
            continue;
        }
        return false;
    }
    false
}

fn tokens(sql: &str) -> Vec<(usize, usize, u32)> {
    let bytes = sql.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'-' && i + 1 < bytes.len() && bytes[i + 1] == b'-' {
            let start = i;
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            out.push((start, i, ST_COMMENT));
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            out.push((start, i, ST_COMMENT));
            continue;
        }
        if b == b'\'' || b == b'"' {
            let quote = b;
            let start = i;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == quote {
                    if i + 1 < bytes.len() && bytes[i + 1] == quote {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push((start, i, ST_STRING));
            continue;
        }
        if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            out.push((start, i, ST_NUMBER));
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = sql[start..i].to_ascii_uppercase();
            let kind = if KEYWORDS.iter().any(|keyword| *keyword == word) {
                ST_KEYWORD
            } else {
                ST_VARIABLE
            };
            out.push((start, i, kind));
            continue;
        }
        i += 1;
    }
    out
}

fn tables(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let upper = source.to_ascii_uppercase();
    let mut search = 0;
    while let Some(at) = upper[search..].find("CREATE TABLE") {
        let start = search + at + "CREATE TABLE".len();
        let rest = source.get(start..).unwrap_or("");
        let name = rest
            .trim_start()
            .trim_start_matches("IF NOT EXISTS")
            .trim_start()
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
            .next()
            .unwrap_or("");
        if !name.is_empty() && !out.iter().any(|item| item == name) {
            out.push(name.to_string());
        }
        search = start;
    }
    out
}

fn columns(source: &str, table: &str) -> Vec<String> {
    let needle = "CREATE TABLE";
    let upper = source.to_ascii_uppercase();
    let table_upper = table.to_ascii_uppercase();
    let mut search = 0;
    while let Some(at) = upper[search..].find(needle) {
        let start = search + at + needle.len();
        let rest = source.get(start..).unwrap_or("");
        let trimmed = rest
            .trim_start()
            .trim_start_matches(|c: char| c.is_ascii_whitespace());
        let after_if = if trimmed.to_ascii_uppercase().starts_with("IF NOT EXISTS") {
            trimmed["IF NOT EXISTS".len()..].trim_start()
        } else {
            trimmed
        };
        if after_if.to_ascii_uppercase().starts_with(&table_upper) {
            if let Some(open) = after_if.find('(') {
                if let Some(close) = matching_paren(&after_if[open..]) {
                    return split_columns(&after_if[open + 1..open + close]);
                }
            }
        }
        search = start;
    }
    Vec::new()
}

fn matching_paren(text: &str) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in text.char_indices() {
        if c == '(' {
            depth += 1;
        } else if c == ')' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

fn split_columns(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in body.split(',') {
        let name = part
            .trim()
            .split(|c: char| c.is_ascii_whitespace() || c == '(')
            .next()
            .unwrap_or("")
            .trim_matches('"');
        let upper = name.to_ascii_uppercase();
        if name.is_empty()
            || matches!(
                upper.as_str(),
                "PRIMARY" | "FOREIGN" | "UNIQUE" | "CHECK" | "CONSTRAINT" | "KEY"
            )
        {
            continue;
        }
        out.push(name.to_string());
    }
    out
}

/// Convert absolute SQL spans into the LSP delta encoding, skipping tokens
/// that cross a line so the existing single-line rule stays intact.
pub fn encode(source: &str, spans: &[(usize, usize, u32)], tokens: &mut Vec<SemanticToken>) {
    let mut decoded = decode(tokens);
    for &(start, end, kind) in spans {
        if start >= end || end > source.len() {
            continue;
        }
        let Some((line, col, end_line, end_col)) = line_col(source, start, end) else {
            continue;
        };
        if line != end_line || end_col <= col {
            continue;
        }
        decoded.retain(|token| !(token.0 == line && token.1 <= col && token.1 + token.2 > col));
        decoded.push((line, col, end_col - col, kind));
    }
    decoded.sort_by_key(|token| (token.0, token.1));
    *tokens = encode_delta(&decoded);
}

fn decode(tokens: &[SemanticToken]) -> Vec<(u32, u32, u32, u32)> {
    let mut line = 0;
    let mut col = 0;
    let mut out = Vec::new();
    for token in tokens {
        line += token.delta_line;
        col = if token.delta_line == 0 {
            col + token.delta_start
        } else {
            token.delta_start
        };
        out.push((line, col, token.length, token.token_type));
    }
    out
}

fn encode_delta(tokens: &[(u32, u32, u32, u32)]) -> Vec<SemanticToken> {
    let mut prev_line = 0;
    let mut prev_col = 0;
    let mut out = Vec::new();
    for &(line, col, length, kind) in tokens {
        let delta_line = line - prev_line;
        let delta_start = if delta_line == 0 { col - prev_col } else { col };
        out.push(SemanticToken {
            delta_line,
            delta_start,
            length,
            token_type: kind,
            token_modifiers_bitset: 0,
        });
        prev_line = line;
        prev_col = col;
    }
    out
}

fn line_col(source: &str, start: usize, end: usize) -> Option<(u32, u32, u32, u32)> {
    let mut line = 0u32;
    let mut col = 0u32;
    let mut start_pos = None;
    let mut end_pos = None;
    for (i, c) in source.char_indices() {
        if i == start {
            start_pos = Some((line, col));
        }
        if i == end {
            end_pos = Some((line, col));
            break;
        }
        if c == '\n' {
            line += 1;
            col = 0;
        } else {
            col += c.len_utf16() as u32;
        }
    }
    if start == source.len() {
        start_pos = Some((line, col));
    }
    if end == source.len() {
        end_pos = Some((line, col));
    }
    let (sl, sc) = start_pos?;
    let (el, ec) = end_pos?;
    Some((sl, sc, el, ec))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docs::DocumentMap;
    use tower_lsp::lsp_types::Url;

    #[test]
    fn sql_completion_offers_keywords_tables_and_columns() {
        let docs = DocumentMap::default();
        let doc = docs.open(
            Url::parse("file:///sql.mika").unwrap(),
            "import { Db } from @db\nfunc void main() {\n    _e = Db::exec(1, \"CREATE TABLE records (k TEXT PRIMARY KEY, v TEXT NOT NULL)\", \"[]\")\n    _q = Db::query_into(1, \"SELECT  FROM records\", \"[]\", out)\n}\n"
                .into(),
            1,
        );
        let items = completions(&doc, Position::new(3, 35)).unwrap();
        assert!(items.iter().any(|item| item.label == "SELECT"));
        assert!(items.iter().any(|item| item.label == "records"));
        assert!(items.iter().any(|item| item.label == "k"));
        assert!(items.iter().any(|item| item.label == "v"));
    }

    #[test]
    fn sql_highlight_marks_keywords() {
        let docs = DocumentMap::default();
        let doc = docs.open(
            Url::parse("file:///sql.mika").unwrap(),
            "sql = \"SELECT k FROM records WHERE k = 1\"\n".into(),
            1,
        );
        let spans = highlight(&doc);
        assert!(spans.iter().any(|(_, _, kind)| *kind == ST_KEYWORD));
        assert!(spans.iter().any(|(_, _, kind)| *kind == ST_NUMBER));
    }
}
