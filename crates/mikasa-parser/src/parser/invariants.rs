//! Emit sealed storage for opted-in scalar structs. Rust cannot mutate their
//! public read view: all safe writes go through a validate-before-commit method.
use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
};

use mikasa_syntax::{
    invariants::{self, Spec},
    tokenizer::{
        kind::TokenKind as K,
        tokens::{Data, Token},
    },
};

fn token(kind: K, value: impl Into<String>) -> Token {
    let value = value.into();
    Token::new(kind, value.clone(), value.len(), Data::None, true)
}

fn value(tokens: &[Token], at: usize) -> &str {
    tokens.get(at).map_or("", |t| t.value.as_str())
}

fn stop_rhs(tokens: &[Token], start: usize) -> Option<usize> {
    let mut nest = 0usize;
    for (i, tok) in tokens.iter().enumerate().skip(start) {
        match tok.kind {
            K::BraceStart | K::BracketStart | K::ParametersStart | K::ParenthesesStart => nest += 1,
            K::BraceEnd | K::BracketEnd | K::ParametersEnd | K::ParenthesesEnd => {
                if nest == 0 {
                    return (i > start).then_some(i);
                }
                nest -= 1;
            }
            K::Newline | K::Semicolon | K::Eof if nest == 0 => return (i > start).then_some(i),
            _ => {}
        }
    }
    None
}

fn module(name: &str) -> String {
    format!("__mikasa_invariant_{name}")
}

pub(super) fn rewrite(tokens: Vec<Token>) -> (Vec<Token>, Vec<String>) {
    if !tokens.iter().any(|t| t.value == "invariant") {
        return (tokens, Vec::new());
    }
    let mut errors = Vec::new();
    let mut specs = HashMap::new();
    let mut skip = HashMap::new();
    let mut brace = 0usize;
    let mut i = 0usize;
    while i < tokens.len() {
        if tokens[i].kind == K::Struct || tokens[i].value == "class" {
            match invariants::read_at(&tokens, i) {
                Ok(Some((spec, end))) => {
                    let name = spec.name.clone();
                    if brace != 0 {
                        errors
                            .push("type invariants are supported only on top-level structs".into());
                    }
                    if specs.insert(name.clone(), spec).is_some() {
                        errors.push(format!("duplicate invariant struct {name}"));
                    }
                    skip.insert(i, end);
                    i = end;
                    continue;
                }
                Err(e) => errors.push(e.message),
                Ok(None) => {}
            }
        }
        match tokens[i].kind {
            K::BraceStart => brace += 1,
            K::BraceEnd => brace = brace.saturating_sub(1),
            _ => {}
        }
        i += 1;
    }
    if specs.is_empty() || !errors.is_empty() {
        return (tokens, errors);
    }
    // Never lower a possible shadowed local by guessing across a scope.
    // Simple assignments outside the selected binding shape hit ordinary
    // Rust's immutable Deref view; callers use the checked setter instead.
    let mut locals = vec![HashMap::<String, String>::new()];
    let mut rest = HashMap::<usize, Vec<Token>>::new();
    let mut replace = HashMap::<usize, Vec<Token>>::new();
    let mut skip_to = HashMap::<usize, usize>::new();
    let mut seen_lit_close = HashSet::new();
    let mut i = 0usize;
    while i < tokens.len() {
        if let Some(end) = skip.get(&i) {
            i = *end;
            continue;
        }
        let t = &tokens[i];
        if matches!(t.value.as_str(), "var" | "mut" | "let")
            && tokens
                .get(i + 1)
                .is_some_and(|t| matches!(t.kind, K::Identifier | K::Param))
        {
            let root = &tokens[i + 1].value;
            let n = if value(&tokens, i + 2) == "=" {
                value(&tokens, i + 3)
            } else if value(&tokens, i + 2) == ":" {
                value(&tokens, i + 3)
            } else {
                ""
            };
            let bindings = locals.last_mut().unwrap();
            let recognized_call = value(&tokens, i + 4) == "::" && value(&tokens, i + 5) == "new";
            if specs.contains_key(n)
                && (value(&tokens, i + 2) == ":" || value(&tokens, i + 4) == "{" || recognized_call)
            {
                bindings.insert(root.clone(), n.to_owned());
            } else {
                bindings.remove(root);
            }
        } else if matches!(t.value.as_str(), "|" | "let" | "var") {
            // Destructuring and closure parameters can bind an existing name.
            locals.last_mut().unwrap().clear();
        }
        if let Some(ty) = locals.last().unwrap().get(&t.value) {
            if value(&tokens, i + 1) == "."
                && value(&tokens, i + 3) == "="
                && !i.checked_sub(1).is_some_and(|p| {
                    matches!(value(&tokens, p), "." | "?." | "::" | "*" | "&" | "&mut")
                })
            {
                let field = value(&tokens, i + 2);
                if specs[ty].fields.iter().any(|(name, _)| name == field) {
                    if let Some(end) = stop_rhs(&tokens, i + 4) {
                        replace.insert(
                            i + 2,
                            vec![
                                token(K::Identifier, format!("set_{field}")),
                                token(K::ParenthesesStart, "("),
                            ],
                        );
                        skip_to.insert(i + 3, i + 4);
                        // Assignment is the outer call, so its close follows
                        // any nested expression close scheduled earlier.
                        rest.entry(end)
                            .or_default()
                            .push(token(K::ParenthesesEnd, ")"));
                    }
                }
            }
        }
        if specs.contains_key(&t.value)
            && tokens
                .get(i + 1)
                .is_some_and(|b| b.kind == K::BraceStart && b.struct_brace)
            && !i.checked_sub(1).is_some_and(|p| {
                matches!(value(&tokens, p), "::" | "." | "impl" | "for" | "->" | ">")
            })
        {
            if let Some(end) = invariants::close(&tokens, i + 1) {
                if seen_lit_close.insert(end) {
                    replace.insert(
                        i,
                        vec![
                            token(K::Identifier, format!("{}::__mikasa_wrap", t.value)),
                            token(K::ParenthesesStart, "("),
                            token(K::Identifier, format!("{}::Fields", module(&t.value))),
                        ],
                    );
                    rest.entry(end + 1)
                        .or_default()
                        .insert(0, token(K::ParenthesesEnd, ")"));
                }
            }
        }
        if t.kind == K::BraceStart {
            locals.push(HashMap::new());
        } else if t.kind == K::BraceEnd && locals.len() > 1 {
            locals.pop();
        }
        i += 1;
    }
    let mut out = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        if let Some(extra) = rest.remove(&i) {
            out.extend(extra);
        }
        if let Some(end) = skip_to.get(&i) {
            i = *end;
            continue;
        }
        if let Some(items) = replace.remove(&i) {
            out.extend(items);
        } else {
            out.push(tokens[i].clone());
        }
        i += 1;
    }
    (out, errors)
}

pub(super) fn emit(spec: &Spec, public: bool) -> String {
    let Spec { name, fields, .. } = spec;
    let module = module(name);
    let mut out = format!("\n#[allow(non_snake_case, dead_code, unused_parens)] mod {module} {{\n");
    out.push_str("#[derive(Clone, Copy, Debug, PartialEq)]\npub struct Fields {\n");
    for (field, ty) in fields {
        writeln!(out, "pub {field}: ::core::primitive::{},", ty.rust()).unwrap();
    }
    writeln!(
        out,
        "}}\n#[derive(Clone, Copy, Debug, PartialEq)]\npub struct {name}(Fields);"
    )
    .unwrap();
    writeln!(out, "impl ::core::ops::Deref for {name} {{ type Target = Fields; fn deref(&self) -> &Fields {{ &self.0 }} }}").unwrap();
    writeln!(out, "impl {name} {{").unwrap();
    out.push_str("fn __mikasa_holds(__mikasa_value: &Fields) -> ::core::primitive::bool {\n");
    out.push_str(&super::contracts::emit_invariant_check(spec));
    out.push_str("\n}\n");
    let message = format!("type invariant failed for {name}");
    writeln!(out, "pub(super) fn __mikasa_wrap(fields: Fields) -> Self {{ ::core::assert!(Self::__mikasa_holds(&fields), {message:?}); Self(fields) }}").unwrap();
    out.push_str("pub fn new(");
    for (field, ty) in fields {
        write!(out, "{field}: ::core::primitive::{},", ty.rust()).unwrap();
    }
    out.push_str(") -> Self { Self::__mikasa_wrap(Fields {");
    for (field, _) in fields {
        write!(out, "{field},").unwrap();
    }
    out.push_str("}) }\n");
    for (field, ty) in fields {
        let ty = ty.rust();
        // Evaluate the predicate on a private copy. Neither false nor an
        // arithmetic error modifies the live value before unwinding.
        writeln!(out, "pub fn try_set_{field}(&mut self, value: ::core::primitive::{ty}) -> ::core::primitive::bool {{ let mut next = self.0; next.{field} = value; if !Self::__mikasa_holds(&next) {{ return false; }} self.0 = next; true }}").unwrap();
        writeln!(out, "pub fn set_{field}(&mut self, value: ::core::primitive::{ty}) {{ ::core::assert!(self.try_set_{field}(value), {message:?}); }}").unwrap();
    }
    let vis = if public { "pub " } else { "" };
    writeln!(out, "}}\n}}\n{vis}use self::{module}::{name};").unwrap();
    out
}
