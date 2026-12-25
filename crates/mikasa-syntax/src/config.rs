//! Compile-time target selection for top-level Mikasa declarations and imports.
//!
//! A false guard removes the entire item *before* parsing bodies or resolving
//! imports. A true guard removes only the config attribute. Non-config
//! attributes attached to enabled items remain unchanged. Source ranges are
//! masked byte-for-byte, retaining CR and LF for downstream diagnostics.
//!
//! The normal tokenizer supplies lexical structure (including literals and
//! comments). This pass parses only the config predicate grammar and balances
//! delimiters to find an item's extent; it doesn't parse Mikasa expressions.
#![forbid(unsafe_code)]

use crate::{
    ast::Span,
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer, tokens::Token},
};
use std::{borrow::Cow, fmt, ops::Range};

/// The selected compilation target, not necessarily the host machine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConfigTarget<'a> {
    pub os: &'a str,
    pub arch: &'a str,
    pub family: &'a str,
    pub backend: &'a str,
}

impl<'a> ConfigTarget<'a> {
    pub const fn new(os: &'a str, arch: &'a str, family: &'a str, backend: &'a str) -> Self {
        Self {
            os,
            arch,
            family,
            backend,
        }
    }

    /// Target matching this running compiler. Use `new` when cross-compiling.
    pub const fn host(backend: &'a str) -> Self {
        Self::new(
            std::env::consts::OS,
            std::env::consts::ARCH,
            std::env::consts::FAMILY,
            backend,
        )
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct ConfigError {
    pub span: Span,
    pub message: String,
}

impl ConfigError {
    fn at(range: Range<usize>, message: impl Into<String>) -> Self {
        Self {
            span: Span {
                start: u32::try_from(range.start).unwrap_or(u32::MAX),
                end: u32::try_from(range.end).unwrap_or(u32::MAX),
            },
            message: message.into(),
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "config @ {}..{}: {}",
            self.span.start, self.span.end, self.message
        )
    }
}

impl std::error::Error for ConfigError {}

/// Filter source for a target. With no real config attributes, this borrows
/// the original input and does not allocate an output copy.
pub fn filter_source<'s>(
    input: &'s str,
    target: ConfigTarget<'_>,
) -> Result<Cow<'s, str>, ConfigError> {
    // Nearly all files have no config. This is only a cheap negative test:
    // actual attributes are recognized by the existing lexer, not by search.
    if !input.contains('#') || !input.contains("config") {
        return Ok(Cow::Borrowed(input));
    }
    let tokens: Vec<_> = Tokenizer::source_tokens(input)
        .filter(|(t, r)| {
            !r.is_empty()
                && !matches!(
                    t.kind,
                    TokenKind::Whitespace
                        | TokenKind::Comment
                        | TokenKind::DocComment
                        | TokenKind::Eof
                )
        })
        .collect();
    let mut masks = Vec::new();
    let mut nesting = Vec::new();
    let mut at_item_start = true;
    let mut i = 0;
    while let Some(t) = tokens.get(i) {
        if attribute(t).is_some() && at_item_start && nesting.is_empty() {
            // Collect *all* attached attributes first so a false guard also
            // removes neighbouring derives/visibility decorations.
            let start = t.1.start;
            let mut active = true;
            let mut guard = None;
            while let Some((attr, cursor)) = tokens.get(i).map(|t| (attribute(t), t)) {
                let Some(text) = attr else { break };
                if let Some(predicate) = config_attribute(text) {
                    active &= evaluate(predicate, target, cursor.1.clone())?;
                    guard = Some(cursor.1.clone());
                    masks.push(cursor.1.clone());
                }
                i = skip_newlines(&tokens, i + 1);
            }
            if let Some(guard) = guard {
                let end = item_end(&tokens, i, guard.clone())?;
                let declaration_is_macro = tokens.get(i).is_some_and(|t| t.0.value == "macro");
                for j in i..end {
                    if !declaration_is_macro && is_config_marker_at(&tokens, j) {
                        return Err(ConfigError::at(
                            tokens[j].1.clone(),
                            "config is only allowed before a top-level declaration or import",
                        ));
                    }
                }
                if !active {
                    masks.push(start..tokens[end - 1].1.end);
                }
                i = end;
                at_item_start = true;
            }
            continue;
        }
        // A macro template is itself not executable source. Its config
        // attributes are evaluated only if the template is expanded.
        if t.0.value == "macro" && at_item_start && nesting.is_empty() {
            i = item_end(&tokens, i, t.1.clone())?;
            at_item_start = true;
            continue;
        }
        if is_config_marker_at(&tokens, i) {
            return Err(ConfigError::at(
                t.1.clone(),
                "expected a complete #[config(predicate)] before a top-level declaration or import",
            ));
        }
        if let Some(close) = opener(t) {
            nesting.push(close);
            at_item_start = false;
        } else if let Some(close) = closer(t) {
            // A malformed unguarded item remains the ordinary parser's
            // responsibility. Don't claim to recover a guarded item inside
            // an unmatched delimiter.
            if nesting.last() == Some(&close) {
                nesting.pop();
            }
            at_item_start = nesting.is_empty() && close == '}';
        } else if t.0.kind == TokenKind::Semicolon {
            at_item_start = nesting.is_empty();
        } else if t.0.kind == TokenKind::Newline {
            // The lexer marks actual statement ends with an implicit ';'.
            // A naked newline after an operator is a continuation.
            if nesting.is_empty() && t.0.value.contains(';') {
                at_item_start = true;
            }
        } else {
            at_item_start = false;
        }
        i += 1;
    }
    if masks.is_empty() {
        return Ok(Cow::Borrowed(input));
    }
    let mut output = input.as_bytes().to_vec();
    for range in masks {
        for b in &mut output[range] {
            if !matches!(*b, b'\r' | b'\n') {
                *b = b' ';
            }
        }
    }
    // Every masked range starts and ends at a lexeme boundary. Its contents
    // become only ASCII spaces and original line breaks, never partial UTF-8.
    let output = String::from_utf8(output).map_err(|e| {
        let pos = e.utf8_error().valid_up_to();
        ConfigError::at(pos..pos, "internal error: invalid config source range")
    })?;
    Ok(Cow::Owned(output))
}

pub(crate) type Lexeme = (Token, Range<usize>);

pub(crate) fn attribute(t: &Lexeme) -> Option<&str> {
    (t.0.kind == TokenKind::Attribute).then_some(t.0.value.as_str())
}

// Return the text after the exact name, including the closing bracket.
// In particular, #[configuration(...)] is not our attribute.
fn config_attribute(text: &str) -> Option<&str> {
    let rest = predicate_trivia(text.strip_prefix("#[")?).strip_prefix("config")?;
    if rest.starts_with(|c: char| c.is_alphanumeric() || c == '_') {
        return None;
    }
    Some(rest)
}

fn is_config_marker_at(tokens: &[Lexeme], i: usize) -> bool {
    let t = &tokens[i];
    if attribute(t).and_then(config_attribute).is_some() {
        return true;
    }
    // Partial or forbidden inner attribute: the lexer retains the otherwise
    // dropped "#", so it can never vanish as a quiet platform bypass.
    if t.0.value != "#" {
        return false;
    }
    let mut next = skip_newlines(tokens, i + 1);
    if tokens.get(next).is_some_and(|t| t.0.value == "!") {
        next = skip_newlines(tokens, next + 1);
    }
    tokens.get(next).is_some_and(|t| opener(t) == Some(']'))
        && tokens
            .get(skip_newlines(tokens, next + 1))
            .is_some_and(|t| t.0.value == "config")
}

pub(crate) fn skip_newlines(tokens: &[Lexeme], mut i: usize) -> usize {
    while tokens
        .get(i)
        .is_some_and(|t| t.0.kind == TokenKind::Newline)
    {
        i += 1;
    }
    i
}

pub(crate) fn opener(t: &Lexeme) -> Option<char> {
    match t.0.kind {
        TokenKind::BraceStart => Some('}'),
        TokenKind::BracketStart => Some(']'),
        TokenKind::ParametersStart | TokenKind::ParenthesesStart => Some(')'),
        _ => None,
    }
}

pub(crate) fn closer(t: &Lexeme) -> Option<char> {
    match t.0.kind {
        TokenKind::BraceEnd => Some('}'),
        TokenKind::BracketEnd => Some(']'),
        TokenKind::ParametersEnd | TokenKind::ParenthesesEnd => Some(')'),
        _ => None,
    }
}

/// Find where the guarded declaration ends, skipping balanced type/argument
/// delimiters. This is deliberately not an expression or declaration parser.
pub(crate) fn item_end(
    tokens: &[Lexeme],
    start: usize,
    guard: Range<usize>,
) -> Result<usize, ConfigError> {
    let err = |m| ConfigError::at(guard.clone(), m);
    let mut head = start;
    while tokens
        .get(head)
        .is_some_and(|t| matches!(t.0.value.as_str(), "pub" | "public" | "unsafe" | "async"))
    {
        head = skip_newlines(tokens, head + 1);
        if tokens.get(head).is_some_and(|t| opener(t) == Some(')')) {
            // pub(crate) in the Rust-compatible surface.
            head = skip_newlines(tokens, balanced(tokens, head, &guard)?);
        }
    }
    let kind = tokens
        .get(head)
        .map(|t| t.0.value.as_str())
        .unwrap_or_default();
    match kind {
        "import" | "use" => {
            let first = skip_newlines(tokens, head + 1);
            if tokens.get(first).is_some_and(|t| opener(t) == Some(')')) {
                let mut end = balanced(tokens, first, &guard)?;
                if tokens
                    .get(end)
                    .is_some_and(|t| t.0.kind == TokenKind::Semicolon)
                {
                    end += 1;
                }
                Ok(end)
            } else {
                statement_end(tokens, head + 1, &guard)
            }
        }
        "comptime_const" | "comptime_assert" => {
            let first = skip_newlines(tokens, head + 1);
            if tokens.get(first).and_then(opener) != Some(')') {
                return Err(err(
                    "expected complete compile-time declaration after config",
                ));
            }
            let mut end = balanced(tokens, first, &guard)?;
            if tokens
                .get(end)
                .is_some_and(|t| t.0.kind == TokenKind::Semicolon)
            {
                end += 1;
            }
            Ok(end)
        }
        "type" | "const" | "static" => statement_end(tokens, head + 1, &guard),
        "func" | "fn" | "struct" | "class" | "enum" | "trait" | "impl" | "view" | "app" | "App"
        | "macro" | "extern" => {
            let mut i = head + 1;
            while let Some(t) = tokens.get(i) {
                if attribute(t).is_some() || closer(t).is_some() || t.0.kind == TokenKind::Semicolon
                {
                    break;
                }
                if opener(t) == Some('}') {
                    return balanced(tokens, i, &guard);
                }
                if kind == "func"
                    && t.0.value == "="
                    && tokens.get(i + 1).is_some_and(|t| t.0.value == ">")
                {
                    return statement_end(tokens, i + 2, &guard);
                }
                if opener(t).is_some() {
                    i = balanced(tokens, i, &guard)?;
                } else {
                    if t.0.kind == TokenKind::Newline {
                        let next = skip_newlines(tokens, i + 1);
                        if tokens
                            .get(next)
                            .is_none_or(|t| is_new_item(&t.0.value) || attribute(t).is_some())
                        {
                            break;
                        }
                    }
                    // Don't let a malformed header consume another declaration
                    // on the same line, either.
                    if is_new_item(&t.0.value) && t.0.value != "const" {
                        break;
                    }
                    i += 1;
                }
            }
            Err(err("expected a complete declaration after #[config(...)]"))
        }
        _ => Err(err("config must guard a top-level declaration or import")),
    }
}

fn is_new_item(head: &str) -> bool {
    matches!(
        head,
        "import"
            | "use"
            | "func"
            | "macro"
            | "comptime_const"
            | "comptime_assert"
            | "extern"
            | "fn"
            | "struct"
            | "class"
            | "enum"
            | "trait"
            | "impl"
            | "type"
            | "const"
            | "static"
            | "pub"
            | "public"
            | "view"
            | "app"
            | "App"
    )
}

fn statement_end(
    tokens: &[Lexeme],
    start: usize,
    guard: &Range<usize>,
) -> Result<usize, ConfigError> {
    let mut i = start;
    while let Some(t) = tokens.get(i) {
        if t.0.kind == TokenKind::Newline || t.0.kind == TokenKind::Semicolon {
            if i == start {
                return Err(ConfigError::at(
                    guard.clone(),
                    "expected item content after #[config(...)]",
                ));
            }
            return Ok(i + usize::from(t.0.kind == TokenKind::Semicolon));
        }
        if attribute(t).is_some() || closer(t).is_some() {
            break;
        }
        if i > start && is_new_item(&t.0.value) && t.0.value != "const" {
            return Err(ConfigError::at(
                guard.clone(),
                "expected a newline or semicolon between guarded declarations",
            ));
        }
        if opener(t).is_some() {
            i = balanced(tokens, i, guard)?;
        } else {
            i += 1;
        }
    }
    if i == start {
        return Err(ConfigError::at(
            guard.clone(),
            "expected item content after #[config(...)]",
        ));
    }
    Ok(i)
}

fn balanced(tokens: &[Lexeme], start: usize, guard: &Range<usize>) -> Result<usize, ConfigError> {
    let mut pending = Vec::new();
    for (i, t) in tokens.iter().enumerate().skip(start) {
        if let Some(close) = opener(t) {
            pending.push(close);
        } else if let Some(close) = closer(t) {
            if pending.pop() != Some(close) {
                return Err(ConfigError::at(
                    t.1.clone(),
                    "mismatched delimiter in guarded item",
                ));
            }
            if pending.is_empty() {
                return Ok(i + 1);
            }
        }
    }
    Err(ConfigError::at(guard.clone(), "unterminated guarded item"))
}

fn evaluate(src: &str, target: ConfigTarget<'_>, span: Range<usize>) -> Result<bool, ConfigError> {
    let mut p = Predicate { src, target, span };
    p.take("(")?;
    let matched = p.condition(0)?;
    p.take(")")?;
    p.take("]")?;
    if !p.src.trim().is_empty() {
        return Err(p.error("unexpected text after config"));
    }
    Ok(matched)
}

struct Predicate<'s, 't> {
    src: &'s str,
    target: ConfigTarget<'t>,
    span: Range<usize>,
}

fn predicate_trivia(mut src: &str) -> &str {
    loop {
        src = src.trim_start();
        if !src.starts_with("//") {
            return src;
        }
        src = src.find('\n').map_or("", |i| &src[i + 1..]);
    }
}

impl<'s> Predicate<'s, '_> {
    fn error(&self, msg: impl Into<String>) -> ConfigError {
        ConfigError::at(self.span.clone(), msg)
    }

    fn eat(&mut self, prefix: &str) -> bool {
        self.trivia();
        if let Some(rest) = self.src.strip_prefix(prefix) {
            self.src = rest;
            true
        } else {
            false
        }
    }

    fn take(&mut self, prefix: &str) -> Result<(), ConfigError> {
        if !self.eat(prefix) {
            return Err(self.error(format!("expected `{prefix}` in config predicate")));
        }
        Ok(())
    }

    fn word(&mut self) -> Result<&'s str, ConfigError> {
        self.trivia();
        let len = self
            .src
            .as_bytes()
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
            .count();
        if len == 0 {
            return Err(self.error("expected a config predicate"));
        }
        let (word, rest) = self.src.split_at(len);
        self.src = rest;
        Ok(word)
    }

    fn trivia(&mut self) {
        self.src = predicate_trivia(self.src);
    }

    fn condition(&mut self, depth: u8) -> Result<bool, ConfigError> {
        if depth >= 64 {
            return Err(self.error("config predicate nesting exceeds 64"));
        }
        let word = self.word()?;
        if matches!(word, "all" | "any" | "not") {
            self.take("(")?;
            let mut count = 0;
            let mut result = word == "all";
            if !self.eat(")") {
                loop {
                    // Evaluate every operand, including later ones under a
                    // short-circuited predicate, to catch configuration typos.
                    let operand = self.condition(depth + 1)?;
                    count += 1;
                    result = match word {
                        "all" => result && operand,
                        "any" => result || operand,
                        _ => !operand,
                    };
                    if self.eat(")") {
                        break;
                    }
                    self.take(",")?;
                    if self.eat(")") {
                        break;
                    }
                }
            }
            if word == "not" && count != 1 {
                return Err(self.error("not() expects exactly one predicate"));
            }
            return Ok(result);
        }
        if matches!(word, "unix" | "windows") {
            return Ok(self.target.family.split(',').any(|f| f == word));
        }
        let actual = match word {
            "target_os" => self.target.os,
            "target_arch" => self.target.arch,
            "target_family" => self.target.family,
            "backend" => self.target.backend,
            _ => return Err(self.error(format!("unknown config predicate `{word}`"))),
        };
        self.take("=")?;
        self.take("\"")?;
        let Some((value, rest)) = self.src.split_once('"') else {
            return Err(self.error("expected a quoted target value"));
        };
        if value.is_empty()
            || !value
                .as_bytes()
                .iter()
                .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        {
            return Err(self.error("expected a non-empty target identifier in double quotes"));
        }
        self.src = rest;
        if word == "target_family" {
            Ok(actual.split(',').any(|f| f == value))
        } else {
            Ok(actual == value)
        }
    }
}
