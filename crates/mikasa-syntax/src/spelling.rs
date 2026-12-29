//! Declarations written the way Rust writes them.
//!
//! Mikasa puts the return type before the name (`func int add(a: int)`) and
//! gives a typed binding no keyword (`total: int = 0`). Every front end calls
//! this, so the other order is refused with the line to write instead.
//! `fn`, the spelling of C declarations and Rust code, keeps its arrow.

use crate::ast::Span;
use crate::tokenizer::{kind::TokenKind, tokenizer::Tokenizer};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misspelling {
    pub span: Span,
    pub message: String,
}

impl Misspelling {
    /// `line:column: message`, both counted from 1.
    pub fn located(&self, source: &str) -> String {
        let at = (self.span.start as usize).min(source.len());
        let before = source.get(..at).unwrap_or_default();
        let line = before.matches('\n').count() + 1;
        let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
        format!("{line}:{column}: {}", self.message)
    }
}

/// Every such declaration in `source`.
pub fn check(source: &str) -> Vec<Misspelling> {
    let mut found = declarations(source);
    found.extend(
        crate::module_access::colon_accesses(source)
            .into_iter()
            .map(|access| Misspelling {
                span: Span::new(access.start as u32, access.end as u32),
                message: access.message(),
            }),
    );
    found.sort_by_key(|one| one.span.start);
    found
}

fn declarations(source: &str) -> Vec<Misspelling> {
    if !source.contains("let") && !(source.contains("func") && source.contains("->")) {
        return Vec::new();
    }
    let tokens: Vec<_> = Tokenizer::source_tokens(source)
        .filter(|(token, range)| {
            range.start < range.end
                && !token.value.trim().is_empty()
                && !matches!(
                    token.kind,
                    TokenKind::Whitespace
                        | TokenKind::Comment
                        | TokenKind::DocComment
                        | TokenKind::Newline
                        | TokenKind::Eof
                )
        })
        .collect();
    let words: Vec<_> = tokens
        .iter()
        .map(|(token, range)| {
            let text = match token.kind {
                TokenKind::String | TokenKind::InterpolatedString => "\"\"",
                _ => token.value.trim(),
            };
            (text, range.start, range.end)
        })
        .collect();
    check_words(source, &words)
}

/// The same for the `(text, start, end)` tokens of another lexer. Comments
/// are left out, and a string must not read as a word.
pub fn check_words(source: &str, words: &[(&str, usize, usize)]) -> Vec<Misspelling> {
    let word = |i: usize| words.get(i).map(|w| w.0);
    let mut found = Vec::new();
    for i in 0..words.len() {
        if i > 0 && matches!(word(i - 1), Some("." | "::")) {
            continue;
        }
        match word(i) {
            Some("let") => {
                let changes = word(i + 1) == Some("mut");
                let name = i + 1 + usize::from(changes);
                if !word(name).is_some_and(is_name)
                    || word(name + 1) != Some(":")
                    || word(name + 2) == Some(":")
                {
                    continue;
                }
                found.push(Misspelling {
                    span: Span::new(words[i].1 as u32, words[name + 1].2 as u32),
                    message: format!(
                        "a binding with a type takes no `let`: write `{}{}: TYPE = value`",
                        if changes { "mut " } else { "" },
                        words[name].0
                    ),
                });
            }
            Some("func") => {
                let Some(arrow) = arrow_after_parameters(words, i) else {
                    continue;
                };
                let after = arrow + if word(arrow) == Some("->") { 1 } else { 2 };
                let end = (after..words.len())
                    .find(|&j| matches!(word(j), Some("{" | ";" | "requires" | "ensures")))
                    .unwrap_or(after);
                let ty = words
                    .get(after)
                    .and_then(|first| source.get(first.1..words.get(end)?.1))
                    .and_then(|text| text.lines().next())
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
                    .unwrap_or("TYPE");
                // `func<'a> name(...)`: the lifetimes come first.
                let first = match word(i + 1) {
                    Some("<") => (i + 2..arrow)
                        .find(|&j| word(j) == Some(">"))
                        .map_or(arrow, |j| j + 1),
                    _ => i + 1,
                };
                let name = word(first).filter(|name| is_name(name)).unwrap_or("NAME");
                found.push(Misspelling {
                    span: Span::new(words[arrow].1 as u32, words[after - 1].2 as u32),
                    message: format!(
                        "the return type comes before the name: write `func {ty} {name}(...)`"
                    ),
                });
            }
            _ => {}
        }
    }
    found
}

/// The `->` that follows the parameter list of the `func` at `at`. An arrow
/// inside a type, as in `f: impl Fn(int) -> int`, is not it, and neither is
/// that of the type `func(int) -> int`.
fn arrow_after_parameters(words: &[(&str, usize, usize)], at: usize) -> Option<usize> {
    let word = |i: usize| words.get(i).map(|w| w.0);
    // Mikasa's own lexer gives the arrow in two pieces.
    let arrow = |i: usize| {
        word(i) == Some("->")
            || word(i) == Some("-") && word(i + 1) == Some(">") && words[i].2 == words[i + 1].1
    };
    let (mut depth, mut angle, mut groups) = (0usize, 0usize, 0usize);
    let mut i = at + 1;
    while let Some(text) = word(i) {
        match text {
            "(" | "[" => depth += 1,
            ")" | "]" => {
                depth = depth.checked_sub(1)?;
                if depth == 0 && angle == 0 && text == ")" {
                    groups += 1;
                    if arrow(i + 1) {
                        let bare = groups == 1 && word(at + 1) == Some("(");
                        return (!bare).then_some(i + 1);
                    }
                }
            }
            "{" | "}" | ";" | "=" | "func" | "fn" if depth == 0 => return None,
            "<" if depth == 0 => angle += 1,
            ">" if depth == 0 && !(i > 0 && arrow(i - 1)) => angle = angle.checked_sub(1)?,
            _ => {}
        }
        i += 1;
    }
    None
}

fn is_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::check;

    #[test]
    fn rust_order_is_refused_with_the_line_to_write() {
        let source = "func bits(a: int, b: int) -> int {\n    let x: int = a\n    let mut y : Vec<int> = []\n    return a\n}\nfunc pick<T>(a: T) -> Option<T> { return a }\n";
        let found = check(source);
        let text: Vec<_> = found.iter().map(|one| one.located(source)).collect();
        assert_eq!(
            text,
            [
                "1:27: the return type comes before the name: write `func int bits(...)`",
                "2:5: a binding with a type takes no `let`: write `x: TYPE = value`",
                "3:5: a binding with a type takes no `let`: write `mut y: TYPE = value`",
                "6:20: the return type comes before the name: write `func Option<T> pick(...)`",
            ]
        );
    }

    #[test]
    fn mikasa_order_and_arrows_of_types_pass() {
        for source in [
            "func int bits(a: int, b: int) { return a & b }",
            "func (int, int) pair(a: int) { return (a, a) }",
            "func bool wait(done: impl Fn(int) -> bool, on: &mut dyn FnMut(&str) -> bool) { true }",
            "func Box<dyn Fn(int) -> int> make() { x }",
            "f: func(int) -> int = g",
            "extern \"C\" { fn add(a: i32) -> i32; }",
            "fn add(a: i32) -> i32 { a }",
            "func main() { let x = 1\n mut y: int = 2\n z: int = 3 }",
            "func main() { let Some(a) = b else { return }\n if let Kind::A(c) = b { } }",
            "func main() { println(\"let x: int\") // let y: int\n }",
        ] {
            assert_eq!(check(source), [], "{source}");
        }
    }
}
