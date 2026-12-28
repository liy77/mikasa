//! Rust's own `#[cfg(...)]` for the backends that have no rustc behind them.
//!
//! It may stand before anything: an item, a member of a module or an `impl`,
//! a field, a match arm or a statement. What the target leaves out becomes
//! spaces, so every diagnostic keeps its place. `test` is never set, and a
//! `#[test]` function goes with it; a feature is one the build did not enable.
#![forbid(unsafe_code)]

use crate::{
    config::{self, attribute, closer, opener, skip_newlines, ConfigError, ConfigTarget, Lexeme},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{borrow::Cow, ops::Range};

/// `input` without what `target` leaves out.
pub fn filter<'s>(input: &'s str, target: ConfigTarget<'_>) -> Result<Cow<'s, str>, ConfigError> {
    if !["#[cfg", "#[test]", "#[ignore"]
        .iter()
        .any(|mark| input.contains(mark))
    {
        return Ok(Cow::Borrowed(input));
    }
    let tokens: Vec<Lexeme> = Tokenizer::source_tokens(input)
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
    let mut masks: Vec<Range<usize>> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        if attribute(&tokens[i]).is_none() {
            i += 1;
            continue;
        }
        let start = tokens[i].1.start;
        let mut keep = true;
        let mut own = Vec::new();
        while let Some(text) = tokens.get(i).and_then(attribute) {
            let at = tokens[i].1.clone();
            match head(text) {
                ("cfg", rest) => {
                    keep &= config::evaluate_cfg(rest, target, at.clone())?;
                    own.push(at);
                }
                ("test", _) => keep = false,
                // They only add an attribute, or speak to the test harness.
                ("cfg_attr" | "ignore" | "should_panic", _) => own.push(at),
                _ => {}
            }
            i = skip_newlines(&tokens, i + 1);
        }
        if keep {
            masks.extend(own);
        } else {
            i = element_end(&tokens, i);
            masks.push(start..tokens[i - 1].1.end);
        }
    }
    if masks.is_empty() {
        return Ok(Cow::Borrowed(input));
    }
    let mut output = input.as_bytes().to_vec();
    for byte in masks.into_iter().flat_map(|range| range.into_iter()) {
        if !matches!(output[byte], b'\r' | b'\n') {
            output[byte] = b' ';
        }
    }
    // Only whole lexemes were replaced, so no character was cut.
    String::from_utf8(output).map(Cow::Owned).map_err(|e| {
        let at = e.utf8_error().valid_up_to();
        ConfigError::at(at..at, "internal error: invalid cfg source range")
    })
}

/// The name of an attribute and what follows it.
fn head(text: &str) -> (&str, &str) {
    let rest = text.strip_prefix("#[").unwrap_or(text).trim_start();
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    rest.split_at(end)
}

/// Where the element that starts at `start` ends.
fn element_end(tokens: &[Lexeme], start: usize) -> usize {
    let mut first = config::after_visibility(tokens, start);
    while tokens
        .get(first)
        .is_some_and(|t| matches!(t.0.value.as_str(), "unsafe" | "async"))
    {
        first = skip_newlines(tokens, first + 1);
    }
    let word = |i: usize| tokens.get(i).map_or("", |t| t.0.value.as_str());
    // `extern "C" {` is a block of its own; a function has its body last.
    let bodied = matches!(
        word(first),
        "fn" | "func" | "struct" | "class" | "enum" | "union" | "trait" | "impl" | "mod" | "extern"
    ) || (word(first) == "const" && matches!(word(first + 1), "fn" | "unsafe"));
    let mut pending = 0usize;
    let mut angles = 0usize;
    let mut i = start;
    while let Some(t) = tokens.get(i) {
        if opener(t).is_some() {
            pending += 1;
        } else if let Some(close) = closer(t) {
            if pending == 0 {
                return i.max(start + 1);
            }
            pending -= 1;
            if pending == 0 && close == '}' && (bodied || !continues(tokens, i + 1)) {
                let comma = !bodied && word(i + 1) == ",";
                return i + 1 + usize::from(comma);
            }
        } else if pending == 0 {
            match t.0.value.as_str() {
                "<" if i > start && tokens[i - 1].1.end == t.1.start => angles += 1,
                ">" if !matches!(word(i - 1), "-" | "=") => angles = angles.saturating_sub(1),
                "," if !bodied && angles == 0 => return i + 1,
                _ if t.0.kind == TokenKind::Semicolon => return i + 1,
                // The lexer marks the end of a statement with an implicit `;`.
                value if t.0.kind == TokenKind::Newline && value.contains(';') => {
                    let next = skip_newlines(tokens, i + 1);
                    let body = bodied && matches!(word(next), "{" | "where");
                    if !body && !word(next).starts_with('.') {
                        return i.max(start + 1);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    tokens.len()
}

/// After a `}` at the element's own level: does the same statement go on?
fn continues(tokens: &[Lexeme], after: usize) -> bool {
    let next = skip_newlines(tokens, after);
    tokens.get(next).is_some_and(|t| {
        let value = t.0.value.as_str();
        value == "else"
            || value.starts_with('.')
            || (next == after && !matches!(value, "," | "}") && !value.starts_with("#["))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(os: &str, source: &str) -> String {
        let family = if os == "windows" { "windows" } else { "unix" };
        let target = ConfigTarget::new(os, "x86_64", family, "native");
        filter(source, target)
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn whole_items_go_with_their_other_attributes() {
        let source = r#"#[cfg(target_os = "windows")]
#[link(name = "user32")]
extern "system" { fn A() -> i32; }
#[cfg(not(target_os = "windows"))]
pub mod other {
    fn f() { }
}
#[cfg(target_os = "macos")]
const NAME: (i32, i32) = (1, 2)
const LAST: i32 = 3
"#;
        assert_eq!(
            on("windows", source),
            r#"#[link(name = "user32")] extern "system" { fn A() -> i32; } const LAST: i32 = 3"#
        );
        assert_eq!(
            on("linux", source),
            "pub mod other { fn f() { } } const LAST: i32 = 3"
        );
    }

    #[test]
    fn fields_arms_and_statements() {
        let source = r#"struct S {
    #[cfg(windows)]
    map: HashMap<String, i32>,
    #[cfg(unix)]
    other: Vec<(i32, i32)>,
    last: i32,
}
func main() {
    #[cfg(windows)]
    { println(1) }
    #[cfg(unix)]
    x = if a { 1 } else { 2 }
    #[cfg(unix)]
    list.iter()
        .map(f)
    match x {
        #[cfg(windows)]
        1 => { 2 }
        #[cfg(unix)]
        2 => call(a, b),
        _ => 3,
    }
}
"#;
        assert_eq!(on("windows", source), "struct S { map: HashMap<String, i32>, last: i32, } func main() { { println(1) } match x { 1 => { 2 } _ => 3, } }");
        assert_eq!(on("linux", source), "struct S { other: Vec<(i32, i32)>, last: i32, } func main() { x = if a { 1 } else { 2 } list.iter() .map(f) match x { 2 => call(a, b), _ => 3, } }");
    }

    #[test]
    fn tests_and_unset_features_are_left_out() {
        let source = "#[test]\nfn a() { }\n#[cfg(test)]\nmod tests { fn b() { } }\n#[cfg(feature = \"x\")]\nfn c() { }\n#[cfg(not(feature = \"x\"))]\nfn d() { }\n";
        assert_eq!(on("windows", source), "fn d() { }");
        assert!(filter("#[cfg(target_os = )]\nfn a() { }", ConfigTarget::host("vm")).is_err());
    }
}
