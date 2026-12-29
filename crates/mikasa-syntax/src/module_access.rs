//! Members of a module imported by name are reached with a dot: `js.parse`.
//!
//! The front ends keep reading such a member as the path `js::parse`, so the
//! dot after a module name is lowered to that separator once the file is
//! lexed. Writing `js::parse` in source is refused.

use crate::tokenizer::interpolation::{render_format_call, Interpolated};
use crate::tokenizer::kind::TokenKind;
use crate::tokenizer::tokenizer::Tokenizer;
use crate::tokenizer::tokens::{Data, Token};
use std::collections::HashSet;

/// One significant lexeme of a file.
#[derive(Debug, Clone, Copy)]
pub struct Word<'a> {
    pub text: &'a str,
    /// Whether a line break comes before this lexeme.
    pub newline: bool,
    pub literal: bool,
}

impl<'a> Word<'a> {
    fn name(&self) -> bool {
        !self.literal && is_name(self.text)
    }
}

fn is_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// A separator that follows a module name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Access {
    /// Index of the module name.
    pub module: usize,
    /// Index of the `.` or `::` after it.
    pub separator: usize,
    pub dotted: bool,
}

/// The names under which `words` import whole modules.
pub fn module_names(words: &[Word]) -> HashSet<String> {
    let mut names = HashSet::new();
    let at = |i: usize| words.get(i).map_or("", |w| w.text);
    for i in 0..words.len() {
        if words[i].literal || at(i) != "import" || (i > 0 && matches!(at(i - 1), "." | "::")) {
            continue;
        }
        let next = i + 1;
        if words.get(next).is_some_and(Word::name) && at(next) != "from" && at(next + 1) == "from" {
            names.insert(at(next).to_owned());
        } else if at(next) == "{" {
            let Some(close) = (next + 1..words.len()).find(|&j| at(j) == "}") else {
                continue;
            };
            if at(close + 1) != "from" || !(next + 1..close).any(|j| at(j) == "self") {
                continue;
            }
            let mut path = String::new();
            let mut j = close + 2;
            while j < words.len() && (j == close + 2 || !words[j].newline) && at(j) != ";" {
                path.push_str(at(j));
                j += 1;
            }
            let path = path.trim_matches(['"', '\'']);
            let last = path.rsplit([':', '/', '\\', '@']).next().unwrap_or(path);
            let last = last.split('.').next().unwrap_or(last);
            if is_name(last) {
                names.insert(last.to_owned());
            }
        }
    }
    names.retain(|name| name.starts_with(|c: char| c.is_lowercase() || c == '_'));
    names
}

/// Every `module.member` and `module::member` in `words`, leaving out the
/// places where a local binding has the module's name.
pub fn accesses(words: &[Word], names: &HashSet<String>) -> Vec<Access> {
    let mut found = Vec::new();
    if names.is_empty() {
        return found;
    }
    let at = |i: usize| words.get(i).map_or("", |w| w.text);
    let mut shadowed: HashSet<&str> = HashSet::new();
    let mut depth = 0usize;
    let mut i = 0;
    while i < words.len() {
        let text = at(i);
        if words[i].literal {
            i += 1;
            continue;
        }
        if depth == 0 && (i == 0 || words[i].newline || matches!(at(i - 1), "}" | ";")) {
            shadowed = bindings_in_item(words, i, names);
        }
        match text {
            "{" => depth += 1,
            "}" => depth = depth.saturating_sub(1),
            _ => {}
        }
        let separator = at(i + 1);
        if matches!(separator, "." | "::")
            && names.contains(text)
            && !shadowed.contains(text)
            && !(i > 0 && matches!(at(i - 1), "." | "::" | "?." | "\\" | "@"))
            && words.get(i + 2).is_some_and(Word::name)
            && !words[i + 2].newline
        {
            found.push(Access {
                module: i,
                separator: i + 1,
                dotted: separator == ".",
            });
        }
        i += 1;
    }
    found
}

/// Module names that the top-level item starting at `start` binds as locals.
fn bindings_in_item<'a>(
    words: &[Word<'a>],
    start: usize,
    names: &HashSet<String>,
) -> HashSet<&'a str> {
    let mut bound = HashSet::new();
    let at = |i: usize| words.get(i).map_or("", |w| w.text);
    if at(start) == "import" {
        return bound;
    }
    let mut depth = 0usize;
    let mut i = start;
    let mut function = false;
    while i < words.len() {
        let text = at(i);
        if depth == 0 && matches!(text, "func" | "fn") {
            function = true;
        }
        if i > start && depth == 0 && words[i].newline && !function && text != "{" {
            break;
        }
        if depth == 0 && function && text == ";" {
            break;
        }
        if !words[i].literal {
            match text {
                "{" => depth += 1,
                "}" => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                }
                _ if names.contains(text) => {
                    let before = if i > 0 { at(i - 1) } else { "" };
                    let after = at(i + 1);
                    let statement = words[i].newline
                        || matches!(before, "{" | ";" | "mut" | "let" | "const" | "static");
                    let assigns =
                        statement && (after == "=" || (after == ":" && function && depth > 0));
                    let parameter = function
                        && depth == 0
                        && matches!(before, "(" | "," | "mut")
                        && after == ":";
                    let closure = matches!(before, "|" | ",") && matches!(after, "|" | ",");
                    let looped = before == "for" || (after == "in" && matches!(before, "(" | ","));
                    let arm = after == "=>" && matches!(before, "{" | "," | "}" | "(");
                    if assigns || parameter || (closure && before == "|") || looped || arm {
                        bound.insert(text);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    bound
}

fn significant(token: &Token) -> bool {
    !token.value.trim().is_empty()
        && !matches!(
            token.kind,
            TokenKind::Whitespace
                | TokenKind::Comment
                | TokenKind::DocComment
                | TokenKind::Newline
                | TokenKind::Eof
        )
}

/// The significant lexemes of a token stream, with their indices in it.
pub fn words_of(tokens: &[Token]) -> (Vec<Word<'_>>, Vec<usize>) {
    let mut words = Vec::new();
    let mut indices = Vec::new();
    let mut newline = true;
    for (i, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::Newline {
            newline = true;
            continue;
        }
        if !significant(token) {
            continue;
        }
        let literal = matches!(
            token.kind,
            TokenKind::String
                | TokenKind::InterpolatedString
                | TokenKind::Regex
                | TokenKind::Number
        );
        words.push(Word {
            text: token.value.trim(),
            newline,
            literal,
        });
        indices.push(i);
        newline = false;
    }
    (words, indices)
}

/// Lower every `module.member` in a token stream to the internal path form.
pub fn lower(tokens: &mut [Token]) {
    if !tokens.iter().any(|t| t.kind == TokenKind::Import) {
        return;
    }
    let (words, indices) = words_of(tokens);
    let names = module_names(&words);
    if names.is_empty() {
        return;
    }
    let dots: Vec<usize> = accesses(&words, &names)
        .into_iter()
        .filter(|a| a.dotted)
        .map(|a| indices[a.separator])
        .collect();
    for i in dots {
        tokens[i].kind = TokenKind::Operator;
        tokens[i].value = "::".into();
    }
    for token in tokens.iter_mut() {
        if let Data::Interpolation { placeholder, args } = &mut token.data {
            let mut changed = false;
            for arg in args.iter_mut() {
                if let Some(lowered) = lower_expression(arg, &names) {
                    *arg = lowered;
                    changed = true;
                }
            }
            if changed {
                token.value = render_format_call(&Interpolated {
                    placeholder: placeholder.clone(),
                    args: args.clone(),
                });
            }
        }
    }
}

fn lower_expression(expr: &str, names: &HashSet<String>) -> Option<String> {
    if !expr.contains('.') || !names.iter().any(|n| expr.contains(n.as_str())) {
        return None;
    }
    let lexed: Vec<_> = Tokenizer::source_tokens(expr).collect();
    let tokens: Vec<Token> = lexed.iter().map(|(t, _)| t.clone()).collect();
    let (words, indices) = words_of(&tokens);
    let mut out = expr.to_owned();
    let mut changed = false;
    for access in accesses(&words, names)
        .into_iter()
        .rev()
        .filter(|a| a.dotted)
    {
        let range = lexed[indices[access.separator]].1.clone();
        if out.get(range.clone()) == Some(".") {
            out.replace_range(range, "::");
            changed = true;
        }
    }
    changed.then_some(out)
}

/// A `module::member` written in source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColonAccess {
    pub start: usize,
    pub end: usize,
    /// Byte offset of the `::`.
    pub separator: usize,
    pub module: String,
    pub member: String,
}

impl ColonAccess {
    pub fn message(&self) -> String {
        format!(
            "a module's members are reached with a dot: write `{}.{}`",
            self.module, self.member
        )
    }
}

/// Every `module::member` in `source`.
pub fn colon_accesses(source: &str) -> Vec<ColonAccess> {
    if !source.contains("::") || !source.contains("import") {
        return Vec::new();
    }
    let lexed: Vec<_> = Tokenizer::source_tokens(source).collect();
    let tokens: Vec<Token> = lexed.iter().map(|(t, _)| t.clone()).collect();
    let (words, indices) = words_of(&tokens);
    let names = module_names(&words);
    accesses(&words, &names)
        .into_iter()
        .filter(|a| !a.dotted)
        .filter_map(|a| {
            let module = &lexed[indices[a.module]].1;
            let separator = &lexed[indices[a.separator]].1;
            let member = &lexed[indices[a.separator + 1]].1;
            (source.get(separator.clone()) == Some("::")).then(|| ColonAccess {
                start: module.start,
                end: member.end,
                separator: separator.start,
                module: words[a.module].text.to_owned(),
                member: words[a.separator + 1].text.to_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lowered(source: &str) -> String {
        let mut tokens = Tokenizer::new(source.to_owned()).into_tokens();
        lower(&mut tokens);
        tokens
            .into_iter()
            .filter(significant)
            .map(|t| t.value)
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn module_members_take_a_dot() {
        let out = lowered("import js from @json\nfunc void main() {\n    x = js.parse(\"{}\")\n    y = \"${js.stringify(x)}\"\n}\n");
        assert!(out.contains("js :: parse"), "{out}");
        assert!(out.contains("js::stringify"), "{out}");
        let out = lowered("import { self, Kind } from \"./shapes.mika\"\nfunc int f(s: shapes.Shape) { return 1 }\n");
        assert!(out.contains("shapes :: Shape"), "{out}");
    }

    #[test]
    fn locals_and_types_keep_their_separators() {
        let out = lowered("import fs from @fs\nfunc void f(fs: Thing) {\n    fs.read()\n}\nfunc void g() {\n    c = Counter::new()\n}\n");
        assert!(out.contains("fs . read"), "{out}");
        assert!(
            colon_accesses("import fs from @fs\nfunc void g() { c = Counter::new() }\n").is_empty()
        );
    }

    #[test]
    fn colon_module_access_is_reported() {
        let found = colon_accesses("import js from @json\nfunc void main() {\n    x = js::parse(\"{}\")\n    y = js.parse(\"{}\")\n}\n");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].member, "parse");
    }
}
