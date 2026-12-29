use crate::{tokenizer::tokens::*, ConsumedTrait};

use super::{kind::TokenKind, tokens::Token};
use crate::utils::Consumed;
use once_cell::sync::Lazy;
use regex::Regex;

/// Remove `/* ... */` block comments from `source`, leaving everything else
/// (including embedded newlines) intact so subsequent tokenization keeps the
/// same line numbers. Block comments inside string literals are preserved.
/// Block comments do not nest in Mikasa, mirroring Rust's older rules — the
/// first `*/` ends the comment.
fn strip_block_comments(source: &str, preserve_offsets: bool) -> (String, Option<usize>) {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.char_indices().peekable();
    let mut in_string = false;
    let mut escape = false;
    let mut unclosed_comment = None;

    while let Some((at, c)) = chars.next() {
        if in_string {
            out.push(c);
            if escape {
                escape = false;
            } else if c == '\\' {
                escape = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }

        // Raw literals can contain unescaped quotes and comment openers. The
        // source-range mode must not mistake either for source structure.
        if preserve_offsets && matches!(c, 'r' | 'b') {
            if let Some(end) = raw_string_end(source.as_bytes(), at) {
                out.push_str(&source[at..end]);
                while chars.peek().is_some_and(|(i, _)| *i < end) {
                    chars.next();
                }
                continue;
            }
        }

        if c == '"' {
            in_string = true;
            out.push(c);
            continue;
        }

        // Line comment `// …`: copy it verbatim to end of line. A `/*` that
        // appears INSIDE a line comment (e.g. a glob path like `ui/*.mui` in a
        // doc comment) must NOT open a block comment — without this guard the
        // scan ran to the next `*/`/EOF and silently swallowed real code after
        // the comment (a `view` after such a line vanished -> "no view").
        if c == '/' && chars.peek().is_some_and(|(_, c)| *c == '/') {
            out.push(c);
            out.push('/'); // the second '/'
            chars.next();
            for (_, next) in chars.by_ref() {
                out.push(next);
                if next == '\n' {
                    break;
                }
            }
            continue;
        }

        if c == '/' && chars.peek().is_some_and(|(_, c)| *c == '*') {
            chars.next(); // consume `*`
            if preserve_offsets {
                out.push_str("  ");
            }
            // Skip until matching `*/`, preserving any newlines so token
            // location data stays aligned with the source file.
            let mut prev = '\0';
            let mut closed = false;
            for (_, next) in chars.by_ref() {
                if next == '\n' || (preserve_offsets && next == '\r') {
                    out.push(next);
                } else if preserve_offsets {
                    out.extend(std::iter::repeat_n(' ', next.len_utf8()));
                }
                if prev == '*' && next == '/' {
                    closed = true;
                    break;
                }
                prev = next;
            }
            if !closed {
                unclosed_comment = Some(at);
            }
            continue;
        }

        out.push(c);
    }

    (out, unclosed_comment)
}

fn raw_string_end(bytes: &[u8], at: usize) -> Option<usize> {
    if at > 0
        && (bytes[at - 1].is_ascii_alphanumeric() || matches!(bytes[at - 1], b'_' | 128..=255))
    {
        return None;
    }
    let r = at + usize::from(bytes[at] == b'b');
    if bytes.get(r) != Some(&b'r') {
        return None;
    }
    let mut body = r + 1;
    while bytes.get(body) == Some(&b'#') {
        body += 1;
    }
    if bytes.get(body) != Some(&b'"') {
        return None;
    }
    let hashes = body - (r + 1);
    let mut i = body + 1;
    while let Some(offset) = memchr::memchr(b'"', &bytes[i..]) {
        i += offset;
        if bytes
            .get(i + 1..i + 1 + hashes)
            .is_some_and(|s| s.iter().all(|&b| b == b'#'))
        {
            return Some(i + 1 + hashes);
        }
        i += 1;
    }
    Some(bytes.len())
}

// An attribute can span lines and contain strings with literal brackets.
// Block comments have already been masked by the caller in source-range mode.
fn attribute_end(bytes: &[u8], at: usize) -> Option<usize> {
    if !bytes.get(at..)?.starts_with(b"#[") {
        return None;
    }
    let mut i = at + 2;
    let mut nesting = 1usize;
    while i < bytes.len() {
        match bytes[i] {
            b'r' | b'b' if raw_string_end(bytes, i).is_some() => {
                i = raw_string_end(bytes, i)?;
                continue;
            }
            b'\'' | b'"' => {
                let quote = bytes[i];
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                if i >= bytes.len() {
                    return None;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'[' => nesting += 1,
            b']' => {
                nesting -= 1;
                if nesting == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

pub(super) type EndToken = Token;

impl EndToken {
    pub fn new_end(kind: TokenKind, value: String, length: usize, data: Data) -> Self {
        Self {
            kind,
            value,
            length,
            data,
            generated: false,
            struct_brace: false,
            origin: None,
            location_data: None,
        }
    }
}

// Operator categories + boolean literals now live in the shared lexicon so the
// tokenizer, the transpiler's type conversion, and the typed expression AST all
// read one definition (see crate::lexicon). The iteration ORDER/strategy in
// symbol_token (compound -> compare -> arithmetic -> range with `.rev()` ->
// symbol) is unchanged — only the data moved.
use crate::lexicon::{
    ARITHMETIC_SIGNS, BOOL, COMPARE_SIGNS, COMPOUND_SIGNS, RANGE_SIGNS,
    SYMBOL_OPERATORS as OPERATORS,
};

static REGEX_LITERAL: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(/)([^/]+)(/)?").unwrap());
const RUST_KEYWORDS: &[&str] = &[
    // Control Flow Keywords
    "if",
    "else",
    "guard",
    "defer",
    "match",
    "loop",
    "while",
    "for",
    "break",
    "continue",
    "return",
    // Visibility and Access Modifiers
    "pub",
    "crate",
    "self",
    "super",
    "mod",
    // Declaration Keywords
    "let",
    "const",
    "static",
    "mut",
    // Types and Traits Keywords
    "struct",
    "enum",
    "union",
    "trait",
    "impl",
    "type",
    // Memory and Safety Control Keywords
    "unsafe",
    "async",
    "await",
    "move",
    "dyn",
    // Module Handling Keywords
    "extern",
    "use",
    // Function Definition and Implementation Keywords
    "fn",
    "self",
    "Self",
    // Data Manipulation Keywords
    "ref",
    "match",
    "in",
    "as",
    "Box",
    // Reliability and Testing Control Keywords
    "where",
    "macro",
    "macro_rules",
    "proc",
    // Result and Error Handling Keywords
    "Result",
    "Option",
    "Some",
    "None",
    "Ok",
    "Err",
    // Standard Data and System Types Keywords
    "bool",
    "char",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "isize",
    "usize",
    "f32",
    "f64",
    "str",
    // Property and Pattern Keywords
    "true",
    "false",
    // Contextual Keywords
    "abstract",
    "become",
    "box",
    "do",
    "final",
    "macro",
    "override",
    "priv",
    "typeof",
    "unsized",
    "virtual",
    "yield",
    "try",
];

const MIKASA_KEYWORDS: &[&str] = &[
    // Function Definition and Implementation Keywords
    "func",
    "$init",
    "$child", // Module Handling Keywords
    "import",
    "from", // Class Keywords
    "class",
    "extends",
    "implements",
    "interface", // Struct and Impl Keywords
    "struct",
    "impl",
    "trait",
    "for", // Data Format Types
    "json",
    "xml",
    "toml",   // Visibility (alias for `pub`)
    "public", // Language features
    "codable",
    "actor",
    "will_set",
    "did_set",
    "willSet",
    "didSet",
];

pub struct Tokenizer {
    source: String,
    index: usize,
    chunk: String,
    // Byte offsets just after each physical newline in this logical line.
    // Location queries must never rescan the prefix for each token.
    newline_ends: Vec<usize>,
    // Legacy lookahead uses a character ordinal, even after multibyte text.
    // Reuse the last seek rather than restarting at the beginning each time.
    peek_cursor: (usize, usize),
    chunk_line: isize,
    chunk_column: usize,
    chunk_offset: usize,
    tokens: Vec<Token>,
    ends: Vec<EndToken>,
    /// A statement-leading `repeat` is contextual. Keep it as an ordinary
    /// identifier until its count is followed by a block at this depth.
    pending_repeat: Option<(usize, usize)>,
    seen_for: bool,
    seen_func: bool,
    /// Inside `func<…>` type-parameter brackets. Identifiers here must NOT
    /// become `ReturnType`. Depth starts at 0; the opening `<` bumps it to 1.
    /// When depth returns to 0 we arm `seen_func` for the return type / name.
    in_func_type_params: bool,
    func_type_param_depth: i32,
    seen_import: bool,
    seen_public: bool,
    import_specifier_list: bool,
    /// Tracks whether each currently-open `{` is the body of a `match`
    /// expression. Used by line_break_token to pick the right separator
    /// (`,` for match arms, `;` for everything else).
    brace_is_match: Vec<bool>,
    /// We saw a `match` keyword and are still scanning its head expression;
    /// the next `{` (at paren depth 0) opens the match body.
    expect_match_brace: bool,
    /// Tracks whether each currently-open `{` opens a **struct/enum literal**
    /// (`Vec2 { x: 1, y: 2 }`) rather than a code block. Inside one,
    /// line_break_token separates fields with `,` (not `;`), so a multi-line
    /// literal whose last field has no trailing comma stays valid.
    brace_is_struct: Vec<bool>,
    /// Set when the most recently tokenized `}` closed a **struct/enum
    /// literal** (`Point { x: 1, y: 2 }`). A struct literal in value position
    /// is an expression that DOES need a `;` terminator — unlike a block close
    /// (`if {...}`, fn body) which doesn't. `line_break_token` reads this to
    /// emit the `;` after `mut p = Point { ... }`. Cleared once any non-`}`,
    /// non-whitespace token is seen.
    last_closed_brace_was_struct: bool,
    /// We just emitted a control-flow keyword (`if`/`else`/`while`/`for`/
    /// `loop`); the next `{` opens its block, NOT a struct literal — even when
    /// the condition ends in an identifier (`if ready {`, `for x in xs {`).
    expect_block_brace: bool,
    /// Parenthesis / bracket depth since `expect_match_brace` was set, so
    /// `match foo({}) { ... }` doesn't mistake the inner `{}` for the match
    /// body.
    match_paren_depth: i32,
    location_data_compensations: Vec<usize>,
    /// Config filtering needs exact *raw* ranges, independent of generated
    /// token text (interpolated strings, inserted terminators, pub aliases).
    source_ranges: Option<Vec<std::ops::Range<usize>>>,
    /// Collected tokenizer errors. The CLI driver (`cforge`) checks this
    /// and exits non-zero; the LSP reads them as diagnostics. Either way,
    /// `tokenize()` itself never aborts the process — that would kill the
    /// language server on the first malformed edit.
    pub errors: Vec<String>,
}

impl Tokenizer {
    pub fn new(source: String) -> Self {
        Self::new_inner(source, false)
    }

    pub fn source_tokens(source: &str) -> impl Iterator<Item = (Token, std::ops::Range<usize>)> {
        let mut tokenizer = Self::new_inner(source.to_owned(), true);
        tokenizer.scan();
        tokenizer
            .tokens
            .into_iter()
            .zip(tokenizer.source_ranges.unwrap())
    }

    /// Like [Self::source_tokens], with the first lexer error if present.
    /// Callers retaining delimiters can prefer their byte-accurate diagnostic.
    pub fn source_tokens_with_error(
        source: &str,
    ) -> (
        impl Iterator<Item = (Token, std::ops::Range<usize>)>,
        Option<String>,
    ) {
        let mut tokenizer = Self::new_inner(source.to_owned(), true);
        tokenizer.scan();
        (
            tokenizer
                .tokens
                .into_iter()
                .zip(tokenizer.source_ranges.unwrap()),
            tokenizer.errors.into_iter().next(),
        )
    }

    fn new_inner(source: String, preserve_offsets: bool) -> Self {
        // Strip `/* ... */` block comments before chunked tokenization.
        // The line-by-line scanner can't see across newlines, so the
        // simplest correct treatment is to remove block comments up front
        // while preserving each newline they contained — that keeps later
        // line/column reporting honest.
        let (mut source, unclosed_comment) =
            if memchr::memmem::find(source.as_bytes(), b"/*").is_some() {
                strip_block_comments(&source, preserve_offsets)
            } else {
                (source, None)
            };
        if preserve_offsets {
            // Mask the BOM so offsets still address the original bytes.
            if source.starts_with('\u{feff}') {
                source.replace_range(..'\u{feff}'.len_utf8(), "   ");
            }
        }

        let mut s = Self {
            source,
            index: 0,
            chunk: String::new(),
            newline_ends: Vec::new(),
            peek_cursor: (0, 0),
            chunk_line: 0,
            chunk_column: 0,
            chunk_offset: 0,
            tokens: Vec::new(),
            ends: Vec::new(),
            pending_repeat: None,
            seen_for: false,
            seen_func: false,
            in_func_type_params: false,
            func_type_param_depth: 0,
            seen_import: false,
            seen_public: false,
            import_specifier_list: false,
            brace_is_match: vec![],
            expect_match_brace: false,
            brace_is_struct: vec![],
            last_closed_brace_was_struct: false,
            expect_block_brace: false,
            match_paren_depth: 0,
            location_data_compensations: vec![],
            source_ranges: preserve_offsets.then(Vec::new),
            errors: unclosed_comment
                .filter(|_| preserve_offsets)
                .map(|at| format!("unterminated block comment at byte {}", at + 1))
                .into_iter()
                .collect(),
        };

        if !preserve_offsets {
            s.clean_source();
        }

        s
    }

    /// Find the end of the current logical line, extending past newlines that
    /// occur inside multi-line raw string literals (`r"..."`, `r#"..."#`).
    fn find_logical_line_end(&self, start: usize) -> usize {
        let bytes = self.source.as_bytes();
        let len = bytes.len();
        // memchr dispatches to SIMD on supported CPUs. A quote or an
        // attribute can extend the physical line, so use the full scanner
        // whenever either delimiter occurs before the first newline.
        match memchr::memchr3(b'\n', b'"', b'#', &bytes[start..]) {
            Some(n) if bytes[start + n] == b'\n' => return start + n + 1,
            None => return len,
            _ => {}
        }
        let mut i = start;
        let mut in_string = false;
        let mut escape = false;
        let mut raw_hashes: Option<usize> = None;

        while i < len {
            let b = bytes[i];
            if let Some(hashes) = raw_hashes {
                if b == b'"' {
                    let mut h = 0;
                    while i + 1 + h < len && h < hashes && bytes[i + 1 + h] == b'#' {
                        h += 1;
                    }
                    if h == hashes {
                        i += 1 + h;
                        raw_hashes = None;
                        continue;
                    }
                }
                i += 1;
                continue;
            }
            if in_string {
                if escape {
                    escape = false;
                } else if b == b'\\' {
                    escape = true;
                } else if b == b'"' {
                    in_string = false;
                } else if b == b'\n' {
                    return i + 1;
                }
                i += 1;
                continue;
            }
            if b == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
                return memchr::memchr(b'\n', &bytes[i..]).map_or(len, |n| i + n + 1);
            }
            if self.source_ranges.is_some() && b == b'#' {
                if let Some(end) = attribute_end(bytes, i) {
                    i = end;
                    continue;
                }
            }
            if (b == b'r' || (b == b'b' && i + 1 < len && bytes[i + 1] == b'r'))
                && (i == start || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_'))
            {
                let r_pos = if b == b'b' { i + 1 } else { i };
                let mut h = 0;
                while r_pos + 1 + h < len && bytes[r_pos + 1 + h] == b'#' {
                    h += 1;
                }
                if r_pos + 1 + h < len && bytes[r_pos + 1 + h] == b'"' {
                    raw_hashes = Some(h);
                    i = r_pos + 2 + h;
                    continue;
                }
            }
            if b == b'"' {
                in_string = true;
                i += 1;
                continue;
            }
            if b == b'\n' {
                return i + 1;
            }
            i += 1;
        }
        len
    }

    pub fn tokenize(&mut self) -> Vec<Token> {
        self.scan();
        self.tokens.clone()
    }

    /// Consume the lexer and transfer its tokens without cloning the stream.
    pub fn into_tokens(self) -> Vec<Token> {
        self.into_parts().0
    }

    /// Like tokenize(), but move out both tokens and diagnostics.
    pub fn into_parts(mut self) -> (Vec<Token>, Vec<String>) {
        self.scan();
        (self.tokens, self.errors)
    }

    fn load_chunk(&mut self, line_end: usize) {
        self.chunk.clear();
        self.chunk.push_str(&self.source[self.index..line_end]);
        self.peek_cursor = (0, 0);
        self.newline_ends.clear();
        self.newline_ends
            .extend(memchr::memchr_iter(b'\n', self.chunk.as_bytes()).map(|i| i + 1));
        self.chunk_line += 1;
        self.chunk_column = 0;
        self.chunk_offset = self.index;
    }

    fn scan_one(&mut self) -> Consumed {
        let ch = self.current_char();
        if ch == '&' && self.seen_func {
            // A prefix slice return is a type, not a borrow expression.
            static SLICE: Lazy<Regex> = Lazy::new(|| {
                Regex::new(r"^&[ \t]*(?:'[A-Za-z_][A-Za-z0-9_]*[ \t]*)?\[[ \t]*[A-Za-z_][A-Za-z0-9_]*[ \t]*\]").unwrap()
            });
            if let Some(m) = SLICE.find(&self.chunk[self.chunk_column..]) {
                let value = m.as_str().to_owned();
                let len = value.len();
                self.chunk_column += len;
                self.seen_func = false;
                self.token(TokenKind::ReturnType, value);
                return Consumed::Consumed(len as isize);
            }
        }
        if ch == '\'' || ch == '_' || ch.is_alphabetic() {
            return self.identifier_token();
        }
        if ch.is_numeric() {
            return self.number_token();
        }
        // The old speculative number scan emitted a sentinel before initial
        // punctuation or whitespace. It is observable (including its empty
        // raw source range), so direct dispatch must keep it.
        if self.tokens.is_empty() {
            self.token(TokenKind::Unknown, " ".into());
        }
        match ch {
            ' ' => self.whitespace_token(),
            '\n' => self.line_break_token(),
            '"' => self.string_token(),
            '/' => self
                .comment_token()
                .or(|| self.regex_token())
                .or(|| self.operator_token()),
            '(' | ')' | '[' | ']' | '{' | '}' | ',' | ';' | '#' | '@' | '$' | '\\' => {
                self.symbol_token()
            }
            _ => self.operator_token().or(|| self.symbol_token()),
        }
    }

    fn scan(&mut self) {
        while self.index < self.source.len() {
            // Find the end of current logical line (extending past multi-line raw strings)
            let line_end = self.find_logical_line_end(self.index);

            self.load_chunk(line_end);

            while self.chunk_column < self.chunk.len() {
                let prev_col = self.chunk_column;
                let prev_count = self.tokens.len();
                let consumed = self.scan_one();

                if !consumed.is_consumed() {
                    self.next_char();
                }
                // Belt-and-suspenders: if a token method claimed it
                // consumed but didn't actually advance the chunk cursor,
                // force-advance one char rather than spin forever. This
                // is defensive — a properly-advancing token method
                // should make this branch unreachable.
                if self.chunk_column == prev_col {
                    self.next_char();
                }
                if self.source_ranges.is_some() && !consumed.is_consumed() {
                    let raw = self.chunk[prev_col..self.chunk_column].trim().to_owned();
                    if !raw.is_empty() {
                        // Preserve unrecognized syntax so strict front-ends
                        // can reject it instead of mistaking it for nothing.
                        self.token(TokenKind::Unknown, raw);
                    }
                }
                if let Some(ranges) = &mut self.source_ranges {
                    let start = self.chunk_offset + prev_col;
                    let end = self.chunk_offset + self.chunk_column;
                    if self.tokens.len() > prev_count {
                        // A speculative consumer can emit an empty sentinel
                        // before the *first* real lexeme. It has no source.
                        ranges.resize(self.tokens.len() - 1, start..start);
                        ranges.push(start..end);
                    } else if consumed.is_consumed()
                        && matches!(self.source.get(start..end), Some("." | "::"))
                        && self.tokens.last().is_some_and(|t| {
                            matches!(
                                t.kind,
                                TokenKind::ModulePath | TokenKind::ModuleVar | TokenKind::Own
                            )
                        })
                    {
                        // An import separator may have been appended to the
                        // last token. Include every byte the lexer consumed.
                        if let Some(range) = ranges.last_mut() {
                            range.end = end;
                        }
                    }
                }
            }

            // Move to next line
            self.index = line_end;
        }

        if !self.ends.is_empty() {
            let last = self.ends.last().unwrap();
            let location = last.origin.as_ref().unwrap().location_data.clone().unwrap();

            self.error(&format!(
                "Unterminated token {}\nOrigin: {}:{}",
                last.value, location.last_line, location.last_column
            ));
        }

        if self.kind() != Some(TokenKind::Newline) {
            self.token(TokenKind::Newline, ";\n".to_string());
        }

        self.token(TokenKind::Eof, "END_OF_FILE".to_string());
        if let Some(ranges) = &mut self.source_ranges {
            ranges.resize(self.tokens.len(), self.source.len()..self.source.len());
        }
    }

    pub fn operator_token(&mut self) -> Consumed {
        let rest = self
            .chunk
            .as_bytes()
            .get(self.chunk_column..)
            .unwrap_or_default();
        if rest.starts_with(b"++") || rest.starts_with(b"--") {
            let token = if rest[0] == b'+' { "++" } else { "--" };
            self.chunk_column += 2;
            self.token(TokenKind::Operator, token.into());
            return Consumed::Consumed(2);
        }
        let mut consumed = 0;
        let mut value = String::new();
        let mut kind = TokenKind::Operator;

        for sign in COMPOUND_SIGNS.iter() {
            if self
                .chunk
                .get(self.chunk_column..)
                .unwrap_or_default()
                .starts_with(sign)
            {
                // Inside an import path, `::` extends the ModulePath token
                // (`crate` → `crate::` → later `crate::math`).
                if *sign == "::"
                    && self.seen_import
                    && self.last_significant_kind() == Some(TokenKind::ModulePath)
                {
                    consumed += sign.len();
                    self.chunk_column += sign.len();
                    self.add_to_value(sign);
                    return Consumed::Consumed(consumed as isize);
                }
                value.push_str(sign);
                consumed += sign.len();
                self.chunk_column += sign.len();
                break;
            }
        }

        if consumed == 0 {
            for sign in COMPARE_SIGNS.iter() {
                if self
                    .chunk
                    .get(self.chunk_column..)
                    .unwrap_or_default()
                    .starts_with(sign)
                {
                    value.push_str(sign);
                    consumed += sign.len();
                    self.chunk_column += sign.len();
                    break;
                }
            }
        }

        if consumed == 0 {
            for sign in ARITHMETIC_SIGNS.iter() {
                if self
                    .chunk
                    .get(self.chunk_column..)
                    .unwrap_or_default()
                    .starts_with(sign)
                {
                    value.push_str(sign);
                    consumed += sign.len();
                    self.chunk_column += sign.len();
                    break;
                }
            }
        }

        if consumed == 0 {
            for sign in RANGE_SIGNS.iter().rev() {
                if self
                    .chunk
                    .get(self.chunk_column..)
                    .unwrap_or_default()
                    .starts_with(sign)
                {
                    value.push_str(sign);
                    consumed += sign.len();
                    self.chunk_column += sign.len();
                    kind = TokenKind::Range;
                    break;
                }
            }
        }

        if consumed == 0 {
            for sign in OPERATORS.iter() {
                if self
                    .chunk
                    .get(self.chunk_column..)
                    .unwrap_or_default()
                    .starts_with(sign)
                {
                    if *sign == ":" && self.kind() == Some(TokenKind::Param) {
                        value.push(':');
                        // Only swallow the optional separator, never the first
                        // byte of a type (which may start a UTF-8 scalar).
                        let space = self.chunk.as_bytes().get(self.chunk_column + 1) == Some(&b' ');
                        consumed = sign.len() + usize::from(space);
                        self.chunk_column += consumed;
                        kind = TokenKind::Colon;
                        break;
                    } else if *sign == "?" {
                        // Null coalescing (`??`) and optional chaining (`?.`).
                        // A bare `?` stays the Rust try operator / ternary.
                        let rest = self.chunk.get(self.chunk_column..).unwrap_or_default();
                        if rest.starts_with("??") {
                            value.push_str("??");
                            consumed += 2;
                            self.chunk_column += 2;
                            kind = TokenKind::Operator;
                            break;
                        }
                        if rest.starts_with("?.") {
                            value.push_str("?.");
                            consumed += 2;
                            self.chunk_column += 2;
                            kind = TokenKind::OptionalChain;
                            break;
                        }
                    } else if *sign == "." {
                        kind = TokenKind::Dot;

                        if self.seen_import {
                            value.push_str(sign);
                            consumed += sign.len();
                            self.chunk_column += sign.len();
                            self.add_to_value(sign);

                            return Consumed::Consumed(consumed as isize);
                        }
                    }

                    value.push_str(sign);
                    consumed += sign.len();
                    self.chunk_column += sign.len();
                    break;
                }
            }
        }

        if consumed > 0 {
            // Inside `func<…>` type params, `<`/`>` are angle brackets — not
            // comparison ops. Remap so the parser can buffer `fn name<T>`.
            if self.in_func_type_params {
                if value == "<" {
                    kind = TokenKind::AngleStart;
                    self.func_type_param_depth += 1;
                } else if value == ">" {
                    kind = TokenKind::AngleEnd;
                    self.func_type_param_depth -= 1;
                    if self.func_type_param_depth <= 0 {
                        self.in_func_type_params = false;
                        self.func_type_param_depth = 0;
                        self.seen_func = true;
                    }
                }
            }
            self.token(kind, value);
        }

        Consumed::consume(consumed as isize)
    }

    pub fn symbol_token(&mut self) -> Consumed {
        let mut consumed = 0;
        let mut value = String::new();
        let mut kind = TokenKind::Symbol;
        // Set when this token is the `{`/`}` of a struct/enum literal; copied
        // onto the pushed token so the parser can coerce string fields (Bug B).
        let mut is_struct_brace = false;

        // `#[...]` Rust attribute — capture the full `#[...]` as one Attribute token
        // so the parser doesn't mis-parse `[...]` as a vec literal.
        if self.current_char() == '#' {
            let rest = &self.chunk[self.chunk_column..];
            if self.source_ranges.is_some() {
                if let Some(end) = attribute_end(rest.as_bytes(), 0) {
                    let attr = rest[..end].to_owned();
                    self.chunk_column += end;
                    self.token(TokenKind::Attribute, attr);
                    return Consumed::Consumed(end as isize);
                }
            }
            if rest.starts_with("#[") {
                let mut depth = 0usize;
                let mut end = 0usize;
                for (i, c) in rest.char_indices() {
                    match c {
                        '[' => depth += 1,
                        ']' => {
                            depth -= 1;
                            if depth == 0 {
                                end = i + 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                if end > 0 {
                    let attr = rest[..end].to_string();
                    let len = attr.len();
                    self.chunk_column += len;
                    self.token(TokenKind::Attribute, attr);
                    return Consumed::Consumed(len as isize);
                }
            }
            if self.source_ranges.is_some() {
                // Normal tokenization drops otherwise unknown punctuation.
                // Let the config pass see the markers of an unterminated
                // attribute (and a Rust-style inner attribute).
                self.chunk_column += 1;
                self.token(TokenKind::Symbol, "#".into());
                return Consumed::Consumed(1);
            }
        }

        // `@Name` — property wrappers / result builders (`@Clamped`, `@resultBuilder`).
        if self.current_char() == '@' {
            let rest = &self.chunk[self.chunk_column..];
            let mut end = 1usize; // skip '@'
            let bytes = rest.as_bytes();
            while end < bytes.len() {
                let c = bytes[end] as char;
                if c.is_ascii_alphanumeric() || c == '_' {
                    end += 1;
                } else {
                    break;
                }
            }
            if end > 1 {
                let attr = rest[..end].to_string();
                self.chunk_column += end;
                let kind = if self.seen_import && self.last_significant_is_from() {
                    TokenKind::ModulePath
                } else {
                    TokenKind::AtIdent
                };
                self.token(kind, attr);
                return Consumed::Consumed(end as isize);
            }
            // `name @ 0..=9` in a pattern.
            if rest[1..].starts_with([' ', '\t']) {
                self.chunk_column += 1;
                self.token(TokenKind::Symbol, "@".into());
                return Consumed::Consumed(1);
            }
        }

        // KeyPath introducer `\Type.field`
        if self.current_char() == '\\' {
            let next = self.chunk[self.chunk_column..]
                .chars()
                .nth(1)
                .unwrap_or('\0');
            if next.is_ascii_alphabetic() || next == '_' {
                self.chunk_column += 1;
                self.token(TokenKind::KeyPathStart, "\\".to_string());
                return Consumed::Consumed(1);
            }
        }

        // Mikasa attributes symbol
        if self.current_char() == '$' {
            value.push(self.current_char());
            self.next_char();
            consumed += 1;

            kind = TokenKind::CurrencySign;
        } else if self.current_char() == '<' || self.current_char() == '>' {
            value.push(self.current_char());
            self.next_char();
            consumed += 1;

            kind = match value.as_str() {
                "<" => TokenKind::AngleStart,
                ">" => TokenKind::AngleEnd,
                _ => TokenKind::Symbol,
            };
            // Track `func<T, U>` so `T`/`U` stay Identifiers, then arm
            // `seen_func` once the param list closes.
            if self.in_func_type_params {
                if kind == TokenKind::AngleStart {
                    self.func_type_param_depth += 1;
                } else if kind == TokenKind::AngleEnd {
                    self.func_type_param_depth -= 1;
                    if self.func_type_param_depth <= 0 {
                        self.in_func_type_params = false;
                        self.func_type_param_depth = 0;
                        self.seen_func = true;
                    }
                }
            }
        } else if self.current_char() == '(' && self.seen_func {
            // After `func`, `(` opens a tuple return type like `(i32, str)`.
            // Collect the full `(...)` as a single ReturnType token so the
            // parser doesn't mistake it for the start of the parameter list.
            self.seen_func = false;
            let rest = &self.chunk[self.chunk_column..];
            let mut depth = 0usize;
            let mut end = 0usize;
            for (i, c) in rest.char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end = i + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let type_str = rest[..end].to_string();
            let len = type_str.len();
            self.chunk_column += len;
            self.token(TokenKind::ReturnType, type_str);
            return Consumed::Consumed(len as isize);
        } else if self.current_char() == '(' || self.current_char() == ')' {
            value.push(self.current_char());
            self.next_char();
            consumed += 1;

            kind = match value.as_str() {
                "(" => {
                    if self.expect_match_brace {
                        self.match_paren_depth += 1;
                    }
                    let last_sig = self.last_token();
                    let last_is_ident = last_sig.map(|t| t.kind) == Some(TokenKind::Identifier);
                    let last_is_angle_end = last_sig.map(|t| t.kind) == Some(TokenKind::AngleEnd);
                    let last_is_op_gt = last_sig
                        .map(|t| t.kind == TokenKind::Operator && t.value == ">")
                        .unwrap_or(false);
                    if last_is_ident || last_is_angle_end || last_is_op_gt {
                        self.end(TokenKind::ParametersEnd, ")".to_string());
                        TokenKind::ParenthesesStart
                    } else {
                        self.end(TokenKind::ParenthesesEnd, ")".to_string());
                        TokenKind::ParenthesesStart
                    }
                }
                ")" => {
                    if self.expect_match_brace && self.match_paren_depth > 0 {
                        self.match_paren_depth -= 1;
                    }
                    if self.end_kind() == Some(TokenKind::ParametersEnd) {
                        self.skip_end();
                        TokenKind::ParametersEnd
                    } else {
                        self.skip_end();
                        TokenKind::ParenthesesEnd
                    }
                }
                _ => TokenKind::Symbol,
            };
        } else if self.current_char() == '[' || self.current_char() == ']' {
            value.push(self.current_char());
            self.next_char();
            consumed += 1;

            kind = match value.as_str() {
                "[" => {
                    if self.expect_match_brace {
                        self.match_paren_depth += 1;
                    }
                    self.end(TokenKind::BracketEnd, "]".to_string());
                    TokenKind::BracketStart
                }
                "]" => {
                    if self.expect_match_brace && self.match_paren_depth > 0 {
                        self.match_paren_depth -= 1;
                    }
                    self.skip_end();
                    TokenKind::BracketEnd
                }
                _ => TokenKind::Symbol,
            };
        } else if self.current_char() == '{' || self.current_char() == '}' {
            value.push(self.current_char());
            self.next_char();
            consumed += 1;

            kind = match value.as_str() {
                "{" => {
                    if let Some((index, depth)) = self.pending_repeat.take() {
                        if self.ends.len() == depth {
                            self.tokens[index].kind = TokenKind::For;
                            self.expect_block_brace = true;
                        }
                    }
                    if self.seen_import
                        && (self.value(true).as_deref() == Some("import")
                            || self.last_significant().is_some_and(|t| t.value == "import"))
                    {
                        self.import_specifier_list = true;
                    }

                    // Track whether this `{` opens the body of a `match`.
                    // Only count when we're not inside the matched
                    // expression's parens (paren depth 0).
                    let opens_match_body = self.expect_match_brace && self.match_paren_depth == 0;
                    self.brace_is_match.push(opens_match_body);
                    if opens_match_body {
                        self.expect_match_brace = false;
                    }

                    // A `{` opens a struct/enum literal when it directly follows
                    // a type name (`Vec2 {`) — i.e. the previous token is an
                    // identifier or a closing generic `>` — and it isn't a
                    // control-flow block (`if x {`, `for i in xs {`) or a match
                    // body. The `expect_block_brace` flag disambiguates the
                    // `Identifier {` case where the identifier is a condition.
                    // A trailing `>` can close a generic type (`Vec<T> {`) OR be
                    // the tail of a `=>` fat arrow (a match arm body `=> {`).
                    // Only the former is a struct literal; the latter opens a
                    // normal block whose statements need `;`. `=>` lexes as two
                    // tokens (`=` then `>`), so detect the fat arrow by looking
                    // one token further back.
                    let prev_gt_closes_generic = matches!(
                        self.last_token().map(|t| (t.kind, t.value.clone())),
                        Some((TokenKind::Operator, v)) if v == ">"
                    ) && self.second_last_nonws_value().as_deref()
                        != Some("=");
                    let prev_is_type_name = matches!(
                        self.last_token().map(|t| (t.kind, t.value.clone())),
                        Some((TokenKind::Identifier, _)) | Some((TokenKind::ReturnType, _))
                    ) || prev_gt_closes_generic;
                    let non_ws: Vec<&str> = self
                        .tokens
                        .iter()
                        .rev()
                        .filter(|t| {
                            !matches!(
                                t.kind,
                                TokenKind::Whitespace
                                    | TokenKind::Newline
                                    | TokenKind::Comment
                                    | TokenKind::DocComment
                            )
                        })
                        .take(3)
                        .map(|t| t.value.as_str())
                        .collect();
                    let in_json_macro = matches!(non_ws.as_slice(), ["(", "!", "json", ..]);
                    let nested_in_struct = matches!(self.brace_is_struct.last(), Some(&true))
                        && matches!(
                            self.last_token().map(|t| t.value.as_str()),
                            Some(":" | "[" | ",")
                        );
                    let opens_struct = (prev_is_type_name || in_json_macro || nested_in_struct)
                        && !opens_match_body
                        && !self.expect_block_brace;
                    self.brace_is_struct.push(opens_struct);
                    is_struct_brace = opens_struct;
                    self.expect_block_brace = false;

                    self.end(TokenKind::BraceEnd, "}".to_string());
                    TokenKind::BraceStart
                }
                "}" => {
                    if self.import_specifier_list {
                        self.import_specifier_list = false;
                    }
                    self.brace_is_match.pop();
                    // Remember whether this `}` closed a struct literal: a
                    // struct literal in value position is an expression and
                    // needs a `;` after it (handled in line_break_token).
                    self.last_closed_brace_was_struct =
                        matches!(self.brace_is_struct.pop(), Some(true));
                    is_struct_brace = self.last_closed_brace_was_struct;

                    self.skip_end();
                    TokenKind::BraceEnd
                }
                _ => TokenKind::Symbol,
            };
        } else if matches!(self.current_char(), ',' | ';') {
            value.push(self.current_char());
            self.next_char();
            consumed += 1;

            kind = match value.as_str() {
                "," => TokenKind::Comma,
                ";" => {
                    if self.peek() == '\n' {
                        self.next_char();
                        consumed += 1;

                        if self.seen_import {
                            if self.source_ranges.is_none() {
                                self.set_kind(TokenKind::ModulePath);
                            }
                            self.seen_import = false;
                        }

                        value.push('\n');

                        TokenKind::Newline
                    } else {
                        TokenKind::Semicolon
                    }
                }
                _ => TokenKind::Symbol,
            };
        } else if self.current_char() == '.' {
            value.push(self.current_char());
            self.next_char();
            consumed += 1;

            kind = TokenKind::Dot;
        }

        // Only stamp `struct_brace` when we actually produced a brace token.
        // `symbol_token` is also called speculatively for non-symbol chars and
        // ends with a zero-length `self.token(Symbol, "")`, which (length 0)
        // returns the PREVIOUS token instead of pushing — writing here would
        // clobber a real struct-brace flag on whatever token came before.
        if matches!(kind, TokenKind::BraceStart | TokenKind::BraceEnd) {
            self.token(kind, value).struct_brace = is_struct_brace;
        } else {
            self.token(kind, value);
        }

        Consumed::consume(consumed)
    }

    pub fn string_token(&mut self) -> Consumed {
        let mut consumed = 0;
        let mut value = String::new();
        let kind = TokenKind::String;
        let mut escape = false;

        if self.current_char() == '"' {
            value.push(self.current_char());
            self.next_char();
            consumed += 1;

            while (self.current_char() != '"' || escape) && self.current_char() != '\0' {
                if self.current_char() == '\\' {
                    escape = !escape;
                } else {
                    escape = false;
                }

                value.push(self.current_char());
                self.next_char();
                consumed += 1;
            }

            value.push(self.current_char());
            self.next_char();
            consumed += 1;
        }

        // Detect `$ident` / `${expr}` interpolation. If present, swap the
        // token's kind/value/data so downstream code can render either as a
        // `format!(...)` expression or as raw macro args, depending on
        // context.
        // A string that is already an argument of a Rust macro (`json!`,
        // `format!`, `write!`, …) owns its `$` / `{}`. Interpolating it
        // rewrites the macro body and can swallow the rest of the file when
        // a `${…}` brace count doesn't match.
        let in_macro_arg = self.last_significant().is_some_and(|t| t.value == "!");
        if !in_macro_arg {
            if let Some(interp) = super::interpolation::parse(&value) {
                let rendered = super::interpolation::render_format_call(&interp);
                let token = self.token(TokenKind::InterpolatedString, rendered);
                token.data = Data::Interpolation {
                    placeholder: interp.placeholder,
                    args: interp.args,
                };
            } else if self.seen_import && self.last_significant_is_from() {
                // `import { X } from "./math/vec2.crs"` — treat the string as the
                // module path (quotes stripped). Parser/cforge normalize to
                // `crate::math::vec2`.
                let raw = value.trim_matches('"').to_string();
                self.token(TokenKind::ModulePath, raw);
            } else {
                self.token(kind, value);
            }
        } else if self.seen_import && self.last_significant_is_from() {
            let raw = value.trim_matches('"').to_string();
            self.token(TokenKind::ModulePath, raw);
        } else {
            self.token(kind, value);
        }

        Consumed::consume(consumed)
    }

    pub fn number_token(&mut self) -> Consumed {
        let mut consumed = 0;
        let mut value = String::new();
        let kind = TokenKind::Number;

        if self.current_char().is_numeric() {
            // `0xFF`, `0o17` and `0b101`, up to where the digits end.
            let rest = &self.chunk.as_bytes()[self.chunk_column..];
            let radix = match rest.get(..2) {
                Some(b"0x") => 16,
                Some(b"0o") => 8,
                Some(b"0b") => 2,
                _ => 0,
            };
            if radix > 0 && rest.get(2).is_some_and(|b| (*b as char).is_digit(radix)) {
                let digits = rest[2..]
                    .iter()
                    .take_while(|b| **b == b'_' || (**b as char).is_digit(radix))
                    .count();
                for _ in 0..digits + 2 {
                    value.push(self.current_char());
                    self.next_char();
                    consumed += 1;
                }
                self.token(kind, value);
                return Consumed::consume(consumed);
            }
            while self.current_char().is_numeric()
                || (self.current_char() == '_' && self.peek().is_ascii_digit())
            {
                value.push(self.current_char());
                self.next_char();
                consumed += 1;
            }

            // Leave a trailing `.` alone when the next char is not a digit:
            // `link.from.1.clone()` / `s.0.x0` are member chains, and `1..n`
            // is a range (the second `.` is tokenized next).
            if self.current_char() == '.' && self.peek().is_numeric() {
                value.push(self.current_char());
                self.next_char();
                consumed += 1;

                while self.current_char().is_numeric() {
                    value.push(self.current_char());
                    self.next_char();
                    consumed += 1;
                }
            }
            // A decimal exponent belongs to this same source token only
            // when it contains at least one digit. Preserve the legacy
            // member/range split and never swallow an adjacent identifier.
            let rest = &self.chunk.as_bytes()[self.chunk_column..];
            if matches!(rest.first(), Some(b'e' | b'E')) {
                let start = if matches!(rest.get(1), Some(b'+' | b'-')) {
                    2
                } else {
                    1
                };
                if rest.get(start).is_some_and(u8::is_ascii_digit) {
                    for _ in 0..start {
                        value.push(self.current_char());
                        self.next_char();
                        consumed += 1;
                    }
                    while self.current_char().is_ascii_digit() {
                        value.push(self.current_char());
                        self.next_char();
                        consumed += 1;
                    }
                }
            }
        }

        self.token(kind, value);

        Consumed::consume(consumed)
    }

    pub fn identifier_token(&mut self) -> Consumed {
        let mut consumed = 0;
        let mut value = String::new();
        let mut kind = TokenKind::Unknown;

        if self.current_char() == '\'' {
            let rest = &self.chunk[self.chunk_column..];
            if rest.starts_with("'\\") {
                let mut char_len = 0usize;
                for (i, ch) in rest.char_indices().skip(2) {
                    if ch == '\'' {
                        char_len = i + 1;
                        break;
                    }
                    if ch == '\n' {
                        break;
                    }
                }
                if char_len > 0 {
                    let lit = rest[..char_len].to_string();
                    self.chunk_column += char_len;
                    self.token(TokenKind::String, lit);
                    return Consumed::Consumed(char_len as isize);
                }
            } else {
                let mut chars = rest.char_indices();
                let _ = chars.next(); // opening '
                if let Some((_, ch)) = chars.next() {
                    if ch != '\'' && ch != '\n' {
                        if let Some((close_idx, '\'')) = chars.next() {
                            let char_len = close_idx + 1;
                            let lit = rest[..char_len].to_string();
                            self.chunk_column += char_len;
                            self.token(TokenKind::String, lit);
                            return Consumed::Consumed(char_len as isize);
                        }
                    }
                }
            }

            value.push(self.current_char());
            self.next_char();
            consumed += 1;

            // Continue capturing the lifetime name
            while self.current_char().is_alphanumeric() || self.current_char() == '_' {
                value.push(self.current_char());
                self.next_char();
                consumed += 1;
            }

            kind = TokenKind::Lifetime;
        } else if self.current_char().is_alphabetic() || self.current_char() == '_' {
            // Raw string (`r"..."`, `r#"..."#`, `br"..."`, `br#"..."#`) or byte literal (`b"..."`, `b'...'`)
            let rest = &self.chunk[self.chunk_column..];
            if rest.starts_with("r\"")
                || rest.starts_with("r#")
                || rest.starts_with("br\"")
                || rest.starts_with("br#")
            {
                let prefix_len = if rest.starts_with("br") { 2 } else { 1 };
                let after_r = &rest[prefix_len..];
                let hashes = after_r.chars().take_while(|&c| c == '#').count();
                let after_hashes = &after_r[hashes..];
                if after_hashes.starts_with('"') {
                    let closing = format!("\"{}", "#".repeat(hashes));
                    let content_start = prefix_len + hashes + 1;
                    if let Some(end_rel) = rest[content_start..].find(&closing) {
                        let total_len = content_start + end_rel + closing.len();
                        let raw_lit = rest[..total_len].to_string();
                        self.chunk_column += total_len;
                        self.token(TokenKind::String, raw_lit);
                        return Consumed::Consumed(total_len as isize);
                    }
                }
            } else if rest.starts_with("b\"") {
                let bytes = rest.as_bytes();
                let mut i = 2;
                let mut esc = false;
                while i < bytes.len() {
                    if esc {
                        esc = false;
                    } else if bytes[i] == b'\\' {
                        esc = true;
                    } else if bytes[i] == b'"' {
                        let total_len = i + 1;
                        let lit = rest[..total_len].to_string();
                        self.chunk_column += total_len;
                        self.token(TokenKind::String, lit);
                        return Consumed::Consumed(total_len as isize);
                    }
                    i += 1;
                }
            } else if rest.starts_with("b'") {
                let bytes = rest.as_bytes();
                let mut i = 2;
                let mut esc = false;
                while i < bytes.len() && i < 8 {
                    if esc {
                        esc = false;
                    } else if bytes[i] == b'\\' {
                        esc = true;
                    } else if bytes[i] == b'\'' {
                        let total_len = i + 1;
                        let lit = rest[..total_len].to_string();
                        self.chunk_column += total_len;
                        self.token(TokenKind::String, lit);
                        return Consumed::Consumed(total_len as isize);
                    }
                    i += 1;
                }
            }

            while self.current_char().is_alphanumeric() || self.current_char() == '_' {
                value.push(self.current_char());
                self.next_char();
                consumed += 1;
            }

            // The space separates syntax from an ordinary `repeat(...)`
            // call. Check statement context so names, methods, imports and
            // `if repeat (x) {` are not reinterpreted as loops.
            if value == "repeat"
                && matches!(self.current_char(), ' ' | '\t')
                && !self.seen_import
                && self.last_token().is_none_or(|t| {
                    matches!(
                        t.kind,
                        TokenKind::Newline
                            | TokenKind::Semicolon
                            | TokenKind::BraceStart
                            | TokenKind::BraceEnd
                    ) || (t.kind == TokenKind::Unknown && t.value.trim().is_empty())
                })
                && self.peek_significant_char().is_some_and(|c| {
                    c.is_alphanumeric() || matches!(c, '_' | '(' | '-' | '"' | '[')
                })
            {
                self.pending_repeat = Some((self.tokens.len(), self.ends.len()));
            }

            if self.import_specifier_list && value == "as" {
                kind = TokenKind::ModuleVar;
            } else if BOOL.contains(&value.as_str()) {
                kind = TokenKind::Keyword;
            } else if MIKASA_KEYWORDS.contains(&value.as_str())
                // `from` is contextual: it is only the import keyword while an
                // import statement is in progress. Anywhere else (`From` trait,
                // `X::from`, `.from(`, a variable named `from`) it must fall
                // through to the normal identifier-resolution path below.
                && (value != "from" || self.seen_import)
                // `json`/`xml`/`toml` are data-type keywords only in type
                // position. As a method/field name (`resp.json(...)`), a
                // function name / call (`func String json(...)`, `json(...)`),
                // or a path segment / macro (`serde_json::json!(...)`,
                // `x::json`) they must be plain identifiers — fall through
                // like `from`.
                && !(matches!(value.as_str(), "json" | "xml" | "toml" | "import")
                    && (matches!(self.last_token().map(|t| t.kind), Some(TokenKind::Dot))
                        || self.last_token().map(|t| t.value == "::").unwrap_or(false)
                        || self.current_char() == '('
                        || self.current_char() == '!'
                        || self.current_char() == ':'))
            {
                match value.as_str() {
                    "import" => {
                        self.seen_import = true;
                        kind = TokenKind::Import;
                    }
                    "from" => {
                        kind = TokenKind::From;
                    }
                    "as" => {
                        kind = TokenKind::As;
                    }
                    "public" => {
                        // `public` is an alias for `pub`. Normalize the token so
                        // the whole pipeline (dispatch + `pub func` handling)
                        // treats `public` and `pub` identically.
                        self.seen_public = true;
                        value = "pub".to_string();
                        kind = TokenKind::Keyword;
                    }
                    "for" => {
                        self.seen_for = true;
                        kind = TokenKind::For;
                        // The next `{` opens the loop body, not a struct literal,
                        // even though `for x in items {` ends in an identifier.
                        self.expect_block_brace = true;
                    }
                    "struct" => {
                        kind = TokenKind::Struct;
                    }
                    "impl" => {
                        kind = TokenKind::Impl;
                    }
                    "trait" => {
                        kind = TokenKind::Trait;
                    }
                    "json" => {
                        kind = TokenKind::Json;
                    }
                    "xml" => {
                        kind = TokenKind::Xml;
                    }
                    "toml" => {
                        kind = TokenKind::Toml;
                    }
                    "func" => {
                        // `func<T> name(...)` — generics come before the name.
                        // Defer `seen_func` until after `<…>` so type params
                        // are not tokenized as ReturnType.
                        if self.peek_significant_char() == Some('<') {
                            self.in_func_type_params = true;
                            self.func_type_param_depth = 0;
                            self.seen_func = false;
                        } else {
                            self.seen_func = true;
                        }
                        kind = TokenKind::Keyword;
                    }
                    _ => {
                        kind = TokenKind::Keyword;
                    }
                }
            } else if self.seen_func
                && self
                    .peek_significant_char()
                    .map(|c| c == '(')
                    .unwrap_or(false)
            {
                // `func name(...)` with no declared return type: the first
                // identifier after `func` is immediately followed by `(`, so
                // it's the function NAME (void return), not a return type.
                // Without this the void `main` (and any void function) would
                // be mislabeled as a return type, leaving the function nameless
                // (`fn (...)`). Emit it as a plain Identifier — the parser's
                // name handling (incl. the `main` → `__mikasa_main` rename)
                // then applies.
                self.seen_func = false;
                kind = TokenKind::Identifier;
            } else if self.seen_func {
                // First identifier-like token after `func` is the declared
                // return type. Win against RUST_KEYWORDS so things like
                // `func Result<T, E> name(...)` route the whole `Result<...>`
                // to the parser's ReturnType handler.
                self.seen_func = false;
                // Optional-return sugar: `func Type? name(...)`. Fold a
                // trailing `?` into the ReturnType token (mirrors the ParamType
                // path below) so `convert_type` lowers `Type?` → `Option<Type>`.
                // Generic returns (`Result<T, E>`) keep the `?`-less base name;
                // their `<...>` is still gobbled by the parser's ReturnType arm.
                if self.current_char() == '?' || self.current_char() == '!' {
                    let ch = self.current_char();
                    self.next_char();
                    value.push(ch);
                }
                kind = TokenKind::ReturnType;
            } else if self.seen_import
                && self.last_significant_is_from()
                && matches!(value.as_str(), "crate" | "super" | "self" | "std")
            {
                // `from crate::…` / `from super::…` / `from self::…` / `from std::…` — path
                // roots, not statement keywords (wins over RUST_KEYWORDS).
                kind = TokenKind::ModulePath;
            } else if RUST_KEYWORDS.contains(&value.as_str()) {
                // Specialise loop-related keywords so the parser can route
                // them through the keyword-spacing path without re-checking
                // strings.
                kind = match value.as_str() {
                    "loop" => TokenKind::Loop,
                    "while" => TokenKind::While,
                    "break" => TokenKind::Break,
                    "continue" => TokenKind::Continue,
                    "in" => TokenKind::In,
                    _ => TokenKind::Keyword,
                };
                if value == "match" {
                    // Arm the brace tracker: the next `{` we open while not
                    // inside parens belongs to this match expression.
                    self.expect_match_brace = true;
                    self.match_paren_depth = 0;
                }
                // Control-flow keywords open a block (not a struct literal) at
                // the next `{`, even when the condition ends in an identifier.
                if matches!(
                    value.as_str(),
                    "if" | "else" | "guard" | "defer" | "while" | "for" | "loop"
                ) {
                    self.expect_block_brace = true;
                }
            } else if self.import_specifier_list {
                kind = TokenKind::ModuleVar;
            } else if self.seen_import {
                // Build a single ModulePath across `from foo`, `from foo::bar`,
                // and `from crate::math::vec2` (skipping whitespace between).
                if self.last_significant_is_from() {
                    kind = TokenKind::ModulePath;
                } else if self.last_significant_kind() == Some(TokenKind::ModulePath) {
                    self.add_to_value(&value);
                    return Consumed::Consumed(consumed);
                } else if self.value(true) != Some(" ".to_string()) {
                    self.add_to_value(&value);
                    return Consumed::Consumed(consumed);
                } else {
                    kind = TokenKind::ModuleVar;
                }
            } else {
                match self.last_token() {
                    Some(token) if token.value == "func" => kind = TokenKind::ReturnType,
                    Some(_) if self.end_kind() == Some(TokenKind::ParametersEnd) => {
                        if self.value(true) == Some(":".to_string()) {
                            if self.current_char() == '?' || self.current_char() == '!' {
                                let ch = self.current_char();
                                self.next_char();
                                value.push(ch);
                            }

                            kind = TokenKind::ParamType
                        } else {
                            kind = TokenKind::Param
                        }
                    }
                    _ => kind = TokenKind::Identifier,
                }
            }
        }

        if consumed > 0 {
            self.token(kind, value);
        }

        Consumed::consume(consumed)
    }

    pub fn whitespace_token(&mut self) -> Consumed {
        let mut consumed = 0;
        let mut value = String::new();
        let kind = TokenKind::Whitespace;

        if self.current_char() == ' ' {
            value.push(self.current_char());
            self.next_char();
            consumed += 1;

            while self.current_char() == ' ' && self.chunk_column < self.chunk.len() {
                value.push(self.current_char());
                self.next_char();
                consumed += 1;
            }
        }

        self.token(kind, value);

        Consumed::consume(consumed)
    }

    pub fn line_break_token(&mut self) -> Consumed {
        let mut consumed = 0;
        let mut value = String::new();
        let kind = TokenKind::Newline;

        if self.current_char() == '\n' && self.kind() != Some(TokenKind::Newline) {
            // A line ending in a binary/infix operator (`a &&`, `x +`, `obj.`)
            // or `::` is a *continuation*, not a statement end — appending `;`
            // would produce `a &&;`. Postfix operators (`?`, `++`, `--`) DO end
            // a statement, so they keep the `;`.
            let ends_with_continuation = match self.last_token() {
                Some(t) if t.kind == TokenKind::Dot => true,
                Some(t) if t.kind == TokenKind::Operator => {
                    !matches!(t.value.as_str(), "?" | "++" | "--")
                }
                _ => false,
            };
            match self.kind() {
                _ if ends_with_continuation
                    || (self.expect_match_brace && self.match_paren_depth == 0)
                    || matches!(
                        self.end_kind(),
                        Some(TokenKind::ParametersEnd)
                            | Some(TokenKind::ParenthesesEnd)
                            | Some(TokenKind::BracketEnd)
                    ) =>
                {
                    value.push(self.current_char());
                }
                // A `}` that closed a struct literal in value position
                // (`mut p = Point { x: 1, y: 2 }`) is an EXPRESSION and needs a
                // terminator, unlike a block close (`if {...}`, fn body). Pick
                // `,` when that literal is itself a field value inside an
                // enclosing match arm / struct literal, else `;`.
                Some(TokenKind::BraceEnd) if self.last_closed_brace_was_struct => {
                    let separator = if matches!(self.brace_is_match.last(), Some(&true))
                        || matches!(self.brace_is_struct.last(), Some(&true))
                    {
                        ","
                    } else {
                        ";"
                    };
                    value.push_str(&format!("{}{}", separator, self.current_char()));
                }
                Some(TokenKind::BraceStart) |
                Some(TokenKind::BracketStart) |
                Some(TokenKind::ParenthesesStart) |
                Some(TokenKind::ParametersStart) |
                Some(TokenKind::BraceEnd) |
                // `,` already separates items (function args, match arms,
                // collection literals); appending a `;` would produce `,;`
                // which Rust rejects inside match blocks.
                Some(TokenKind::Comma) => {
                    value.push(self.current_char());
                },
                _ => {
                    // Inside a `match` body, line endings between arms must
                    // be `,` not `;` — `_ => 2;` is a parse error in Rust,
                    // while `_ => 2,` is correct (and a trailing comma is
                    // fine right before `}`). The same holds for the fields of
                    // a multi-line struct literal (`Vec2 {\n x: 1,\n y: 2\n}`):
                    // a `;` after the last field would break it, a `,` is fine.
                    let separator = if matches!(self.brace_is_match.last(), Some(&true))
                        || matches!(self.brace_is_struct.last(), Some(&true))
                    {
                        ","
                    } else {
                        ";"
                    };
                    value.push_str(&format!("{}{}", separator, self.current_char()));
                }
            }
            self.next_char();
            consumed += 1;

            if self.seen_import {
                self.seen_import = false;
                if self.source_ranges.is_none() {
                    self.set_kind(TokenKind::ModulePath);
                }
            }
        } else if self.current_char() == '\n' {
            value.push(self.current_char());
            self.next_char();
            consumed += 1;
        }

        self.token(kind, value);

        Consumed::consume(consumed)
    }

    pub fn comment_token(&mut self) -> Consumed {
        let mut consumed = 0;
        let mut value = String::new();

        if self.current_char() == '/' && self.peek() == '/' {
            value.push(self.current_char());
            self.next_char();
            consumed += 1;

            value.push(self.current_char());
            self.next_char();
            consumed += 1;

            // Doc comment (like Rust): `///` (outer) or `//!` (inner), but NOT
            // `////` (which is a plain comment). Doc comments are preserved
            // through transpilation and surfaced by the LSP; `//` is dropped.
            let is_doc =
                (self.current_char() == '/' && self.peek() != '/') || self.current_char() == '!';
            let kind = if is_doc {
                TokenKind::DocComment
            } else {
                TokenKind::Comment
            };

            while self.current_char() != '\n' && self.current_char() != '\0' {
                value.push(self.current_char());
                self.next_char();
                consumed += 1;
            }

            self.token(kind, value);
        }

        Consumed::consume(consumed)
    }

    pub fn regex_token(&mut self) -> Consumed {
        let mut consumed = 0;
        let mut value = String::new();
        let kind = TokenKind::Regex;

        // Only consider regex if it starts with '/'
        if self.current_char() != '/' {
            return Consumed::consume(0);
        }

        // Check if it's not a comment (//), compound assignment (/=), or spaced division (/ )
        if self.peek() == '/' || self.peek() == ' ' || self.peek() == '=' {
            return Consumed::consume(0);
        }

        // Division vs. regex disambiguation (JS-style): a `/` is the DIVISION
        // operator when it follows an operand — an identifier, number, string,
        // or a closing `)` / `]`. A regex literal `/.../ ` is only recognised
        // when a value is expected (start of expression: after `=`, `(`, `,`,
        // an operator, `return`, etc.). Without this, `a / b` lexed `/ b /...`
        // as a regex and arithmetic division was broken.
        let last_significant = self.tokens.iter().rev().find(|t| {
            !matches!(
                t.kind,
                TokenKind::Whitespace
                    | TokenKind::Newline
                    | TokenKind::Comment
                    | TokenKind::DocComment
            )
        });
        if let Some(prev) = last_significant {
            // `Param` covers field names after `.` (`self.size.x / 2`); bare
            // `self` / bool keywords are operands too. Do NOT treat `return`
            // or other statement keywords as operands — `/foo/` after them
            // is a regex literal.
            let prev_is_operand = matches!(
                prev.kind,
                TokenKind::Identifier
                    | TokenKind::Param
                    | TokenKind::ParamType
                    | TokenKind::ReturnType
                    | TokenKind::Number
                    | TokenKind::String
                    | TokenKind::InterpolatedString
                    | TokenKind::ParenthesesEnd
                    | TokenKind::ParametersEnd
                    | TokenKind::BracketEnd
                    | TokenKind::BraceEnd
            ) || (prev.kind == TokenKind::Keyword
                && matches!(
                    prev.value.as_str(),
                    "self"
                        | "true"
                        | "false"
                        | "f32"
                        | "f64"
                        | "i32"
                        | "i64"
                        | "u32"
                        | "u64"
                        | "usize"
                        | "isize"
                        | "u8"
                        | "u16"
                        | "i8"
                        | "i16"
                ));
            if prev_is_operand {
                // Division — let operator_token handle the `/`.
                return Consumed::consume(0);
            }
        }

        let remaining_chunk = &self.chunk[self.chunk_column..];

        // Check again in chunk if it's a comment
        if remaining_chunk.starts_with("//") {
            return Consumed::consume(0);
        }

        if let Some(cap) = REGEX_LITERAL.captures(remaining_chunk) {
            let start = cap.get(1).unwrap().start();
            let end_cap = cap.get(3);

            if end_cap.is_none() {
                self.error("Unterminated regex literal");
                return Consumed::consume(0);
            }

            let end = end_cap.unwrap().end();
            value.push_str(&remaining_chunk[start..end]);
            consumed = end - start;

            // Advance chunk_column instead of draining
            for _ in 0..consumed {
                self.next_char();
            }
        }

        self.token(kind, value);

        Consumed::consume(consumed as isize)
    }

    pub fn error(&mut self, message: &str) {
        // Collect errors instead of aborting the process. The cforge CLI
        // surfaces these and exits; the LSP turns them into diagnostics.
        let (line, column, _) = self.get_line_and_column(self.chunk_column);
        let formatted = format!("{}\nLine: {}:{}", message, line + 1, column + 1);
        self.errors.push(formatted);
    }

    pub fn value(&self, use_origin: bool) -> Option<String> {
        let token = self.tokens.last();

        token?;

        let token = token.unwrap();
        let value = token.value.clone();
        let origin = token.origin.clone();

        if use_origin && origin.is_some() {
            return Some(origin.unwrap().value.clone());
        }

        Some(value)
    }

    pub fn add_to_value(&mut self, value: &str) {
        if self.last_token().is_none() {
            return;
        }

        let token = self.tokens.last_mut().unwrap();
        token.value.push_str(value);
    }

    pub fn last_token(&self) -> Option<&Token> {
        self.tokens
            .iter()
            .rfind(|t| t.kind != TokenKind::Whitespace)
    }

    /// Last token that isn't whitespace / newline / comment — used so
    /// `from   crate::…` still sees `from` across spaces.
    fn last_significant(&self) -> Option<&Token> {
        self.tokens.iter().rev().find(|t| {
            !matches!(
                t.kind,
                TokenKind::Whitespace
                    | TokenKind::Newline
                    | TokenKind::Comment
                    | TokenKind::DocComment
            )
        })
    }

    fn last_significant_kind(&self) -> Option<TokenKind> {
        self.last_significant().map(|t| t.kind)
    }

    fn last_significant_is_from(&self) -> bool {
        self.last_significant()
            .map(|t| t.kind == TokenKind::From || t.value == "from")
            .unwrap_or(false)
    }

    /// Value of the second-to-last non-whitespace token, if any.
    fn second_last_nonws_value(&self) -> Option<String> {
        self.tokens
            .iter()
            .rev()
            .filter(|t| t.kind != TokenKind::Whitespace)
            .nth(1)
            .map(|t| t.value.clone())
    }

    pub fn token(&mut self, kind: TokenKind, value: String) -> &mut Token {
        let length = value.len();
        if self.pending_repeat.is_some()
            && matches!(
                kind,
                TokenKind::Newline | TokenKind::Semicolon | TokenKind::BraceEnd
            )
        {
            self.pending_repeat = None;
        }

        // If the length is 0, we want to modify the last token
        if length == 0 {
            if self.tokens.is_empty() {
                return self.token(TokenKind::Unknown, " ".to_string());
            }

            return self.tokens.last_mut().unwrap();
        }

        // The `last_closed_brace_was_struct` flag is set when a `}` closes a
        // struct literal and read by the very next `line_break_token`. Keep it
        // alive across the closing `}` itself, intervening whitespace, and the
        // terminating newline; clear it as soon as any other token appears so a
        // later, unrelated `}`-less statement doesn't pick up a stale `;`.
        if !matches!(
            kind,
            TokenKind::BraceEnd | TokenKind::Newline | TokenKind::Whitespace
        ) {
            self.last_closed_brace_was_struct = false;
        }

        let mut token = Token::new(kind, value, length, Data::None, false);
        token.set_location_data(self.create_location_data(self.chunk_offset, length));

        match kind {
            TokenKind::BraceStart
            | TokenKind::BracketStart
            | TokenKind::ParametersStart
            | TokenKind::ParenthesesStart => {
                self.last_end().unwrap().set_origin(token.clone());
            }
            _ => {}
        }

        self.tokens.push(token);
        self.tokens.last_mut().unwrap()
    }

    pub fn skip_end(&mut self) {
        self.ends.pop();
    }

    pub fn last_end(&mut self) -> Option<&mut Token> {
        self.ends.last_mut()
    }

    pub fn end(&mut self, kind: TokenKind, value: String) -> &mut EndToken {
        let length = value.len();
        self.ends
            .push(EndToken::new_end(kind, value, length, Data::None));
        self.ends.last_mut().unwrap()
    }

    pub fn set_kind(&mut self, kind: TokenKind) {
        let token = self.tokens.last_mut();

        if token.is_some() {
            token.unwrap().kind = kind;
        }
    }

    pub fn kind(&self) -> Option<TokenKind> {
        self.tokens.last().map(|token| token.kind)
    }

    pub fn end_kind(&self) -> Option<TokenKind> {
        self.ends.last().map(|token| token.kind)
    }

    pub fn create_location_data(&self, offset_in_chunk: usize, length: usize) -> LocationData {
        let last_char = if length > 0 { length - 1 } else { 0 };

        let (first_line, first_column, range_start) = self.get_line_and_column(offset_in_chunk);
        let (last_line, last_column, end_offset) =
            self.get_line_and_column(offset_in_chunk + last_char);

        let range = (
            range_start,
            if length > 0 {
                end_offset + 1
            } else {
                end_offset
            },
        );

        LocationData {
            first_line,
            first_column,
            last_line,
            last_column,
            range,
        }
    }

    pub fn get_location_data_compensation(&self, start: usize, mut end: usize) -> usize {
        // Every read below is `get(current)` with `current >= start`; past the
        // table's end they're all `None`, so the sum is 0. Without this the
        // `start == end` case spun the full 1000-iteration cap on every token
        // (the table is empty unless the source had `\r` / a BOM).
        if start < end || start >= self.location_data_compensations.len() {
            return 0;
        }
        let mut total_compensation = 0;
        let initial_end = end;
        let mut current = start;
        let mut iterations = 0;

        while start >= end && iterations < 1000 && current < self.location_data_compensations.len()
        {
            iterations += 1;

            if current == end && start != initial_end {
                break;
            }

            let compensation = self.location_data_compensations.get(current);

            if compensation.is_some() {
                let compensation = compensation.unwrap();
                total_compensation += compensation;
                end += compensation;
            }

            current += 1;

            // Additional safety condition
            if current >= self.source.len() + 1000 {
                break;
            }
        }

        total_compensation
    }

    pub fn get_line_and_column(&self, offset: usize) -> (isize, usize, usize) {
        let absolute = self.chunk_offset + offset;
        let compensation = self.get_location_data_compensation(self.chunk_offset, absolute);
        // Spans use byte offsets. Do not count the partial bytes of a UTF-8
        // scalar if a generated token ends in the middle of one.
        let mut end = offset.min(self.chunk.len());
        while !self.chunk.is_char_boundary(end) {
            end -= 1;
        }
        let lines = self.newline_ends.partition_point(|&next| next <= end);
        let column = if lines == 0 {
            self.chunk_column + end + compensation
        } else {
            let col = end - self.newline_ends[lines - 1];
            // A prefix containing a newline has col < offset, so the former
            // previous-lines compensation (start < end) is always zero.
            col + self.get_location_data_compensation(absolute - col, absolute)
        };
        (
            self.chunk_line + lines as isize,
            column,
            absolute + compensation,
        )
    }

    pub fn count_occurrences(&self, string: &str, substr: &str) -> usize {
        if substr.is_empty() {
            return usize::MAX; // Use usize::MAX to represent infinity
        }
        let mut num = 0;
        let mut pos = 0;

        while let Some(p) = string[pos..].find(substr) {
            num += 1;
            pos += p + 1; // Increment position to continue search
        }

        num
    }

    pub fn clean_source(&mut self) {
        let prefix_offset = usize::from(self.source.starts_with('\u{feff}'));
        if prefix_offset != 0 {
            self.source.remove(0);
            self.location_data_compensations.push(1);
        }

        let trimmed = self.source.trim_end().len();
        if trimmed < self.source.len() {
            self.source.truncate(trimmed);
            self.chunk_line -= 1;
            self.location_data_compensations.insert(
                0,
                self.location_data_compensations.first().unwrap_or(&1) - 1,
            );
        }

        if memchr::memchr(b'\r', self.source.as_bytes()).is_some() {
            for i in memchr::memchr_iter(b'\r', self.source.as_bytes()) {
                let offset = prefix_offset + i;
                self.location_data_compensations.resize(offset + 1, 0);
                self.location_data_compensations[offset] = 1;
            }
            self.source.retain(|ch| ch != '\r');
        }
    }

    fn current_char(&self) -> char {
        // Use proper UTF-8 indexing.
        if self.chunk_column >= self.chunk.len() {
            // Past end of chunk — return NUL so identifier/number loops
            // terminate. Earlier code returned `chunk[0]` here, which made
            // a source ending in `[A-Za-z_]` re-enter the identifier
            // scanner forever (`current_char()` kept yielding the file's
            // first char while `next_char()` clamped at `chunk.len()`).
            return '\0';
        }
        if self.chunk.is_char_boundary(self.chunk_column) {
            self.chunk[self.chunk_column..]
                .chars()
                .next()
                .unwrap_or('\0')
        } else {
            // Misaligned UTF-8 position (shouldn't normally happen).
            '\0'
        }
    }

    /// Peek the next non-space/tab character from the current chunk position
    /// without advancing. Used to disambiguate `func name(...)` (void return)
    /// from `func Type name(...)`: if a `(` immediately follows the first
    /// identifier after `func`, that identifier is the function name.
    fn peek_significant_char(&self) -> Option<char> {
        let mut start = self.chunk_column;
        if start > self.chunk.len() {
            return None;
        }
        while !self.chunk.is_char_boundary(start) {
            start += 1;
        }
        self.chunk[start..]
            .chars()
            .find(|ch| *ch != ' ' && *ch != '\t')
    }

    fn next_char(&mut self) {
        // Advance the cursor, not an iterator over the processed prefix of
        // the line. If a recovery path left it inside UTF-8, skip only the
        // continuation bytes instead of starting the search at byte zero.
        if self.chunk_column >= self.chunk.len() {
            return;
        }
        self.chunk_column += 1;
        while !self.chunk.is_char_boundary(self.chunk_column) {
            self.chunk_column += 1;
        }
    }

    fn peek(&mut self) -> char {
        let target = self.chunk_column + 1;
        let (ordinal, byte) = self.peek_cursor;
        let (ordinal, byte) = if target < ordinal {
            (0, 0)
        } else {
            (ordinal, byte)
        };
        // On the common ASCII path the ordinal and the byte offset coincide.
        let step = target - ordinal;
        let rest = &self.chunk[byte..];
        let advance = if rest.as_bytes().get(..step).is_some_and(|s| s.is_ascii()) {
            step
        } else {
            rest.char_indices().nth(step).map_or(rest.len(), |(i, _)| i)
        };
        self.peek_cursor = (target, byte + advance);
        rest[advance..].chars().next().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::Tokenizer;

    #[test]
    fn logical_lines_preserve_utf8_raw_strings_attributes_and_comment_boundaries() {
        let lines = [
            "a".repeat(257) + "\r\n",
            "  // a quote \" inside a comment\n".to_owned(),
            "s = r#\"café\nβ\"#\n".to_owned(),
            "#[needs(\n    io\n)]\n".to_owned(),
            "return 42".to_owned(),
        ];
        let input = Tokenizer::new_inner(lines.concat(), true);
        let mut start = 0;
        for line in lines {
            let end = start + line.len();
            assert_eq!(input.find_logical_line_end(start), end);
            start = end;
        }
    }

    #[test]
    fn cursor_advances_like_legacy_scan_at_every_utf8_byte() {
        for chunk in [
            "",
            "func next() {\r\n",
            "\t🙂 ñ 中文 \"🧪[]\" \r\n",
            "func int α() { 7 }",
        ] {
            let mut tokenizer = Tokenizer::new(String::new());
            tokenizer.source = chunk.to_owned();
            tokenizer.load_chunk(chunk.len());
            for at in 0..=chunk.len() {
                tokenizer.chunk_column = at;
                assert_eq!(
                    tokenizer.peek(),
                    chunk.chars().nth(at + 1).unwrap_or_default()
                );
                let expected_peek = chunk
                    .char_indices()
                    .find(|&(position, ch)| position >= at && ch != ' ' && ch != '\t')
                    .map(|(_, ch)| ch);
                assert_eq!(tokenizer.peek_significant_char(), expected_peek);
                let expected_next = chunk
                    .char_indices()
                    .find(|&(position, _)| position > at)
                    .map_or(chunk.len(), |(position, _)| position);
                tokenizer.next_char();
                assert_eq!(tokenizer.chunk_column, expected_next);
            }
        }
    }

    #[test]
    fn windows_lines_use_a_source_sized_offset_table() {
        let source = "mut score = score + 1\r\n".repeat(256) + "score";
        let source_bytes = source.len();
        let tokenizer = Tokenizer::new(source);
        assert_eq!(tokenizer.source.matches('\n').count(), 256);
        assert!(!tokenizer.source.contains('\r'));
        assert!(tokenizer.location_data_compensations.len() <= source_bytes);
    }
}
