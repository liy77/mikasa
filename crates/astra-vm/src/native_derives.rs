//! The checked native derive subset. Lower only a verified, scalar Default
//! to an ordinary inherent method before ADT and ownership checking. No new
//! bytecode variants, foreign Rust callbacks or runtime trait emulation.

use mikasa_syntax::{
    ast::Span,
    derives,
    expr::{Block, Expr, ExprKind, Literal, Stmt, Type},
    program::{Item, Program},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::collections::HashSet;

pub(crate) fn expand(program: &mut Program) -> Result<(), String> {
    if derives::first_explicit(&program.source).is_none() {
        return Ok(());
    }

    let tokens: Vec<_> = Tokenizer::source_tokens(&program.source)
        .filter(|(t, _)| {
            !matches!(
                t.kind,
                TokenKind::Whitespace
                    | TokenKind::Newline
                    | TokenKind::Comment
                    | TokenKind::DocComment
                    | TokenKind::Eof
            )
        })
        .collect();
    let mut cursor = 0usize;
    let mut depth = 0usize;
    let mut generated = Vec::new();
    let mut masked = Vec::new();
    let mut owners = HashSet::new();
    while cursor < tokens.len() {
        let (token, range) = &tokens[cursor];
        let Some(parsed) = (token.kind == TokenKind::Attribute)
            .then(|| derives::names(&token.value))
            .flatten()
        else {
            match token.kind {
                TokenKind::BraceStart => depth += 1,
                TokenKind::BraceEnd => depth = depth.saturating_sub(1),
                _ => {}
            }
            cursor += 1;
            continue;
        };
        let span = Span::new(range.start as u32, range.end as u32);
        let fail =
            |message: &str| format!("native derive @ {}..{}: {message}", span.start, span.end);
        if depth != 0 {
            return Err(fail("derive is only supported on a top-level named struct"));
        }
        let names = parsed.map_err(fail)?;
        if names != ["Default"] {
            return Err(fail("Astra native supports only #[derive(Default)] on named scalar structs; other derives require the Rust backend"));
        }
        if cursor > 0 && tokens[cursor - 1].0.kind == TokenKind::Attribute
            || tokens
                .get(cursor + 1)
                .is_some_and(|(t, _)| t.kind == TokenKind::Attribute)
        {
            return Err(fail(
                "stacked attributes are not supported with native Default",
            ));
        }
        let mut next = cursor + 1;
        if tokens
            .get(next)
            .is_some_and(|(t, _)| matches!(t.value.as_str(), "pub" | "public"))
        {
            next += 1;
        }
        if tokens.get(next).map(|(t, _)| t.value.as_str()) != Some("struct")
            || tokens.get(next + 2).map(|(t, _)| t.value.as_str()) != Some("{")
        {
            return Err(fail(
                "native Default requires a non-generic named-field struct",
            ));
        }
        let name = &tokens[next + 1].0.value;
        let mut matches = program.items.iter().filter_map(|item| match item {
            Item::Struct {
                name: owner,
                fields,
                generics: None,
                ..
            } if owner == name => Some(fields),
            _ => None,
        });
        let Some(fields) = matches.next() else {
            return Err(fail("native Default requires a parsed plain struct, not an invariant or opaque declaration"));
        };
        if matches.next().is_some() || !owners.insert(name.clone()) || fields.is_empty() {
            return Err(fail(
                "native Default requires a uniquely declared nonempty struct",
            ));
        }
        if program.items.iter().any(|item| matches!(item, Item::Impl { target, trait_name, items, .. }
            if target == name && (trait_name.as_deref() == Some("Default") ||
                items.iter().any(|m| matches!(m, Item::Function { name, .. } | Item::GenericFunction { name, .. } if name == "default"))))) {
            return Err(fail("native derived Default conflicts with a user default implementation"));
        }
        let mut members = Vec::new();
        let mut field_names = HashSet::new();
        for field in fields {
            if !field_names.insert(field.name.clone()) {
                return Err(fail("native Default requires unique field names"));
            }
            let literal = match field.ty.as_ref() {
                Some(Type::Int) => Literal::Int(0),
                Some(Type::Bool) => Literal::Bool(false),
                _ => {
                    return Err(fail(
                        "native Default currently supports only int and bool fields",
                    ))
                }
            };
            members.push((
                field.name.clone(),
                Expr::new(ExprKind::Literal(literal), span),
            ));
        }
        // Use the existing checked method/nominal record machinery. Its
        // ABI and ownership checks still run, even if default is never called.
        generated.push(Item::Impl {
            trait_name: None,
            target: name.clone(),
            items: vec![Item::Function {
                name: "default".into(),
                params: vec![],
                return_type: Some(Type::Named(name.clone(), vec![])),
                is_unsafe: false,
                body: Block {
                    stmts: vec![Stmt::Return {
                        value: Some(Expr::new(
                            ExprKind::StructLit {
                                name: name.clone(),
                                fields: members,
                                spread: None,
                            },
                            span,
                        )),
                        span,
                    }],
                    tail: None,
                    span,
                },
                span,
            }],
            span,
        });
        masked.push(range.clone());
        cursor = next;
    }

    // Only mask attributes after verifying all requests. Keep every byte and
    // line offset stable for diagnostics. The generated ordinary AST method
    // is now the implementation; raw source snapshots used by artifact/source
    // locks are collected before admission, and replay regenerates it.
    let mut source = program.source.as_bytes().to_vec();
    for range in masked {
        for byte in &mut source[range] {
            if !matches!(*byte, b'\r' | b'\n') {
                *byte = b' ';
            }
        }
    }
    program.source =
        String::from_utf8(source).expect("attribute masking covers entire UTF-8 token");
    program.items.extend(generated);
    Ok(())
}
