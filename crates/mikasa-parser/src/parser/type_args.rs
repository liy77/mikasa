//! Normalize Mikasa aliases inside explicit Rust-style type arguments before
//! expression helpers (including print and interpolation) consume the tokens.

use super::{Token, TokenKind, MIKASA_TYPES};

pub(super) fn lower(tokens: &mut [Token]) {
    let mut i = 0;
    while i + 1 < tokens.len() {
        if tokens[i].value != "::" || tokens[i + 1].value != "<" {
            i += 1;
            continue;
        }
        let start = i + 2;
        let Some(end) = end(tokens, start) else {
            i = start;
            continue;
        };
        if tokens[start..end]
            .iter()
            .any(|t| matches!(t.value.as_str(), "{" | "[" | ";" | "=" | "->" | "-"))
        {
            i = end + 1;
            continue;
        }
        for n in start..end {
            // A module path segment isn't a Mikasa primitive alias.
            if tokens
                .get(n.wrapping_sub(1))
                .is_some_and(|t| t.value == "::")
                || tokens.get(n + 1).is_some_and(|t| t.value == "::")
            {
                continue;
            }
            if let Some((_, rust)) = MIKASA_TYPES
                .iter()
                .find(|(alias, _)| *alias == tokens[n].value)
            {
                tokens[n].value = (*rust).into();
            }
        }
        i = end + 1;
    }
}

/// Index of the closing token of a known turbofish, not a comparison.
pub(super) fn end(tokens: &[Token], start: usize) -> Option<usize> {
    let mut angle = 1usize;
    let mut grouped = 0usize;
    for (i, t) in tokens.iter().enumerate().skip(start) {
        match t.value.as_str() {
            "(" | "[" | "{" => grouped += 1,
            ")" | "]" | "}" => grouped = grouped.checked_sub(1)?,
            _ if grouped != 0 => {}
            "<" => angle += 1,
            ">" if i > start && tokens[i - 1].value == "-" => {}
            ">" => angle -= 1,
            ">>" if angle >= 2 => angle -= 2,
            ";" | ">>" => return None,
            _ if t.kind == TokenKind::Eof => return None,
            _ => {}
        }
        if angle == 0 {
            return Some(i);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use mikasa_syntax::tokenizer::tokenizer::Tokenizer;

    #[test]
    fn only_converts_unqualified_turbofish_type_aliases() {
        let mut tokens = Tokenizer::new(
            "f::<Vec<int>, string>(); g::<{ int + 1 }>(); h::<m::int>(); int".into(),
        )
        .into_tokens()
        .into_iter()
        .filter(|t| t.kind != TokenKind::Whitespace)
        .collect::<Vec<_>>();
        lower(&mut tokens);
        let text = tokens.iter().map(|t| t.value.as_str()).collect::<String>();
        assert!(text.contains("f::<Vec<i64>,String>()"), "{text}");
        assert!(text.contains("g::<{int+1}>()"), "{text}");
        assert!(text.contains("h::<m::int>()"), "{text}");
        assert!(text.contains("int"), "{text}");
    }
}
