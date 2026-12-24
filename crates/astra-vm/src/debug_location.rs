//! Diagnostics must not label a legacy parser span by treating it as a
//! source byte offset. Match the legacy token identity to the byte-accurate
//! lexer stream and report a line only when the correspondence is unambiguous.
use mikasa_syntax::{
    ast::Span,
    tokenizer::{
        kind::TokenKind,
        tokenizer::Tokenizer,
        tokens::{Data, Token},
    },
};
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct DebugLocations {
    lines: HashMap<(u32, u32), Option<usize>>,
}

fn debug_token(token: &Token) -> bool {
    token.value == "dbg" && matches!(token.kind, TokenKind::Identifier | TokenKind::Param)
}

impl DebugLocations {
    pub(crate) fn from_source(source: &str) -> Self {
        if !source.contains("dbg") {
            return Self::default();
        }

        // Program.source is the entry's source only; imported bodies carry
        // spans relative to their own source. Likewise, interpolation sub-
        // expressions are parsed from an inner string. Until the AST tracks
        // origin identity, decline locations for those ambiguous programs.
        let (tokens, error) = Tokenizer::source_tokens_with_error(source);
        if error.is_some() {
            return Self::default();
        }
        let tokens: Vec<_> = tokens.collect();
        if tokens.iter().any(|(token, _)| {
            matches!(token.kind, TokenKind::Import | TokenKind::ImportAll)
                || token.value == "import"
                || matches!(&token.data, Data::Interpolation { args, .. }
                    if args.iter().any(|arg| arg.contains("dbg")))
        }) {
            return Self::default();
        }

        let (legacy, errors) = Tokenizer::new(source.to_owned()).into_parts();
        if !errors.is_empty() {
            return Self::default();
        }
        // Verify that the two lexers agree on the semantic token stream,
        // not just the number of occurrences of the string "dbg".
        let significant = |t: &Token| {
            !matches!(
                t.kind,
                TokenKind::Whitespace
                    | TokenKind::Comment
                    | TokenKind::DocComment
                    | TokenKind::Newline
                    | TokenKind::Eof
            )
        };
        let legacy_stream = legacy
            .iter()
            .filter(|t| significant(t))
            .map(|t| (t.kind, t.value.as_str()));
        let exact_stream = tokens
            .iter()
            .map(|(t, _)| t)
            .filter(|t| significant(t))
            .map(|t| (t.kind, t.value.as_str()));
        if !legacy_stream.eq(exact_stream) {
            return Self::default();
        }
        let legacy: Vec<_> = legacy.iter().filter(|token| debug_token(token)).collect();
        let exact: Vec<_> = tokens
            .iter()
            .filter(|(token, _)| debug_token(token))
            .collect();
        if legacy.len() != exact.len()
            || legacy
                .iter()
                .zip(&exact)
                .any(|(a, (b, _))| a.kind != b.kind)
            || exact
                .iter()
                .any(|(_, range)| source.get(range.clone()) != Some("dbg"))
        {
            return Self::default();
        }

        let line_starts: Vec<_> = std::iter::once(0)
            .chain(
                source
                    .bytes()
                    .enumerate()
                    .filter_map(|(i, byte)| (byte == b'\n').then_some(i + 1)),
            )
            .collect();
        let mut locations = Self::default();
        for (token, (_, range)) in legacy.into_iter().zip(exact) {
            let Some(info) = &token.location_data else {
                continue;
            };
            let key = (info.range.0 as u32, info.range.1 as u32);
            let line = line_starts.partition_point(|start| *start <= range.start);
            // Two legacy spans may collide. A collision on the same physical
            // line is harmless; conflicting line numbers must be suppressed.
            locations
                .lines
                .entry(key)
                .and_modify(|old| {
                    if *old != Some(line) {
                        *old = None;
                    }
                })
                .or_insert(Some(line));
        }
        locations
    }

    pub(crate) fn site(&self, span: Span) -> String {
        match self.lines.get(&(span.start, span.end)).copied().flatten() {
            Some(line) => format!("[line {line}] dbg"),
            None => "dbg".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = "func int twice(value: int) { eprintln(\"tick\"); return value * 2 }\nfunc main() {\n    value = dbg(twice(21))\n    println(value)\n    println(dbg(true))\n    println(dbg(\"hello\"))\n    dbg()\n}\n";

    fn sites(source: &str) -> Vec<String> {
        let locations = DebugLocations::from_source(source);
        Tokenizer::new(source.to_owned())
            .into_tokens()
            .iter()
            .filter(|token| debug_token(token))
            .filter_map(|token| token.location_data.as_ref())
            .map(|info| locations.site(Span::new(info.range.0 as u32, info.range.1 as u32)))
            .collect()
    }

    #[test]
    fn reports_physical_lines_for_lf_and_crlf() {
        let expected = [
            "[line 3] dbg",
            "[line 5] dbg",
            "[line 6] dbg",
            "[line 7] dbg",
        ];
        assert_eq!(sites(SIMPLE), expected);
        assert_eq!(sites(&SIMPLE.replace('\n', "\r\n")), expected);
    }

    #[test]
    fn maps_the_actual_callee_span_in_nested_calls() {
        use mikasa_syntax::{
            expr::{Expr, ExprKind, Stmt},
            program::{parse_program, Item},
        };
        fn walk(expr: &Expr, locations: &DebugLocations, result: &mut Vec<String>) {
            if let ExprKind::Call { callee, args, .. } = &expr.kind {
                if matches!(&callee.kind, ExprKind::Ident(name) if name == "dbg") {
                    result.push(locations.site(callee.span));
                }
                for arg in args {
                    walk(arg, locations, result);
                }
            }
        }
        let program = parse_program(SIMPLE);
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        let locations = DebugLocations::from_source(&program.source);
        let mut result = vec![];
        for item in &program.items {
            let Item::Function { name, body, .. } = item else {
                continue;
            };
            if name != "main" {
                continue;
            }
            for stmt in &body.stmts {
                match stmt {
                    Stmt::Expr(e) | Stmt::Let { value: Some(e), .. } => {
                        walk(e, &locations, &mut result)
                    }
                    _ => {}
                }
            }
            if let Some(tail) = &body.tail {
                walk(tail, &locations, &mut result);
            }
        }
        assert_eq!(
            result,
            [
                "[line 3] dbg",
                "[line 5] dbg",
                "[line 6] dbg",
                "[line 7] dbg"
            ]
        );
    }

    #[test]
    fn suppresses_locations_for_missing_source_and_imports() {
        assert_eq!(DebugLocations::from_source("").site(Span::new(0, 3)), "dbg");
        assert!(sites("import(\"local.mika\")\nfunc main() { dbg(3) }\n")
            .iter()
            .all(|s| s == "dbg"));
    }

    #[test]
    fn ignores_comment_and_literal_words() {
        let source =
            "// dbg here is not a call\nfunc main() {\nprintln(\"dbg\")\n/* dbg */ dbg(3)\n}\n";
        assert_eq!(sites(source), ["[line 4] dbg"]);
    }
}
