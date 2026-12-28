//! Bounded, pure evaluation of `comptime(expression)`.
//!
//! The selected source is lowered before backends see it. Nothing in this
//! stage invokes user/library code, accesses the filesystem or runs a VM.
//! Grammar and operator precedence come from the ordinary expression parser.
#![forbid(unsafe_code)]

use crate::{
    ast::Span,
    config::{closer, opener, Lexeme},
    expr::{parse_complete_expr, shift, BinOp, Expr, ExprKind, Literal, StrPart, UnOp},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{borrow::Cow, collections::BTreeMap, fmt, ops::Range};

const MAX_BYTES: usize = 4096;
const MAX_TOKENS: usize = 128;
const MAX_DEPTH: usize = 32;
const MAX_CONSTANTS: usize = 128;
const MAX_FORMS: usize = 1024;
const MAX_OUTPUT: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComptimeError {
    /// Original source bytes, before lowering.
    pub span: Span,
    pub message: String,
}

impl ComptimeError {
    fn at(range: &Range<usize>, message: impl Into<String>) -> Self {
        Self::new(
            Span::new(
                u32::try_from(range.start).unwrap_or(u32::MAX),
                u32::try_from(range.end).unwrap_or(u32::MAX),
            ),
            message,
        )
    }

    fn new(span: Span, message: impl Into<String>) -> Self {
        Self {
            span,
            message: message.into(),
        }
    }
}

impl fmt::Display for ComptimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "comptime @ {}..{}: {}",
            self.span.start, self.span.end, self.message
        )
    }
}

impl std::error::Error for ComptimeError {}

/// Lower unqualified comptime expressions in a file after target selection.
/// Literal and comment text, attributes, and qualified names are not scanned
/// for markers. A file with no forms borrows its input. Replacements retain
/// every CR/LF and preserve byte positions outside the form when the rendered
/// literal fits on one of its lines. A longer replacement can shift byte
/// offsets, but always preserves original line numbers.
pub fn lower_source(input: &str) -> Result<Cow<'_, str>, ComptimeError> {
    lower_source_mapped(input).map(|lowered| lowered.source)
}
#[derive(Debug)]
pub struct ComptimeExpansion<'a> {
    pub source: Cow<'a, str>,
    shifts: Vec<(Range<usize>, Range<usize>)>,
}
impl ComptimeExpansion<'_> {
    pub fn original_span(&self, span: Span) -> Span {
        let map = |at: u32, end: bool| {
            let at = at as usize;
            let mut growth = 0;
            for (new, old) in &self.shifts {
                if at < new.start {
                    break;
                }
                if at < new.end {
                    return if end {
                        old.end as u32
                    } else {
                        old.start as u32
                    };
                }
                growth += new.len() - old.len();
            }
            at.saturating_sub(growth) as u32
        };
        Span::new(
            map(span.start, false),
            map(span.end, true).max(map(span.start, false)),
        )
    }
}
pub fn lower_source_mapped(input: &str) -> Result<ComptimeExpansion<'_>, ComptimeError> {
    if !input.contains("comptime") {
        return Ok(ComptimeExpansion {
            source: Cow::Borrowed(input),
            shifts: Vec::new(),
        });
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
                && (t.kind != TokenKind::Newline || input[r.clone()].starts_with(';'))
        })
        .collect();
    let mut output = String::new();
    let mut written = 0;
    let mut shifts = Vec::new();
    let mut i = 0;
    let mut stack = Vec::new();
    let mut context = Context::new(input, &tokens);
    let mut forms = 0;
    while let Some(t) = tokens.get(i) {
        let name = t.0.value.as_str();
        if !matches!(name, "comptime" | "comptime_const" | "comptime_assert")
            || input.get(t.1.clone()) != Some(name)
            || tokens.get(i + 1).and_then(opener) != Some(')')
            || is_non_expression_name(&tokens, i)
        {
            if let Some(close) = opener(t) {
                stack.push(close);
            }
            if let Some(close) = closer(t) {
                if stack.last() == Some(&close) {
                    stack.pop();
                }
            }
            i += 1;
            continue;
        }
        forms += 1;
        if forms > MAX_FORMS {
            return Err(ComptimeError::at(
                &t.1,
                "too many compile-time forms in this file",
            ));
        }
        let (last, args) = collect_form(input, &tokens, i)?;
        let range = t.1.start..tokens[last].1.end;
        let span = Span::new(range.start as u32, range.end as u32);
        if written == 0 {
            output.reserve(input.len());
        }
        output.push_str(&input[written..range.start]);
        if name == "comptime" {
            if args.len() != 1 {
                return Err(ComptimeError::at(
                    &range,
                    "expected a single comptime expression",
                ));
            }
            let value = evaluate(&args[0], &context)?;
            let start = output.len();
            write_replacement(&mut output, &input[range.clone()], &value.source_literal());
            let generated = start..output.len();
            if generated.len() > range.len() {
                shifts.push((generated, range.clone()));
            }
        } else {
            // These are declarations, not runtime calls. Keep statement
            // boundaries explicit so a declaration cannot erase an operand.
            let start_ok = i == 0
                || tokens.get(i - 1).is_some_and(|prev| {
                    prev.0.value == ";"
                        || closer(prev) == Some('}')
                        || input[prev.1.end..range.start].contains(['\r', '\n'])
                });
            let next = tokens.get(last + 1);
            let end_ok = next.is_none_or(|next| {
                next.0.value == ";" || input[range.end..next.1.start].contains(['\r', '\n'])
            });
            if !stack.is_empty() || !start_ok || !end_ok {
                return Err(ComptimeError::at(
                    &range,
                    "compile-time declarations must be standalone file-scope forms",
                ));
            }
            if name == "comptime_const" {
                if args.len() != 2 || args[0].len() != 1 || !constant_name(&args[0][0].value) {
                    return Err(ComptimeError::at(&range,"expected comptime_const(NAME, expression) with an uppercase ASCII constant name"));
                }
                let key = args[0][0].value.clone();
                if context.constants.contains_key(&key) {
                    return Err(ComptimeError::at(
                        &range,
                        format!("duplicate compile-time constant {key}"),
                    ));
                }
                if context.constants.len() >= MAX_CONSTANTS {
                    return Err(ComptimeError::at(&range, "too many compile-time constants"));
                }
                let value = evaluate(&args[1], &context)?;
                context.constants.insert(key, value);
            } else {
                if !(1..=2).contains(&args.len()) {
                    return Err(ComptimeError::at(
                        &range,
                        "expected comptime_assert(condition[, message])",
                    ));
                }
                let result = evaluate(&args[0], &context)?.bool(span)?;
                let message = if let Some(arg) = args.get(1) {
                    let Value::Str(message) = evaluate(arg, &context)? else {
                        return Err(ComptimeError::at(
                            &range,
                            "compile-time assertion message must be a string",
                        ));
                    };
                    if message.len() > 256 {
                        return Err(ComptimeError::at(
                            &range,
                            "compile-time assertion message exceeds 256 bytes",
                        ));
                    }
                    format!(": {message:?}")
                } else {
                    String::new()
                };
                if !result {
                    return Err(ComptimeError::at(
                        &range,
                        format!("compile-time assertion failed{message}"),
                    ));
                }
            }
            // Erase the optional explicit terminator too. The declaration
            // carries no runtime binding, instruction or dependency.
            let end = if next.is_some_and(|n| n.0.value == ";") {
                tokens[last + 1].1.end
            } else {
                range.end
            };
            for ch in input[range.start..end].bytes() {
                output.push(if matches!(ch, b'\r' | b'\n') {
                    ch as char
                } else {
                    ' '
                });
            }
            written = end;
            i = last + 1 + usize::from(end > range.end);
            continue;
        }
        written = range.end;
        if output.len() > input.len().saturating_add(MAX_OUTPUT) {
            return Err(ComptimeError::at(
                &range,
                "compile-time expansion exceeds its output limit",
            ));
        }
        i = last + 1;
    }
    if written == 0 {
        return Ok(ComptimeExpansion {
            source: Cow::Borrowed(input),
            shifts: Vec::new(),
        });
    }
    output.push_str(&input[written..]);
    Ok(ComptimeExpansion {
        source: Cow::Owned(output),
        shifts,
    })
}
fn constant_name(s: &str) -> bool {
    let mut bytes = s.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_uppercase())
        && bytes.all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

fn is_non_expression_name(tokens: &[Lexeme], i: usize) -> bool {
    let Some(prev) = i.checked_sub(1).and_then(|i| tokens.get(i)) else {
        return false;
    };
    if matches!(prev.0.value.as_str(), "." | "?." | "::" | "fn" | "func")
        || prev.0.kind == TokenKind::ReturnType
        || (prev.0.value == "#" && prev.1.end == tokens[i].1.start)
    {
        return true;
    }

    if prev.0.kind == TokenKind::AngleEnd {
        // The nearest balanced generic list belongs to `func<T>`, not an
        // ordinary comparison immediately before a compile-time expression.
        let mut depth = 0usize;
        for j in (i.saturating_sub(MAX_TOKENS)..i).rev() {
            match tokens[j].0.kind {
                TokenKind::AngleEnd => depth += 1,
                TokenKind::AngleStart => {
                    depth -= 1;
                    if depth == 0 {
                        return j > 0 && tokens[j - 1].0.value == "func";
                    }
                }
                _ => {}
            }
        }
    }
    false
}

fn collect_form(
    input: &str,
    tokens: &[Lexeme],
    first: usize,
) -> Result<(usize, Vec<Vec<crate::tokenizer::tokens::Token>>), ComptimeError> {
    let marker = &tokens[first].1;
    let mut stack = vec![')'];
    let mut args = Vec::new();
    let mut expr_tokens: Vec<crate::tokenizer::tokens::Token> = Vec::new();
    for (i, entry) in tokens.iter().enumerate().skip(first + 2) {
        let (token, range) = entry;
        if range.end.saturating_sub(marker.start) > MAX_BYTES || i - first > MAX_TOKENS {
            return Err(ComptimeError::at(
                marker,
                "compile-time expression exceeds its size limit",
            ));
        }
        if let Some(close) = opener(entry) {
            stack.push(close);
            if stack.len() > MAX_DEPTH {
                return Err(ComptimeError::at(
                    range,
                    "compile-time expression is nested too deeply",
                ));
            }
        }
        if let Some(found) = closer(entry) {
            if stack.pop() != Some(found) {
                return Err(ComptimeError::at(
                    range,
                    "mismatched delimiter in comptime expression",
                ));
            }
            if stack.is_empty() {
                if expr_tokens.is_empty() {
                    return Err(ComptimeError::at(
                        marker,
                        "expected a single comptime expression",
                    ));
                }
                args.push(expr_tokens);
                return Ok((i, args));
            }
        }
        let raw = input.get(range.clone()).unwrap_or_default();
        if raw == "," && stack.len() == 1 {
            if expr_tokens.is_empty() {
                return Err(ComptimeError::at(range, "empty compile-time argument"));
            }
            args.push(std::mem::take(&mut expr_tokens));
            continue;
        }
        let separated_logical = matches!(raw, "&" | "|")
            && expr_tokens.last().is_some_and(|prev| {
                prev.value == raw
                    && prev
                        .location_data
                        .as_ref()
                        .is_some_and(|info| info.range.1 != range.start)
            });
        if separated_logical || !allowed_token(token.kind, raw, &token.value) {
            return Err(ComptimeError::at(
                range,
                "only pure scalar expressions are allowed in comptime",
            ));
        }
        let mut token = token.clone();
        if let Some(info) = &mut token.location_data {
            info.range = (range.start, range.end);
        }
        expr_tokens.push(token);
    }
    Err(ComptimeError::at(
        marker,
        "unterminated comptime expression",
    ))
}
fn evaluate(
    tokens: &[crate::tokenizer::tokens::Token],
    context: &Context,
) -> Result<Value, ComptimeError> {
    let expr = parse_complete_expr(tokens).map_err(|e| ComptimeError::new(e.span, e.message))?;
    infer(&expr, 0, context)?;
    eval(&expr, context)
}

fn allowed_token(kind: TokenKind, raw: &str, value: &str) -> bool {
    match kind {
        TokenKind::String => raw == value && valid_string(raw),
        TokenKind::Number => raw == value && raw.bytes().all(|b| b.is_ascii_digit()),
        _ if raw.trim_end_matches(' ') != value => false,
        _ if constant_name(value) || intrinsic(value).is_some() => true,
        _ => matches!(
            value,
            "true"
                | "false"
                | "if"
                | "else"
                | "comptime"
                | "("
                | ")"
                | "{"
                | "}"
                | ","
                | "?"
                | ":"
                | "+"
                | "-"
                | "*"
                | "/"
                | "%"
                | "&"
                | "|"
                | "^"
                | "&&"
                | "||"
                | "!"
                | "=="
                | "!="
                | "<"
                | "<="
                | ">"
                | ">="
        ),
    }
}

// The common lexer stores character, raw and byte string tokens as String
// too. Restrict this stage to ordinary quoted strings with escapes that agree
// between the interpreter and Rust; interpolated input is a different kind.
fn valid_string(raw: &str) -> bool {
    let Some(body) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return false;
    };
    let mut chars = body.chars();
    while let Some(ch) = chars.next() {
        if ch.is_control() || ch == '"' {
            return false;
        }
        if ch != '\\' {
            continue;
        }
        match chars.next() {
            Some('n' | 'r' | 't' | '0' | '\\' | '"' | '\'') => {}
            Some('x') => {
                if !chars.next().is_some_and(|c| matches!(c, '0'..='7'))
                    || !chars.next().is_some_and(|c| c.is_ascii_hexdigit())
                {
                    return false;
                }
            }
            Some('u') if chars.next() == Some('{') => {
                let mut digits = 0;
                let mut scalar = 0;
                loop {
                    match chars.next() {
                        Some('}') if digits > 0 && char::from_u32(scalar).is_some() => break,
                        Some(c) if c.is_ascii_hexdigit() && digits < 6 => {
                            scalar = scalar * 16 + c.to_digit(16).unwrap_or_default();
                            digits += 1;
                        }
                        _ => return false,
                    }
                }
            }
            _ => return false,
        }
    }
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Type {
    Int,
    Bool,
    Str,
}

#[derive(Clone)]
enum Value {
    Int(i64),
    Bool(bool),
    Str(String),
}

impl Value {
    fn ty(&self) -> Type {
        match self {
            Self::Int(_) => Type::Int,
            Self::Bool(_) => Type::Bool,
            Self::Str(_) => Type::Str,
        }
    }
    fn source_literal(&self) -> String {
        match self {
            Self::Int(n) => n.to_string(),
            Self::Bool(b) => b.to_string(),
            // Ordinary quoted source keeps original backend string semantics.
            // Escape dollars so the new literal cannot become interpolation.
            Self::Str(s) => format!("{s:?}").replace('$', "\\x24"),
        }
    }

    fn bool(self, span: Span) -> Result<bool, ComptimeError> {
        match self {
            Self::Bool(b) => Ok(b),
            _ => Err(ComptimeError::new(span, "expected a boolean condition")),
        }
    }
}

fn intrinsic(name: &str) -> Option<(&'static [Option<Type>], Type)> {
    use Type::{Bool, Int, Str};
    Some(match name {
        "ct_type" => (&[None], Str),
        "ct_len" | "ct_bytes" => (&[Some(Str)], Int),
        "ct_min" | "ct_max" => (&[Some(Int), Some(Int)], Int),
        "ct_field_count" => (&[Some(Str)], Int),
        "ct_field_name" => (&[Some(Str), Some(Int)], Str),
        "ct_field_type" => (&[Some(Str), Some(Str)], Str),
        "ct_has_field" => (&[Some(Str), Some(Str)], Bool),
        _ => return None,
    })
}

type Record = Vec<(String, String)>;
struct Context {
    constants: BTreeMap<String, Value>,
    records: BTreeMap<String, Option<Record>>,
}
impl Context {
    fn new(input: &str, tokens: &[Lexeme]) -> Self {
        let mut records = BTreeMap::new();
        if input.contains("ct_field") || input.contains("ct_has_field") {
            let mut stack = Vec::new();
            let mut i = 0;
            while let Some(token) = tokens.get(i) {
                // Use actual source token ranges, not the recovery-oriented
                // editor's potentially approximate declaration spans.
                if stack.is_empty()
                    && token.0.value == "struct"
                    && input.get(token.1.clone()) == Some("struct")
                {
                    if let (Some(name), Ok(end)) = (
                        tokens.get(i + 1),
                        crate::config::item_end(tokens, i, token.1.clone()),
                    ) {
                        let name = name.0.value.clone();
                        let range = token.1.start..tokens[end - 1].1.end;
                        if records.len() < 128 || records.contains_key(&name) {
                            let fields = input
                                .get(range)
                                .filter(|source| source.len() <= MAX_BYTES * 4)
                                .and_then(|source| {
                                    let p = crate::program::parse_program(source);
                                    if !p.errors.is_empty() {
                                        return None;
                                    }
                                    match p.items.as_slice() {
                                        [crate::program::Item::Struct {
                                            name: actual,
                                            generics: None,
                                            fields,
                                            ..
                                        }] if actual == &name && fields.len() <= 256 => {
                                            let mut seen = std::collections::BTreeSet::new();
                                            fields
                                                .iter()
                                                .map(|field| {
                                                    if !seen.insert(&field.name) {
                                                        return None;
                                                    }
                                                    Some((
                                                        field.name.clone(),
                                                        type_spelling(field.ty.as_ref()?)?,
                                                    ))
                                                })
                                                .collect::<Option<Record>>()
                                        }
                                        _ => None,
                                    }
                                });
                            match records.entry(name) {
                                std::collections::btree_map::Entry::Vacant(v) => {
                                    v.insert(fields);
                                }
                                std::collections::btree_map::Entry::Occupied(mut o) => {
                                    o.insert(None);
                                }
                            }
                        }
                        i = end;
                        continue;
                    }
                }
                if let Some(close) = opener(token) {
                    stack.push(close);
                }
                if let Some(close) = closer(token) {
                    if stack.last() == Some(&close) {
                        stack.pop();
                    }
                }
                i += 1;
            }
        }
        Self {
            constants: BTreeMap::new(),
            records,
        }
    }
    fn record(&self, name: &str, span: Span) -> Result<&Record, ComptimeError> {
        self.records
            .get(name)
            .and_then(Option::as_ref)
            .ok_or_else(|| {
                ComptimeError::new(
                    span,
                    format!("unknown, ambiguous or unsupported file-local record {name:?}"),
                )
            })
    }
    fn call(&self, name: &str, args: Vec<Value>, span: Span) -> Result<Value, ComptimeError> {
        let bad = || ComptimeError::new(span, "invalid compile-time intrinsic call");
        use Value::{Bool, Int, Str};
        Ok(match (name, args.as_slice()) {
            ("ct_type", [value]) => Str(match value.ty() {
                Type::Int => "int",
                Type::Bool => "bool",
                Type::Str => "str",
            }
            .to_owned()),
            ("ct_len", [Str(text)]) => Int(text.chars().count() as i64),
            ("ct_bytes", [Str(text)]) => Int(text.len() as i64),
            ("ct_min", [Int(a), Int(b)]) => Int(*a.min(b)),
            ("ct_max", [Int(a), Int(b)]) => Int(*a.max(b)),
            ("ct_field_count", [Str(record)]) => Int(self.record(record, span)?.len() as i64),
            ("ct_field_name", [Str(record), Int(index)]) => {
                let field = usize::try_from(*index).ok().and_then(|index| {
                    self.records
                        .get(record)
                        .and_then(Option::as_ref)
                        .and_then(|f| f.get(index))
                });
                // Distinguish unknown record from an invalid index.
                self.record(record, span)?;
                Str(field
                    .ok_or_else(|| {
                        ComptimeError::new(span, "compile-time field index out of bounds")
                    })?
                    .0
                    .clone())
            }
            ("ct_has_field", [Str(record), Str(field)]) => Bool(
                self.record(record, span)?
                    .iter()
                    .any(|(key, _)| key == field),
            ),
            ("ct_field_type", [Str(record), Str(field)]) => Str(self
                .record(record, span)?
                .iter()
                .find(|(key, _)| key == field)
                .ok_or_else(|| {
                    ComptimeError::new(
                        span,
                        format!("unknown field {field:?} in record {record:?}"),
                    )
                })?
                .1
                .clone()),
            _ => return Err(bad()),
        })
    }
}
fn type_spelling(ty: &crate::expr::Type) -> Option<String> {
    render_type(ty, 0)
}
fn render_type(ty: &crate::expr::Type, depth: usize) -> Option<String> {
    if depth >= MAX_DEPTH {
        return None;
    }
    use crate::expr::Type::*;
    let rendered = match ty {
        Int => "int".to_owned(),
        Bool => "bool".to_owned(),
        Str => "str".to_owned(),
        Float => "f64".to_owned(),
        Float32 => "f32".to_owned(),
        Unit => "()".to_owned(),
        Vec(inner) => format!("Vec<{}>", render_type(inner, depth + 1)?),
        Option(inner) => format!("Option<{}>", render_type(inner, depth + 1)?),
        Named(name, args) => {
            if args.is_empty() {
                name.clone()
            } else {
                format!(
                    "{}<{}>",
                    name,
                    args.iter()
                        .map(|ty| render_type(ty, depth + 1))
                        .collect::<std::option::Option<std::vec::Vec<_>>>()?
                        .join(", ")
                )
            }
        }
        Fn(args, result) => format!(
            "fn({})->{}",
            args.iter()
                .map(|ty| render_type(ty, depth + 1))
                .collect::<std::option::Option<std::vec::Vec<_>>>()?
                .join(", "),
            render_type(result, depth + 1)?
        ),
        Unknown => return None,
    };
    (rendered.len() <= MAX_BYTES).then_some(rendered)
}

fn infer(e: &Expr, depth: usize, context: &Context) -> Result<Type, ComptimeError> {
    if depth >= MAX_DEPTH {
        return Err(ComptimeError::new(
            e.span,
            "compile-time expression is nested too deeply",
        ));
    }
    let child = |expr: &Expr| infer(expr, depth + 1, context);
    let mismatch = || ComptimeError::new(e.span, "incompatible operand types in comptime");
    match &e.kind {
        ExprKind::Literal(Literal::Int(_)) => Ok(Type::Int),
        ExprKind::Literal(Literal::Bool(_)) => Ok(Type::Bool),
        ExprKind::Literal(Literal::Str(s))
            if s.parts.iter().all(|p| matches!(p, StrPart::Lit(_))) =>
        {
            Ok(Type::Str)
        }
        ExprKind::Ident(name) if constant_name(name) => {
            context.constants.get(name).map(Value::ty).ok_or_else(|| {
                let mut message = format!("unknown compile-time constant {name}");
                if let Some(hint) = crate::builtin_imports::suggest(
                    name,
                    context.constants.keys().map(String::as_str),
                ) {
                    message.push_str(&format!("; did you mean {hint}?"));
                }
                ComptimeError::new(e.span, message)
            })
        }
        ExprKind::Unary { op, expr } => match (op, child(expr)?) {
            (UnOp::Neg, Type::Int) => Ok(Type::Int),
            (UnOp::Not, Type::Bool) => Ok(Type::Bool),
            _ => Err(mismatch()),
        },
        ExprKind::Binary { op, lhs, rhs } => {
            let (a, b) = (child(lhs)?, child(rhs)?);
            if a != b {
                return Err(mismatch());
            }
            match (op, a) {
                (BinOp::Eq | BinOp::Ne, _) => Ok(Type::Bool),
                (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, Type::Int | Type::Str)
                | (BinOp::And | BinOp::Or, Type::Bool) => Ok(Type::Bool),
                (BinOp::Add, Type::Str) => Ok(Type::Str),
                (
                    BinOp::Add
                    | BinOp::Sub
                    | BinOp::Mul
                    | BinOp::Div
                    | BinOp::Rem
                    | BinOp::BitAnd
                    | BinOp::BitOr
                    | BinOp::BitXor
                    | BinOp::Shl
                    | BinOp::Shr,
                    Type::Int,
                ) => Ok(Type::Int),
                _ => Err(mismatch()),
            }
        }
        ExprKind::If {
            cond,
            then,
            els: Some(els),
        }
        | ExprKind::Ternary { cond, then, els } => {
            if child(cond)? != Type::Bool {
                return Err(mismatch());
            }
            let (a, b) = (child(then)?, child(els)?);
            if a == b {
                Ok(a)
            } else {
                Err(mismatch())
            }
        }
        ExprKind::Block(block) if block.stmts.is_empty() => {
            child(block.tail.as_deref().ok_or_else(mismatch)?)
        }
        ExprKind::Call {
            callee,
            args,
            turbofish: None,
        } => {
            let ExprKind::Ident(name) = &callee.kind else {
                return Err(ComptimeError::new(
                    e.span,
                    "only pure scalar expressions are allowed in comptime",
                ));
            };
            if name == "comptime" && args.len() == 1 {
                return child(&args[0]);
            }
            let Some((expected, result)) = intrinsic(name) else {
                return Err(ComptimeError::new(
                    e.span,
                    "only pure scalar expressions are allowed in comptime",
                ));
            };
            if args.len() != expected.len() {
                return Err(mismatch());
            }
            for (argument, ty) in args.iter().zip(expected) {
                let actual = child(argument)?;
                if ty.is_some_and(|ty| ty != actual) {
                    return Err(mismatch());
                }
            }
            Ok(result)
        }
        _ => Err(ComptimeError::new(
            e.span,
            "only pure scalar expressions are allowed in comptime",
        )),
    }
}

fn eval(e: &Expr, context: &Context) -> Result<Value, ComptimeError> {
    let invalid = || ComptimeError::new(e.span, "invalid compile-time expression");
    let overflow = || ComptimeError::new(e.span, "integer overflow in comptime");
    match &e.kind {
        ExprKind::Literal(Literal::Int(n)) => Ok(Value::Int(*n)),
        ExprKind::Literal(Literal::Bool(b)) => Ok(Value::Bool(*b)),
        ExprKind::Literal(Literal::Str(s)) => {
            let mut text = String::new();
            for part in &s.parts {
                match part {
                    StrPart::Lit(chunk) => text.push_str(chunk),
                    StrPart::Expr(_) => return Err(invalid()),
                }
            }
            Ok(Value::Str(text))
        }
        ExprKind::Ident(name) => context.constants.get(name).cloned().ok_or_else(invalid),
        ExprKind::Unary { op, expr } => match (op, eval(expr, context)?) {
            (UnOp::Neg, Value::Int(n)) => n.checked_neg().map(Value::Int).ok_or_else(overflow),
            (UnOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
            _ => Err(invalid()),
        },
        ExprKind::Binary {
            op: BinOp::And,
            lhs,
            rhs,
        } => Ok(Value::Bool(
            eval(lhs, context)?.bool(lhs.span)? && eval(rhs, context)?.bool(rhs.span)?,
        )),
        ExprKind::Binary {
            op: BinOp::Or,
            lhs,
            rhs,
        } => Ok(Value::Bool(
            eval(lhs, context)?.bool(lhs.span)? || eval(rhs, context)?.bool(rhs.span)?,
        )),
        ExprKind::Binary { op, lhs, rhs } => match (eval(lhs, context)?, eval(rhs, context)?) {
            (Value::Int(a), Value::Int(b)) => match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                BinOp::Div | BinOp::Rem if b == 0 => {
                    return Err(ComptimeError::new(rhs.span, "division by zero in comptime"));
                }
                BinOp::Div => a.checked_div(b),
                BinOp::Rem => a.checked_rem(b),
                BinOp::BitAnd => Some(a & b),
                BinOp::BitOr => Some(a | b),
                BinOp::BitXor => Some(a ^ b),
                BinOp::Shl => shift(b).map(|by| a << by),
                BinOp::Shr => shift(b).map(|by| a >> by),
                _ => return comparison(*op, a, b).map(Value::Bool).ok_or_else(invalid),
            }
            .map(Value::Int)
            .ok_or_else(overflow),
            (Value::Str(mut a), Value::Str(b)) if *op == BinOp::Add => {
                if a.len() + b.len() > MAX_BYTES {
                    return Err(ComptimeError::new(
                        e.span,
                        "compile-time string is too large",
                    ));
                }
                a.push_str(&b);
                Ok(Value::Str(a))
            }
            (Value::Str(a), Value::Str(b)) => {
                comparison(*op, a, b).map(Value::Bool).ok_or_else(invalid)
            }
            (Value::Bool(a), Value::Bool(b)) => {
                comparison(*op, a, b).map(Value::Bool).ok_or_else(invalid)
            }
            _ => Err(invalid()),
        },
        ExprKind::If {
            cond,
            then,
            els: Some(els),
        }
        | ExprKind::Ternary { cond, then, els } => eval(
            if eval(cond, context)?.bool(cond.span)? {
                then
            } else {
                els
            },
            context,
        ),
        ExprKind::Block(block) => eval(block.tail.as_deref().ok_or_else(invalid)?, context),
        ExprKind::Call { callee, args, .. } => {
            let ExprKind::Ident(name) = &callee.kind else {
                return Err(invalid());
            };
            if name == "comptime" {
                return eval(&args[0], context);
            }
            let values = args
                .iter()
                .map(|a| eval(a, context))
                .collect::<Result<Vec<_>, _>>()?;
            context.call(name, values, e.span)
        }
        _ => Err(invalid()),
    }
}

fn comparison<T: Ord>(op: BinOp, a: T, b: T) -> Option<bool> {
    Some(match op {
        BinOp::Eq => a == b,
        BinOp::Ne => a != b,
        BinOp::Lt => a < b,
        BinOp::Le => a <= b,
        BinOp::Gt => a > b,
        BinOp::Ge => a >= b,
        _ => return None,
    })
}

// Keep the parens at the original boundaries. A physical newline must stay
// inside them so it cannot become an implicit statement terminator if the
// caller has a following operator, e.g. `return comptime(...\n) + 1`.
fn write_replacement(out: &mut String, original: &str, literal: &str) {
    let middle = &original[1..original.len() - 1];
    let lines = middle.split_inclusive(['\r', '\n']);
    let fits = lines
        .clone()
        .any(|line| line.trim_end_matches(['\r', '\n']).len() >= literal.len());
    out.push('(');
    if !fits {
        out.push_str(literal);
    }
    let mut wrote_value = !fits;
    for line in lines {
        let width = line.trim_end_matches(['\r', '\n']).len();
        let mut padding = width;
        if !wrote_value && literal.len() <= width {
            out.push_str(literal);
            padding -= literal.len();
            wrote_value = true;
        }
        out.extend(std::iter::repeat_n(' ', padding));
        out.push_str(&line[width..]);
    }
    out.push(')');
}
