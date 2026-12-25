//! Lexer shared by the precise translator and the Rust porter. Mikasa and Rust share their
//! lexical structure, so one lexer serves both directions. Comments are kept out of the token
//! list (the translators edit the original text, so comments survive untouched).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ident,
    Lifetime,
    Literal,
    Punct,
    Open,
    Close,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: Kind,
    pub text: String,
    pub start: usize,
    pub end: usize,
    /// 1-based line of the first byte.
    pub line: usize,
    /// Whether a line break separates this token from the previous one.
    pub line_start: bool,
    /// Indentation (in columns, tabs count as 4) of the line this token starts on.
    pub indent: usize,
}

impl Token {
    pub fn is(&self, text: &str) -> bool {
        self.text == text
    }
}

#[derive(Debug)]
pub struct LexError {
    pub message: String,
    pub line: usize,
}

const PUNCTS: &[&str] = &[
    "<<=", ">>=", "...", "..=", "::", "->", "=>", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=",
    "*=", "/=", "%=", "^=", "&=", "|=", "..",
];

pub fn lex(src: &str) -> Result<Vec<Token>, LexError> {
    let bytes = src.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut line = 1;
    let mut line_begin = 0;
    let mut saw_newline = true;
    let indent_of = |begin: usize| -> usize {
        let mut col = 0;
        for &b in &bytes[begin..] {
            match b {
                b' ' => col += 1,
                b'\t' => col += 4,
                _ => break,
            }
        }
        col
    };
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            line += 1;
            i += 1;
            line_begin = i;
            saw_newline = true;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let mut depth = 0;
            while i < bytes.len() {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if bytes[i] == b'\n' {
                        line += 1;
                        line_begin = i + 1;
                        saw_newline = true;
                    }
                    i += 1;
                }
            }
            continue;
        }
        let start = i;
        let tok_line = line;
        let indent = indent_of(line_begin);
        let kind;
        if let Some(end) = raw_string_end(bytes, i) {
            i = end;
            kind = Kind::Literal;
        } else if b == b'"'
            || (b == b'b' && bytes.get(i + 1) == Some(&b'"'))
            || (b == b'c' && bytes.get(i + 1) == Some(&b'"'))
        {
            if b != b'"' {
                i += 1;
            }
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\\' {
                    i += 1;
                }
                if i < bytes.len() && bytes[i] == b'\n' {
                    line += 1;
                    line_begin = i + 1;
                }
                i += 1;
            }
            if i >= bytes.len() {
                return Err(LexError {
                    message: "unterminated string".into(),
                    line: tok_line,
                });
            }
            i += 1;
            i = suffix_end(bytes, i);
            kind = Kind::Literal;
        } else if b == b'\'' || (b == b'b' && bytes.get(i + 1) == Some(&b'\'')) {
            let q = if b == b'b' { i + 1 } else { i };
            match char_literal_end(src, q) {
                Some(end) => {
                    i = end;
                    kind = Kind::Literal;
                }
                None if b == b'\'' => {
                    i += 1;
                    while i < bytes.len() && (bytes[i] == b'_' || bytes[i].is_ascii_alphanumeric())
                    {
                        i += 1;
                    }
                    kind = Kind::Lifetime;
                }
                None => {
                    return Err(LexError {
                        message: "bad byte literal".into(),
                        line: tok_line,
                    });
                }
            }
        } else if b.is_ascii_digit() {
            i += 1;
            while i < bytes.len() {
                let c = bytes[i];
                if c.is_ascii_alphanumeric()
                    || c == b'_'
                    || (c == b'.'
                        && bytes.get(i + 1).is_some_and(|d| d.is_ascii_digit())
                        && !src[start..i].contains('.'))
                {
                    i += 1;
                } else if c == b'.'
                    && !src[start..i].contains('.')
                    && !bytes.get(i + 1).is_some_and(|d| {
                        *d == b'.' || *d == b'_' || d.is_ascii_alphabetic() || *d >= 0x80
                    })
                {
                    // `22.` is a float literal.
                    i += 1;
                    break;
                } else if (c == b'+' || c == b'-')
                    && matches!(bytes[i - 1], b'e' | b'E')
                    && !src[start..i].starts_with("0x")
                {
                    i += 1;
                } else {
                    break;
                }
            }
            kind = Kind::Literal;
        } else if b == b'_' || b.is_ascii_alphabetic() || b >= 0x80 {
            if b == b'r'
                && bytes.get(i + 1) == Some(&b'#')
                && bytes
                    .get(i + 2)
                    .is_some_and(|c| *c == b'_' || c.is_ascii_alphabetic())
            {
                i += 2;
            }
            while i < bytes.len()
                && (bytes[i] == b'_' || bytes[i].is_ascii_alphanumeric() || bytes[i] >= 0x80)
            {
                i += 1;
            }
            kind = Kind::Ident;
        } else if matches!(b, b'(' | b'[' | b'{') {
            i += 1;
            kind = Kind::Open;
        } else if matches!(b, b')' | b']' | b'}') {
            i += 1;
            kind = Kind::Close;
        } else {
            let rest = &src[i..];
            let len = PUNCTS
                .iter()
                .find(|p| rest.starts_with(**p))
                .map_or(1, |p| p.len());
            i += len;
            kind = Kind::Punct;
        }
        tokens.push(Token {
            kind,
            text: src[start..i].to_string(),
            start,
            end: i,
            line: tok_line,
            line_start: saw_newline,
            indent,
        });
        saw_newline = false;
    }
    Ok(tokens)
}

fn suffix_end(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && (bytes[i] == b'_' || bytes[i].is_ascii_alphanumeric()) {
        i += 1;
    }
    i
}

/// End of `r"..."`, `r#"..."#`, `br"..."`, `cr"..."` starting at `i`.
fn raw_string_end(bytes: &[u8], i: usize) -> Option<usize> {
    let mut j = i;
    if matches!(bytes.get(j), Some(b'b') | Some(b'c')) {
        j += 1;
    }
    if bytes.get(j) != Some(&b'r') {
        return None;
    }
    j += 1;
    let mut hashes = 0;
    while bytes.get(j) == Some(&b'#') {
        hashes += 1;
        j += 1;
    }
    if bytes.get(j) != Some(&b'"') {
        return None;
    }
    j += 1;
    loop {
        if j >= bytes.len() {
            return None;
        }
        if bytes[j] == b'"' && (0..hashes).all(|h| bytes.get(j + 1 + h) == Some(&b'#')) {
            return Some(suffix_end(bytes, j + 1 + hashes));
        }
        j += 1;
    }
}

/// End of a char literal whose opening quote is at `q`, or None when it is a lifetime/label.
fn char_literal_end(src: &str, q: usize) -> Option<usize> {
    let rest = &src[q + 1..];
    let mut chars = rest.char_indices();
    let (_, c) = chars.next()?;
    if c == '\\' {
        let close = rest.find('\'')?;
        let close = if close == 1 {
            rest[2..].find('\'')? + 2
        } else {
            close
        };
        return Some(q + 1 + close + 1);
    }
    let (next_idx, next) = chars.next()?;
    if next == '\'' {
        return Some(q + 1 + next_idx + 1);
    }
    None
}

/// Whether `text` is an identifier spelled in ALL_CAPS (a static or constant, never a local).
/// `a.b`, `a::b`: `b` names a field, method or path item, never a local binding.
pub fn is_path_segment(tokens: &[Token], i: usize) -> bool {
    i > 0 && matches!(tokens[i - 1].text.as_str(), "." | "::")
}

pub fn is_all_caps(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_uppercase()) && !text.chars().any(|c| c.is_ascii_lowercase())
}

pub const KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "func", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut",
    "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "union", "unsafe", "use", "where", "while", "void",
];

pub fn is_keyword(text: &str) -> bool {
    KEYWORDS.contains(&text)
}
