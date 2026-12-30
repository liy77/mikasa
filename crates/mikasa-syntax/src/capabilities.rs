//! Opt-in, conservative host-effect contracts over Mikasa's existing AST.
//!
//! `#[needs(io, fs)]` on a top-level `func` bounds its own and its callees'
//! known host effects. `#[needs()]` allows none of them. Neither this pass nor
//! its annotations provide OS sandboxing, termination, memory or general
//! Rust-purity guarantees. Calls the checker cannot resolve are *errors* in
//! the checked graph, even when every supported capability is listed.
#![forbid(unsafe_code)]

use crate::{
    ast::Span,
    config::{attribute, closer, item_end, opener, skip_newlines, Lexeme},
    expr::{Block, Expr, ExprKind, Literal, Pattern, Stmt, StrPart, Type, UnOp},
    program::{parse_effect_tokens, ImportKind, Item, Program},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer, tokens::Token},
};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    fmt,
    ops::Range,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    Io = 1,
    Fs = 2,
    Net = 4,
    Process = 8,
    Time = 16,
    Env = 32,
}
use Capability::*;

impl Capability {
    const ORDERED: [Self; 6] = [Io, Fs, Net, Process, Time, Env];

    fn name(self) -> &'static str {
        match self {
            Io => "io",
            Fs => "fs",
            Net => "net",
            Process => "process",
            Time => "time",
            Env => "env",
        }
    }

    fn parse(word: &str) -> Option<Self> {
        Self::ORDERED.into_iter().find(|cap| cap.name() == word)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityDecl {
    pub function: String,
    pub span: Span,
    pub allowed: Vec<Capability>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapabilityError {
    pub span: Span,
    pub message: String,
    /// Function whose declaration owns the diagnostic span, if known.
    pub function: Option<String>,
}

impl CapabilityError {
    fn at(range: Range<usize>, message: impl Into<String>) -> Self {
        Self {
            span: span(range),
            message: message.into(),
            function: None,
        }
    }

    fn on(decl: &CapabilityDecl, message: impl Into<String>) -> Self {
        Self {
            span: decl.span,
            message: message.into(),
            function: Some(decl.function.clone()),
        }
    }
}

impl fmt::Display for CapabilityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "needs @ {}..{}: {}",
            self.span.start, self.span.end, self.message
        )
    }
}

impl std::error::Error for CapabilityError {}

fn span(range: Range<usize>) -> Span {
    Span {
        start: u32::try_from(range.start).unwrap_or(u32::MAX),
        end: u32::try_from(range.end).unwrap_or(u32::MAX),
    }
}

fn source_tokens(input: &str) -> impl Iterator<Item = Lexeme> {
    Tokenizer::source_tokens(input).filter(|(t, r)| {
        !r.is_empty()
            && !matches!(
                t.kind,
                TokenKind::Whitespace | TokenKind::Comment | TokenKind::DocComment | TokenKind::Eof
            )
    })
}

fn trivia(mut text: &str) -> &str {
    loop {
        text = text.trim_start();
        if !text.starts_with("//") {
            return text;
        }
        text = text.find('\n').map_or("", |i| &text[i + 1..]);
    }
}

fn needs_attribute(text: &str) -> Option<&str> {
    let rest = trivia(text.strip_prefix("#[")?).strip_prefix("needs")?;
    (!rest.starts_with(|c: char| c.is_alphanumeric() || c == '_')).then_some(rest)
}

fn marker_at(tokens: &[Lexeme], i: usize) -> bool {
    let t = &tokens[i];
    if attribute(t).and_then(needs_attribute).is_some() {
        return true;
    }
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
            .is_some_and(|t| t.0.value == "needs")
}

fn predicate(mut text: &str, range: Range<usize>) -> Result<Vec<Capability>, CapabilityError> {
    let err = |message| CapabilityError::at(range.clone(), message);
    text = trivia(text)
        .strip_prefix('(')
        .ok_or_else(|| err("expected #[needs(io, fs, ...)] or #[needs()]"))?;
    let mut allowed = Vec::new();
    loop {
        text = trivia(text);
        if let Some(rest) = text.strip_prefix(')') {
            text = rest;
            break;
        }
        let len = text
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        if len == 0 {
            return Err(err("expected capability name in #[needs(...)]"));
        }
        let (word, rest) = text.split_at(len);
        let Some(cap) = Capability::parse(word) else {
            return Err(CapabilityError::at(
                range,
                format!("unknown capability `{word}`"),
            ));
        };
        if allowed.contains(&cap) {
            return Err(CapabilityError::at(
                range,
                format!("duplicate capability `{word}`"),
            ));
        }
        allowed.push(cap);
        text = trivia(rest);
        if let Some(rest) = text.strip_prefix(',') {
            text = rest;
        } else if !text.starts_with(')') {
            return Err(err("expected ',' or ')' in #[needs(...)]"));
        }
    }
    if trivia(text) != "]" {
        return Err(err("unexpected text after needs capability list"));
    }
    Ok(allowed)
}

/// An explicitly selected JavaScript name and its Mikasa implementation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsExport {
    pub function: String,
    pub name: String,
    pub span: Span,
}

pub fn portable_export_name(name: &str) -> bool {
    name.len() <= 80
        && name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && !name.contains("__")
        && !name.ends_with('_')
}

fn js_marker(text: &str) -> Option<&str> {
    let rest = text
        .strip_prefix("#[")?
        .trim_start()
        .strip_prefix("js")?
        .trim_start();
    rest.strip_prefix('.').map(str::trim_start)
}

fn js_name(text: &str, range: Range<usize>) -> Result<Option<String>, CapabilityError> {
    let invalid = || {
        CapabilityError::at(
            range.clone(),
            "expected #[js.export] or #[js.export(\"name\")]",
        )
    };
    let rest = text.strip_prefix("export").ok_or_else(invalid)?.trim();
    let rest = rest.strip_suffix(']').ok_or_else(invalid)?.trim();
    if rest.is_empty() {
        return Ok(None);
    }
    let alias = rest
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .and_then(|s| s.trim().strip_prefix('"'))
        .and_then(|s| s.strip_suffix('"'))
        .ok_or_else(invalid)?;
    if !portable_export_name(alias) || alias == "default" {
        return Err(CapabilityError::at(
            range,
            format!("invalid JavaScript export name `{alias}` (default is reserved)"),
        ));
    }
    Ok(Some(alias.to_owned()))
}

/// Validate and mask Node-API metadata, preserving source offsets for check/LSP.
pub fn strip_js_exports(source: &str) -> Result<(Cow<'_, str>, Vec<JsExport>), CapabilityError> {
    if !source.contains('#') || !source.contains("js") {
        return Ok((Cow::Borrowed(source), Vec::new()));
    }
    let tokens: Vec<_> = source_tokens(source).collect();
    let mut scopes = Vec::new();
    let mut exports = Vec::new();
    let mut masks = Vec::new();
    let mut seen = HashSet::new();
    let mut at_start = true;
    let mut i = 0;
    while let Some(t) = tokens.get(i) {
        if at_start && scopes.is_empty() && attribute(t).is_some() {
            let mut anno = None;
            let mut has_needs = false;
            while let Some(t) = tokens.get(i).filter(|t| attribute(t).is_some()) {
                if let Some(marker) = attribute(t).and_then(js_marker) {
                    if anno.is_some() {
                        return Err(CapabilityError::at(
                            t.1.clone(),
                            "only one #[js.export] per function",
                        ));
                    }
                    anno = Some((js_name(marker, t.1.clone())?, t.1.clone()));
                }
                has_needs |= attribute(t).and_then(needs_attribute).is_some();
                i = skip_newlines(&tokens, i + 1);
            }
            if let Some((alias, range)) = anno {
                let head = crate::config::after_visibility(&tokens, i);
                if tokens.get(head).is_none_or(|t| t.0.value != "func") {
                    return Err(CapabilityError::at(
                        range,
                        "js.export must annotate a safe top-level Mikasa func",
                    ));
                }
                if !has_needs {
                    return Err(CapabilityError::at(
                        range,
                        "js.export requires an explicit #[needs(...)] contract",
                    ));
                }
                let end = item_end(&tokens, i, range.clone())
                    .map_err(|e| CapabilityError::at(range.clone(), e.message))?;
                let header = &tokens[head + 1..end];
                let function = header
                    .iter()
                    .position(|t| opener(t) == Some(')'))
                    .and_then(|p| p.checked_sub(1))
                    .and_then(|p| header.get(p))
                    .filter(|t| t.0.kind == TokenKind::Identifier)
                    .map(|t| t.0.value.clone())
                    .ok_or_else(|| {
                        CapabilityError::at(
                            range.clone(),
                            "expected a named function after #[js.export]",
                        )
                    })?;
                let head_words: Vec<_> = tokens[head..end]
                    .iter()
                    .take_while(|t| t.0.kind != TokenKind::BraceStart)
                    .filter(|t| t.0.kind != TokenKind::Newline)
                    .map(|t| t.0.value.as_str())
                    .collect();
                let signature_error = || {
                    CapabilityError::at(range.clone(), "js.export requires a fixed scalar signature (owned strings, integers, floats, bool, or void return)")
                };
                let open = head_words
                    .iter()
                    .position(|&word| word == "(")
                    .ok_or_else(signature_error)?;
                let close = head_words
                    .iter()
                    .position(|&word| word == ")")
                    .ok_or_else(signature_error)?;
                if close <= open {
                    return Err(signature_error());
                }
                let result = match (&head_words[..open], &head_words[close + 1..]) {
                    (["func", function_name], []) if *function_name == function => "void",
                    (["func", ty, function_name], []) if *function_name == function => ty,
                    (["func", function_name], ["-", ">", ty]) if *function_name == function => ty,
                    _ => return Err(signature_error()),
                };
                let scalar =
                    |ty: &str, result: bool| match crate::lexicon::convert_type(ty).as_str() {
                        "i8" | "i16" | "i32" | "i64" | "u8" | "u16" | "u32" | "u64" | "f32"
                        | "f64" | "bool" | "String" => true,
                        "()" => result,
                        _ => false,
                    };
                let args = &head_words[open + 1..close];
                let args = args.strip_suffix(&[","]).unwrap_or(args);
                if !scalar(result, true)
                    || (!args.is_empty()
                        && (args.split(|&word| word == ",").count() > 32
                            || args
                                .split(|&word| word == ",")
                                .any(|param| !matches!(param, [_, ":", ty] if scalar(ty, false)))))
                {
                    return Err(signature_error());
                }
                let name = alias.unwrap_or_else(|| function.clone());
                if function == "main"
                    || !portable_export_name(&function)
                    || !portable_export_name(&name)
                    || name == "default"
                {
                    return Err(CapabilityError::at(
                        range,
                        "invalid Node-API export function or JavaScript name",
                    ));
                }
                if !seen.insert(name.clone()) {
                    return Err(CapabilityError::at(
                        range,
                        format!("duplicate JavaScript export name `{name}`"),
                    ));
                }
                exports.push(JsExport {
                    function,
                    name,
                    span: span(range.clone()),
                });
                masks.push(range);
            }
            continue;
        }
        if attribute(t).and_then(js_marker).is_some()
            || (t.0.value == "#"
                && tokens.get(i + 1).is_some_and(|t| opener(t) == Some(']'))
                && tokens
                    .get(skip_newlines(&tokens, i + 2))
                    .is_some_and(|t| t.0.value == "js"))
        {
            return Err(CapabilityError::at(
                t.1.clone(),
                "expected a complete #[js.export] before a top-level function",
            ));
        }
        if let Some(end) = opener(t) {
            scopes.push(end);
            at_start = false;
        } else if let Some(end) = closer(t) {
            if scopes.last() == Some(&end) {
                scopes.pop();
            }
            at_start = scopes.is_empty() && end == '}';
        } else if t.0.kind == TokenKind::Semicolon
            || (t.0.kind == TokenKind::Newline && t.0.value.contains(';'))
        {
            at_start = scopes.is_empty();
        } else if t.0.kind != TokenKind::Newline {
            at_start = false;
        }
        i += 1;
    }
    if masks.is_empty() {
        return Ok((Cow::Borrowed(source), exports));
    }
    let mut out = source.as_bytes().to_vec();
    for range in masks {
        for b in &mut out[range] {
            if !matches!(*b, b'\r' | b'\n') {
                *b = b' ';
            }
        }
    }
    Ok((
        Cow::Owned(String::from_utf8(out).expect("whole UTF-8 annotation masked")),
        exports,
    ))
}

/// Strip only recognized free-function annotations (keeping byte length and
/// line endings). This does not resolve imports or prove effects.
pub fn strip_declarations(
    source: &str,
) -> Result<(Cow<'_, str>, Vec<CapabilityDecl>), CapabilityError> {
    match strip_js_exports(source)?.0 {
        Cow::Borrowed(source) => strip_needs(source),
        Cow::Owned(source) => {
            let (stripped, decls) = strip_needs(&source)?;
            Ok((Cow::Owned(stripped.into_owned()), decls))
        }
    }
}

fn strip_needs(source: &str) -> Result<(Cow<'_, str>, Vec<CapabilityDecl>), CapabilityError> {
    if !source.contains('#') || !source.contains("needs") {
        return Ok((Cow::Borrowed(source), Vec::new()));
    }
    let tokens: Vec<_> = source_tokens(source).collect();
    let mut scopes = Vec::new();
    let mut masks = Vec::new();
    let mut decls = Vec::new();
    let mut at_start = true;
    let mut i = 0;
    while let Some(t) = tokens.get(i) {
        if at_start && scopes.is_empty() && attribute(t).is_some() {
            let mut contract = None;
            let begin = i;
            while let Some(t) = tokens.get(i).filter(|t| attribute(t).is_some()) {
                if let Some(args) = attribute(t).and_then(needs_attribute) {
                    if contract.is_some() {
                        return Err(CapabilityError::at(
                            t.1.clone(),
                            "only one #[needs(...)] per function",
                        ));
                    }
                    contract = Some((predicate(args, t.1.clone())?, t.1.clone()));
                }
                i = skip_newlines(&tokens, i + 1);
            }
            if let Some((allowed, range)) = contract {
                if (begin..i)
                    .any(|j| attribute(&tokens[j]).is_some_and(|a| needs_attribute(a).is_none()))
                {
                    return Err(CapabilityError::at(
                        range,
                        "other attributes on a #[needs] function are not checked",
                    ));
                }
                let head = crate::config::after_visibility(&tokens, i);
                if tokens.get(head).is_none_or(|t| t.0.value != "func") {
                    return Err(CapabilityError::at(
                        range,
                        "needs must annotate a top-level Mikasa func",
                    ));
                }
                let end = item_end(&tokens, i, range.clone())
                    .map_err(|e| CapabilityError::at(range.clone(), e.message))?;
                let header = &tokens[head + 1..end];
                if header.first().is_some_and(|t| t.0.value == "<") {
                    return Err(CapabilityError::at(
                        range,
                        "needs does not yet support generic function declarations",
                    ));
                }
                // Mikasa declarations place the function name directly before
                // their first parameter list. Tuple return types are already
                // lexed as one ReturnType token.
                let Some(name) = header
                    .iter()
                    .position(|t| opener(t) == Some(')'))
                    .and_then(|p| p.checked_sub(1))
                    .and_then(|p| header.get(p))
                    .filter(|t| t.0.kind == TokenKind::Identifier)
                else {
                    return Err(CapabilityError::at(
                        range,
                        "expected a named function and parameter list after #[needs(...)]",
                    ));
                };
                if let Some(nested) = (i..end).find(|&j| marker_at(&tokens, j)) {
                    return Err(CapabilityError::at(
                        tokens[nested].1.clone(),
                        "needs is only allowed on a top-level function",
                    ));
                }
                decls.push(CapabilityDecl {
                    function: name.0.value.clone(),
                    span: span(range.clone()),
                    allowed,
                });
                masks.push(range);
                i = end;
                continue;
            }
            continue;
        }
        if marker_at(&tokens, i) {
            return Err(CapabilityError::at(
                t.1.clone(),
                "expected a complete #[needs(...)] before a top-level function",
            ));
        }
        if let Some(end) = opener(t) {
            scopes.push(end);
            at_start = false;
        } else if let Some(end) = closer(t) {
            if scopes.last() == Some(&end) {
                scopes.pop();
            }
            at_start = scopes.is_empty() && end == '}';
        } else if t.0.kind == TokenKind::Semicolon
            || (t.0.kind == TokenKind::Newline && t.0.value.contains(';'))
        {
            at_start = scopes.is_empty();
        } else if t.0.kind != TokenKind::Newline {
            at_start = false;
        }
        i += 1;
    }
    if masks.is_empty() {
        return Ok((Cow::Borrowed(source), decls));
    }
    let mut out = source.as_bytes().to_vec();
    for range in masks {
        for b in &mut out[range] {
            if !matches!(*b, b'\r' | b'\n') {
                *b = b' ';
            }
        }
    }
    let out = String::from_utf8(out).map_err(|e| {
        let pos = e.utf8_error().valid_up_to();
        CapabilityError::at(pos..pos, "invalid source range for needs")
    })?;
    Ok((Cow::Owned(out), decls))
}

/// Build a strict checking view from source after `strip_declarations`.
/// The existing parser and AST are reused; unresolved macros and constructs
/// are marked explicitly. Never execute this checking-only AST.
pub fn parse_for_check(source: &str) -> Program {
    let expansion = match crate::macros::expand_source(source) {
        Ok(expansion) => expansion,
        Err(error) => {
            return Program {
                items: vec![],
                errors: vec![crate::program::ProgramError {
                    span: error.span,
                    message: error.message,
                }],
                source: source.to_owned(),
            }
        }
    };
    let wrappers = match crate::property_wrappers::lower_source(&expansion.source) {
        Ok(lowered) => lowered,
        Err(error) => {
            return Program {
                items: vec![],
                errors: vec![crate::program::ProgramError {
                    span: expansion.original_span(error.span),
                    message: error.message,
                }],
                source: source.to_owned(),
            }
        }
    };
    let inheritance = match crate::inheritance::lower_source(&wrappers.source) {
        Ok(lowered) => lowered,
        Err(error) => {
            return Program {
                items: vec![],
                errors: vec![crate::program::ProgramError {
                    span: expansion.original_span(wrappers.original_span(error.span)),
                    message: error.message,
                }],
                source: source.to_owned(),
            }
        }
    };
    let links = match crate::link::lower_source(&inheritance.source) {
        Ok(lowered) => lowered,
        Err(error) => {
            return Program {
                items: vec![],
                errors: vec![crate::program::ProgramError {
                    span: expansion.original_span(
                        wrappers.original_span(inheritance.original_span(error.span)),
                    ),
                    message: error.message,
                }],
                source: source.to_owned(),
            }
        }
    };
    let source = links.source.as_ref();
    let tokens = source_tokens(source)
        .map(|(mut t, r)| {
            if let Some(info) = &mut t.location_data {
                info.range = (r.start, r.end);
            }
            t
        })
        .collect();
    let mut program = parse_effect_tokens(source, tokens);
    for error in &mut program.errors {
        error.span = expansion.original_span(
            wrappers.original_span(inheritance.original_span(links.original_span(error.span))),
        );
    }
    program
}

/// Check and strip annotations in a single file or textually expanded source.
pub fn prepare_source(source: &str) -> Result<Cow<'_, str>, CapabilityError> {
    let expansion = crate::macros::expand_source(source).map_err(|e| CapabilityError {
        span: e.span,
        message: e.message,
        function: None,
    })?;
    let (stripped, decls) = strip_declarations(&expansion.source)?;
    let source = match stripped {
        Cow::Owned(text) => Cow::Owned(text),
        Cow::Borrowed(_) => expansion.source,
    };
    if !decls.is_empty() {
        check_program(&parse_for_check(&source), &decls)?;
    }
    Ok(source)
}

pub fn check_source(source: &str) -> Result<(), CapabilityError> {
    prepare_source(source).map(|_| ())
}

/// Check several selected Mikasa sources in one global call graph. Callers
/// must supply only modules that the executable graph actually imports.
pub fn prepare_sources<'a>(
    sources: impl IntoIterator<Item = &'a str>,
) -> Result<Vec<Cow<'a, str>>, CapabilityError> {
    let (mut all, mut decls) = (Vec::new(), Vec::new());
    for source in sources {
        let expansion = crate::macros::expand_source(source).map_err(|e| CapabilityError {
            span: e.span,
            message: e.message,
            function: None,
        })?;
        let (stripped, mut ds) = strip_declarations(&expansion.source)?;
        let input = match stripped {
            Cow::Owned(text) => Cow::Owned(text),
            Cow::Borrowed(_) => expansion.source,
        };
        all.push(input);
        decls.append(&mut ds);
    }
    if !decls.is_empty() {
        let mut program = Program {
            items: vec![],
            errors: vec![],
            source: String::new(),
        };
        for source in &all {
            let mut p = parse_for_check(source);
            program.items.append(&mut p.items);
            program.errors.append(&mut p.errors);
        }
        check_program(&program, &decls)?;
    }
    Ok(all)
}

pub(crate) fn tracked_macro(name: &str) -> bool {
    matches!(
        name,
        "print" | "println" | "eprint" | "eprintln" | "vec" | "dbg"
    )
}

/// Shared parser marks lexical constructs it cannot faithfully model for a
/// restricted function. This scans already-tokenized body/signature, not text.
pub(crate) fn opaque_function_tokens(tokens: &[Token]) -> Option<&'static str> {
    if tokens.iter().any(|t| t.kind == TokenKind::Unknown) {
        return Some("unknown source syntax");
    }
    // Calls in default parameter expressions and missing bodies can be
    // omitted by the general parser. Not part of the verified subset.
    let Some(open) = tokens.iter().position(|t| {
        matches!(
            t.kind,
            TokenKind::ParametersStart | TokenKind::ParenthesesStart
        )
    }) else {
        return Some("unverified function signature");
    };
    let mut level = 1i32;
    let mut end = None;
    for (i, t) in tokens.iter().enumerate().skip(open + 1) {
        match t.value.as_str() {
            "(" => level += 1,
            ")" => {
                level -= 1;
                if level == 0 {
                    end = Some(i);
                    break;
                }
            }
            "=" if level == 1 => return Some("unverified parameter default"),
            _ => {}
        }
    }
    let Some(end) = end else {
        return Some("unverified function signature");
    };
    if !tokens[end + 1..]
        .iter()
        .any(|t| t.kind == TokenKind::BraceStart || t.value == "=")
    {
        return Some("unverified function body");
    }
    for t in &tokens[end + 1..] {
        if t.kind == TokenKind::Attribute
            || matches!(
                t.value.as_str(),
                "unsafe"
                    | "asm"
                    | "extern"
                    | "static"
                    | "await"
                    | "async"
                    | "move"
                    | "macro_rules"
                    | "use"
                    | "import"
            )
        {
            return Some("unsafe or opaque source construct");
        }
    }
    // The program parser historically lowers expression-bodied sugar to an
    // implicit return. Keep it opaque here until both execution paths
    // faithfully handle leading statements and block delimiters.
    if tokens[end + 1..]
        .iter()
        .zip(tokens[end + 1..].iter().skip(1))
        .take_while(|(before, _)| before.kind != TokenKind::BraceStart)
        .any(|(before, after)| before.value == "=" && after.value == ">")
    {
        return Some("unverified expression-bodied function");
    }
    None
}

fn builtin(name: &str) -> Option<u8> {
    match name {
        "print" | "println" | "eprint" | "eprintln" | "dbg" => Some(Io as u8),
        "vec" | "Some" | "Ok" | "Err" => Some(0),
        _ => None,
    }
}

fn imported(module: &str, name: &str) -> Option<u8> {
    if crate::portable_std::module(module).is_some_and(|library| library.exports.contains(&name)) {
        return Some(0);
    }
    if module == "native_formats"
        || (module == "json" && (name.starts_with("doc_") || name.starts_with("json_doc_")))
    {
        return Some(Io as u8 | Net as u8 | Fs as u8 | Env as u8 | Process as u8);
    }
    match (module, name) {
        ("fs", "join_path") => Some(0),
        (
            "fs",
            "read" | "write" | "append" | "exists" | "is_file" | "is_dir" | "mkdir" | "remove_file"
            | "remove_dir" | "copy" | "rename" | "size" | "list" | "read_lines" | "fs_entry"
            | "fs_children" | "read_text_bounded" | "list_sorted" | "write_text_atomic",
        ) => Some(Fs as u8),
        ("kv", "get" | "put" | "put_many" | "delete" | "compare_exchange") => Some(Fs as u8),
        ("du", "du") | ("fd", "fd" | "fd_all") => Some(Fs as u8),
        // These exact entry points only transform a bounded byte vector. An
        // arbitrary import or a new function under this name is still opaque.
        ("zlib_bytes", "zlib_compress_bytes" | "zlib_decompress_bytes") => Some(0),
        ("http_guarded", "get_text") => Some(Net as u8),
        ("http", "download") => Some(Net as u8 | Fs as u8),
        (
            "http",
            "fetch" | "get" | "post" | "post_json" | "put" | "delete" | "request" | "get_status"
            | "ok" | "get_header",
        ) => Some(Net as u8),
        (
            "net",
            "resolve" | "local_ip" | "is_port_open" | "tcp_request" | "tcp_send" | "udp_send"
            | "udp_request",
        ) => Some(Net as u8),
        ("ws", "send" | "request") => Some(Net as u8 | Time as u8),
        (
            "time",
            "now_ms" | "now_secs" | "now_nanos" | "mono_ms" | "sleep_ms" | "sleep_secs" | "now_iso"
            | "iso8601",
        ) => Some(Time as u8),
        ("mika" | "cstd", "input" | "readln" | "read_int" | "read_float") => Some(Io as u8),
        (
            "mika" | "cstd",
            "read_file" | "write_file" | "append_file" | "exists" | "is_file" | "is_dir"
            | "list_dir",
        ) => Some(Fs as u8),
        ("mika" | "cstd", "env" | "args") => Some(Env as u8),
        ("mika" | "cstd", "now_ms" | "sleep_ms" | "rand_int") => Some(Time as u8),
        // Both backends share literal PATH lookup. Unlike `run`, `which`
        // does not dispatch to a shell or launch any child process.
        ("mika" | "cstd", "which") => Some(Env as u8 | Fs as u8),
        ("mika" | "cstd", "exit" | "die") => Some(Process as u8 | Io as u8),
        // Arbitrary execution can exercise all these effects. No narrower
        // privilege is asserted for a child process by this static checker.
        (
            "mika" | "cstd",
            "run" | "proc_spawn" | "proc_write_line" | "proc_try_stdout" | "proc_try_stderr"
            | "proc_alive" | "proc_kill",
        ) => Some(
            Capability::ORDERED
                .into_iter()
                .fold(0, |mask, cap| mask | cap as u8),
        ),
        (
            "mika" | "cstd",
            "trim" | "split" | "join" | "split_once" | "split_words" | "strip_prefix"
            | "strip_suffix" | "to_int" | "to_float",
        )
        | (
            "json",
            "parse" | "stringify" | "pretty" | "minify" | "get" | "get_int" | "get_float"
            | "get_bool" | "has" | "len" | "keys" | "decode" | "lookup" | "kind" | "as_int"
            | "as_float" | "as_bool" | "as_string" | "encode" | "object_keys" | "array_len",
        )
        | (
            "crypto",
            "base64_encode" | "base64_decode" | "hex_encode" | "crc32" | "sha256" | "sha512"
            | "hmac_sha256",
        )
        | ("url", "encode" | "encode_component" | "decode" | "join" | "query2")
        | ("csv_text", "parse" | "stringify")
        | (
            "text_data",
            "scalar_count" | "scalar_slice" | "utf8_to_bytes" | "utf8_from_bytes"
            | "stable_unique_ints",
        ) => Some(0),
        _ => None,
    }
}

struct Definition<'a> {
    body: &'a Block,
    params: &'a [crate::program::Param],
    result: Option<&'a Type>,
    is_unsafe: bool,
}

#[derive(Default)]
struct Summary {
    direct: Vec<(u8, String)>,
    calls: Vec<String>,
}

enum Symbol<'a> {
    User(&'a Definition<'a>),
    Effect(u8),
}

struct Graph<'a> {
    defs: HashMap<&'a str, Vec<Definition<'a>>>,
    imports: HashMap<&'a str, Vec<&'a str>>,
    glob: bool,
    extra_builtin: fn(&str) -> Option<&'static [Capability]>,
}

impl<'a> Graph<'a> {
    fn from_program(
        program: &'a Program,
        extra_builtin: fn(&str) -> Option<&'static [Capability]>,
    ) -> Self {
        let mut this = Self {
            defs: HashMap::new(),
            imports: HashMap::new(),
            glob: false,
            extra_builtin,
        };
        for item in &program.items {
            match item {
                Item::Function {
                    name,
                    params,
                    return_type,
                    is_unsafe,
                    body,
                    ..
                }
                | Item::GenericFunction {
                    name,
                    params,
                    return_type,
                    is_unsafe,
                    body,
                    ..
                } => {
                    this.defs.entry(name).or_default().push(Definition {
                        params,
                        result: return_type.as_ref(),
                        is_unsafe: *is_unsafe,
                        body,
                    });
                }
                Item::Import {
                    kind: ImportKind::Items(names),
                    path,
                    ..
                } => {
                    for n in names {
                        this.imports.entry(n).or_default().push(path);
                    }
                }
                Item::Import {
                    kind: ImportKind::Glob,
                    ..
                } => this.glob = true,
                _ => {}
            }
        }
        this
    }

    fn symbol(&self, name: &str) -> Result<Symbol<'_>, String> {
        let effect = builtin(name).or_else(|| {
            (self.extra_builtin)(name)
                .map(|caps| caps.iter().fold(0, |mask, cap| mask | *cap as u8))
        });
        let definitions = self.defs.get(name).map(Vec::as_slice).unwrap_or_default();
        let imports = self
            .imports
            .get(name)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if definitions.len() > 1
            || imports.len() > 1
            || (effect.is_some() && (!definitions.is_empty() || !imports.is_empty()))
        {
            return Err(format!("ambiguous definition for `{name}`"));
        }
        if let [def] = definitions {
            return match imports {
                [] => Ok(Symbol::User(def)),
                // Import provenance must be established by the loader:
                // if a binding still exists, it could override the local
                // function (notably a foreign module in the VM).
                _ => Err(format!(
                    "ambiguous local definition and import for `{name}`"
                )),
            };
        }
        if self.glob {
            return Err(format!("cannot verify `{name}` with opaque glob imports"));
        }
        if let [module] = imports {
            return imported(module, name)
                .map(Symbol::Effect)
                .ok_or_else(|| format!("opaque imported call `{module}::{name}`"));
        }
        effect
            .map(Symbol::Effect)
            .ok_or_else(|| format!("unknown or opaque call `{name}`"))
    }

    fn summarize(&self, name: &str) -> Result<Summary, String> {
        let Symbol::User(def) = self.symbol(name)? else {
            return Err(format!("`{name}` is not a unique Mikasa function"));
        };
        if def.is_unsafe {
            return Err("unsafe function cannot be verified".into());
        }
        if def
            .params
            .iter()
            .any(|p| p.ty.as_ref().is_none_or(|t| !scalar(t)))
            || def.result.is_some_and(|t| !scalar(t))
        {
            return Err("non-scalar or inferred parameter/return types cannot be verified".into());
        }
        let mut walker = Walker {
            graph: self,
            locals: HashSet::new(),
            summary: Summary::default(),
        };
        for p in def.params {
            walker.locals.insert(p.name.clone());
        }
        // Collect local bindings before resolving calls. CForge may resolve
        // a local function-valued variable before a global with the same
        // spelling, and a conservative rejection is safer than choosing.
        walker.collect_block(def.body);
        walker.block(def.body)?;
        Ok(walker.summary)
    }
}

/// Revised when more data types can be proven not to dispatch implicit Rust
/// operators, formatting, destructors or trait methods. A scalar allowlist
/// keeps this first effect model intentionally conservative.
fn scalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Int | Type::Float | Type::Float32 | Type::Bool | Type::Str | Type::Unit
    )
}

/// Enforce every annotation against the strict checking-only graph.
/// Summaries are memoized by unique name during this check, and a per-root
/// visited set handles recursive cycles without arbitrary recursion limits.
pub fn check_program(program: &Program, decls: &[CapabilityDecl]) -> Result<(), CapabilityError> {
    check_program_with_builtins(program, decls, |_| None)
}

/// Verify a program whose backend provides additional, target-specific operations.
/// Their reserved names do not affect ordinary VM or transpiled source.
pub fn check_program_with_builtins(
    program: &Program,
    decls: &[CapabilityDecl],
    extra_builtin: fn(&str) -> Option<&'static [Capability]>,
) -> Result<(), CapabilityError> {
    if decls.is_empty() {
        return Ok(());
    }
    if let Some(e) = program.errors.first() {
        return Err(CapabilityError::on(
            &decls[0],
            format!("source cannot be verified: {}", e.message),
        ));
    }
    if program
        .items
        .iter()
        .any(|item| matches!(item, Item::Impl { trait_name: Some(name), .. } if name == "Drop"))
    {
        return Err(CapabilityError::on(
            &decls[0],
            "implicit Drop effects are not yet verifiable in a #[needs] graph",
        ));
    }
    let graph = Graph::from_program(program, extra_builtin);
    let mut summaries: HashMap<String, Result<Summary, String>> = HashMap::new();
    let mut declared = HashSet::new();
    for d in decls {
        if !declared.insert(d.function.as_str()) {
            return Err(CapabilityError::on(
                d,
                format!("duplicate checked declaration for `{}`", d.function),
            ));
        }
        let mask = d.allowed.iter().fold(0, |mask, &cap| mask | cap as u8);
        let mut visited = HashSet::new();
        let mut pending = vec![d.function.clone()];
        while let Some(name) = pending.pop() {
            if !visited.insert(name.clone()) {
                continue;
            }
            let summary = summaries
                .entry(name.clone())
                .or_insert_with(|| graph.summarize(&name))
                .as_ref()
                .map_err(|reason| {
                    CapabilityError::on(
                        d,
                        format!("cannot verify `{}` via `{name}`: {reason}", d.function),
                    )
                })?;
            if let Some((effects, call)) = summary
                .direct
                .iter()
                .find(|(effects, _)| effects & !mask != 0)
            {
                let missing = Capability::ORDERED
                    .into_iter()
                    .filter(|cap| (*cap as u8) & effects & !mask != 0)
                    .map(Capability::name)
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(CapabilityError::on(
                    d,
                    format!(
                        "`{}` requires capability {missing} via `{name}` calling `{call}`",
                        d.function
                    ),
                ));
            }
            pending.extend(summary.calls.iter().rev().cloned());
        }
    }
    Ok(())
}

struct Walker<'a, 'b> {
    graph: &'a Graph<'b>,
    locals: HashSet<String>,
    summary: Summary,
}

impl Walker<'_, '_> {
    fn collect_block(&mut self, b: &Block) {
        for s in &b.stmts {
            self.collect_stmt(s);
        }
        if let Some(t) = &b.tail {
            self.collect_expr(t);
        }
    }
    fn collect_stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Let { name, value, .. } => {
                self.locals.insert(name.clone());
                if let Some(e) = value {
                    self.collect_expr(e)
                }
            }
            Stmt::For {
                pattern,
                body,
                iter,
                ..
            } => {
                self.collect_pattern(pattern);
                self.collect_expr(iter);
                self.collect_block(body);
            }
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                self.collect_expr(cond);
                if let Some(p) = let_pattern {
                    self.collect_pattern(p);
                }
                self.collect_block(then);
                if let Some(s) = els {
                    self.collect_stmt(s);
                }
            }
            Stmt::While {
                cond,
                let_pattern,
                body,
                ..
            } => {
                self.collect_expr(cond);
                if let Some(p) = let_pattern {
                    self.collect_pattern(p);
                }
                self.collect_block(body);
            }
            Stmt::Guard {
                cond,
                let_pattern,
                els,
                ..
            } => {
                self.collect_expr(cond);
                if let Some(p) = let_pattern {
                    self.collect_pattern(p);
                }
                self.collect_block(els);
            }
            Stmt::Loop { body, .. }
            | Stmt::Unsafe { body, .. }
            | Stmt::Defer { body, .. }
            | Stmt::BlockStmt(body) => self.collect_block(body),
            Stmt::Expr(e) | Stmt::IncDec { target: e, .. } => self.collect_expr(e),
            Stmt::Return { value: Some(e), .. } | Stmt::Yield { value: Some(e), .. } => {
                self.collect_expr(e)
            }
            _ => {}
        }
    }
    fn collect_expr(&mut self, e: &Expr) {
        // Blocks/control flow can appear inside arbitrary expressions.
        match &e.kind {
            ExprKind::Block(b) => self.collect_block(b),
            ExprKind::Match { scrutinee, arms } => {
                self.collect_expr(scrutinee);
                for arm in arms {
                    self.collect_pattern(&arm.pattern);
                    if let Some(g) = &arm.guard {
                        self.collect_expr(g);
                    }
                    self.collect_expr(&arm.body);
                }
            }
            ExprKind::Closure { params, body } => {
                self.locals.extend(params.iter().cloned());
                self.collect_expr(body);
            }
            _ => {
                let _ = visit_children(e, |e| {
                    self.collect_expr(e);
                    Ok(())
                });
            }
        }
    }
    fn collect_pattern(&mut self, p: &Pattern) {
        match p {
            Pattern::Ident(name) => {
                self.locals.insert(name.clone());
            }
            Pattern::TupleStruct { elems, .. } | Pattern::Or(elems) | Pattern::Tuple(elems) => {
                for e in elems {
                    self.collect_pattern(e);
                }
            }
            Pattern::Bind(name, p) => {
                self.locals.insert(name.clone());
                self.collect_pattern(p);
            }
            Pattern::Fields { fields, .. } => {
                for (_, p) in fields {
                    self.collect_pattern(p);
                }
            }
            _ => {}
        }
    }

    fn block(&mut self, b: &Block) -> Result<(), String> {
        for s in &b.stmts {
            self.stmt(s)?;
        }
        if let Some(t) = &b.tail {
            self.expr(t)?;
        }
        Ok(())
    }

    fn stmt(&mut self, s: &Stmt) -> Result<(), String> {
        match s {
            Stmt::Unsafe { .. } => Err("unsafe block cannot be verified".into()),
            Stmt::Let { ty, value, .. } => {
                if ty.as_ref().is_some_and(|ty| !scalar(ty)) {
                    return Err("non-scalar binding annotation cannot be verified".into());
                }
                self.optional(value.as_ref())
            }
            Stmt::Return { value, .. } | Stmt::Yield { value, .. } => self.optional(value.as_ref()),
            Stmt::Expr(e) | Stmt::IncDec { target: e, .. } => self.expr(e),
            Stmt::If {
                cond, then, els, ..
            } => {
                self.expr(cond)?;
                self.block(then)?;
                if let Some(s) = els {
                    self.stmt(s)?;
                }
                Ok(())
            }
            Stmt::While { cond, body, .. }
            | Stmt::Guard {
                cond, els: body, ..
            } => {
                self.expr(cond)?;
                self.block(body)
            }
            Stmt::For { iter, body, .. } => {
                if !matches!(iter.kind, ExprKind::Range { .. }) {
                    return Err("opaque iterator in capability-checked code".into());
                }
                self.expr(iter)?;
                self.block(body)
            }
            Stmt::Loop { body, .. } | Stmt::Defer { body, .. } | Stmt::BlockStmt(body) => {
                self.block(body)
            }
            // The contract parser admits only read-only scalar operators
            // and a parameter snapshot, not calls or runtime assignments.
            // Ghost names aren't real locals of the checked function body.
            Stmt::Contracts { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => Ok(()),
        }
    }

    fn optional(&mut self, expr: Option<&Expr>) -> Result<(), String> {
        if let Some(expr) = expr {
            self.expr(expr)?;
        }
        Ok(())
    }

    fn expr(&mut self, e: &Expr) -> Result<(), String> {
        match &e.kind {
            ExprKind::Call {
                callee,
                args,
                turbofish,
            } => {
                for arg in args {
                    self.expr(arg)?;
                }
                let ExprKind::Ident(name) = &callee.kind else {
                    return Err("opaque method, qualified or indirect call".into());
                };
                if turbofish.is_some() || self.locals.contains(name) {
                    return Err(format!("opaque generic or shadowed call `{name}`"));
                }
                match self.graph.symbol(name)? {
                    Symbol::Effect(0) => {}
                    Symbol::Effect(mask) => self.summary.direct.push((mask, name.clone())),
                    Symbol::User(_) => self.summary.calls.push(name.clone()),
                }
                Ok(())
            }
            ExprKind::Raw(reason) => Err(format!("opaque syntax: {reason}")),
            ExprKind::Closure { .. }
            | ExprKind::Path { .. }
            | ExprKind::Member { .. }
            | ExprKind::StructLit { .. } => {
                Err("opaque path, member, closure or user-defined construction".into())
            }
            ExprKind::Unary {
                op: UnOp::Deref | UnOp::RefMut | UnOp::Ref,
                ..
            } => Err("reference operations cannot be verified for needs".into()),
            ExprKind::Cast { ty, .. } if !scalar(ty) => {
                Err("non-scalar cast cannot be verified".into())
            }
            ExprKind::Block(b) => self.block(b),
            ExprKind::Match { scrutinee, arms } => {
                self.expr(scrutinee)?;
                for arm in arms {
                    self.optional(arm.guard.as_ref())?;
                    self.expr(&arm.body)?;
                }
                Ok(())
            }
            _ => visit_children(e, |e| self.expr(e)),
        }
    }
}

fn visit_children(
    e: &Expr,
    mut visit: impl FnMut(&Expr) -> Result<(), String>,
) -> Result<(), String> {
    match &e.kind {
        ExprKind::Literal(Literal::Str(t)) => {
            for piece in &t.parts {
                if let StrPart::Expr(e) = piece {
                    visit(e)?;
                }
            }
        }
        ExprKind::Literal(_) | ExprKind::Ident(_) | ExprKind::Path { .. } | ExprKind::Raw(_) => {}
        ExprKind::Call { callee, args, .. } => {
            visit(callee)?;
            for a in args {
                visit(a)?;
            }
        }
        ExprKind::Member { base, .. }
        | ExprKind::Cast { expr: base, .. }
        | ExprKind::Try { expr: base }
        | ExprKind::Unary { expr: base, .. } => visit(base)?,
        ExprKind::Index { base, index }
        | ExprKind::NullCoalesce {
            lhs: base,
            rhs: index,
        }
        | ExprKind::Binary {
            lhs: base,
            rhs: index,
            ..
        }
        | ExprKind::Assign {
            target: base,
            value: index,
            ..
        }
        | ExprKind::Range {
            start: base,
            end: index,
            ..
        } => {
            visit(base)?;
            visit(index)?;
        }
        ExprKind::Ternary { cond, then, els } => {
            visit(cond)?;
            visit(then)?;
            visit(els)?;
        }
        ExprKind::If { cond, then, els } => {
            visit(cond)?;
            visit(then)?;
            if let Some(e) = els {
                visit(e)?;
            }
        }
        ExprKind::Array(args) | ExprKind::Tuple(args) => {
            for a in args {
                visit(a)?;
            }
        }
        ExprKind::StructLit { fields, spread, .. } => {
            for (_, a) in fields {
                visit(a)?;
            }
            if let Some(e) = spread {
                visit(e)?;
            }
        }
        // Scope-bearing forms handled by the two walkers directly.
        ExprKind::Match { .. } | ExprKind::Block(_) | ExprKind::Closure { .. } => {}
    }
    Ok(())
}
