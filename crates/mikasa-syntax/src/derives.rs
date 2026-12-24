//! Recognition of explicitly requested Rust trait derives.
//!
//! Keep this separate from Rust type checking: the Rust compiler decides
//! whether a derive macro exists, which bounds it needs and whether it can
//! be implemented for a field type. Astra must not silently erase the request.

use crate::{
    ast::Span,
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};

pub const ASTRA_UNSUPPORTED: &str =
    "explicit #[derive(...)] is not supported by ordinary Astra VM; use the native backend for its checked scalar-record subset or the Mikasa Rust backend";

/// None means this is not a derive attribute; Some(Err) is malformed
/// explicit derive syntax. Qualified derive macro paths remain legal.
pub fn names(attribute: &str) -> Option<Result<Vec<String>, &'static str>> {
    let body = attribute.strip_prefix("#[")?.strip_suffix(']')?.trim();
    let rest = body.strip_prefix("derive")?;
    if rest
        .chars()
        .next()
        .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == ':')
    {
        return None;
    }
    let Some(list) = rest
        .trim()
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
    else {
        return Some(Err("expected #[derive(Trait, ...)]"));
    };
    if list.trim().is_empty() {
        return Some(Ok(Vec::new()));
    }
    let mut result = Vec::new();
    let mut parts = list.split(',').peekable();
    while let Some(part) = parts.next() {
        let part = part.trim();
        if part.is_empty() && parts.peek().is_none() {
            break;
        } // trailing comma
        let (absolute, path) = part.strip_prefix("::").map_or((false, part), |p| (true, p));
        let mut names = Vec::new();
        for segment in path.split("::") {
            let segment = segment.trim();
            let ident = segment.strip_prefix("r#").unwrap_or(segment);
            let mut chars = ident.chars();
            if !chars.next().is_some_and(|c| c == '_' || c.is_alphabetic())
                || !chars.all(|c| c == '_' || c.is_alphanumeric())
            {
                return Some(Err("expected a comma-separated list of derive trait paths"));
            }
            names.push(segment);
        }
        let name = format!("{}{}", if absolute { "::" } else { "" }, names.join("::"));
        result.push(name);
    }
    Some(Ok(result))
}

/// Locate a real derive attribute in selected source, not a comment or string.
pub fn first_explicit(source: &str) -> Option<Span> {
    if !source.contains("#[") || !source.contains("derive") {
        return None;
    }
    Tokenizer::source_tokens(source).find_map(|(token, range)| {
        (token.kind == TokenKind::Attribute && names(&token.value).is_some())
            .then_some(Span::new(range.start as u32, range.end as u32))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_name_and_paths() {
        assert_eq!(
            names("#[ derive ( Debug, serde :: Serialize, ::core::hash::Hash, ) ]"),
            Some(Ok(vec![
                "Debug".into(),
                "serde::Serialize".into(),
                "::core::hash::Hash".into()
            ]))
        );
        assert_eq!(names("#[derive()]"), Some(Ok(vec![])));
        assert!(names("#[derive(Debug Hash)]").unwrap().is_err());
        assert!(names("#[derive(Debug,, Hash)]").unwrap().is_err());
        assert!(names("#[derive]").unwrap().is_err());
        assert_eq!(names("#[doc = \"derive\"]"), None);
        assert_eq!(names("#[derive_helper(Clone)]"), None);
    }

    #[test]
    fn ignores_comments_and_strings() {
        assert!(first_explicit("// #[derive(Clone)]\nprintln(\"#[derive(Debug)]\")").is_none());
        let source = "// comment\n#[derive(Debug)]\nstruct X { v: int }";
        let span = first_explicit(source).unwrap();
        assert_eq!(
            &source[span.start as usize..span.end as usize],
            "#[derive(Debug)]"
        );
    }
}
