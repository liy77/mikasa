//! Bounded, pure evaluation of `comptime(expression)`.
//!
//! The selected source is lowered before backends see it. Nothing in this
//! stage invokes user/library code, accesses the filesystem or runs a VM.
//! Grammar and operator precedence come from the ordinary expression parser.
#![forbid(unsafe_code)]

use crate::{
    ast::Span,
    config::{closer, opener, Lexeme},
    expr::{parse_complete_expr, BinOp, Expr, ExprKind, Literal, StrPart, UnOp},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{borrow::Cow, fmt, ops::Range};

const MAX_BYTES: usize = 4096;
const MAX_TOKENS: usize = 128;
const MAX_DEPTH: usize = 32;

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
    if !input.contains("comptime") {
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
                && (t.kind != TokenKind::Newline || input[r.clone()].starts_with(';'))
        })
        .collect();
    let mut output = String::new();
    let mut written = 0;
    let mut i = 0;
    while let Some(t) = tokens.get(i) {
        if t.0.value != "comptime"
            || input.get(t.1.clone()) != Some("comptime")
            || tokens.get(i + 1).and_then(opener) != Some(')')
            || is_non_expression_name(&tokens, i)
        {
            i += 1;
            continue;
        }

        let (last, value) = evaluate_form(input, &tokens, i)?;
        let range = t.1.start..tokens[last].1.end;
        if written == 0 {
            output.reserve(input.len());
        }
        output.push_str(&input[written..range.start]);
        write_replacement(&mut output, &input[range.clone()], &value.source_literal());
        written = range.end;
        i = last + 1;
    }
    if written == 0 {
        return Ok(Cow::Borrowed(input));
    }
    output.push_str(&input[written..]);
    Ok(Cow::Owned(output))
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

fn evaluate_form(
    input: &str,
    tokens: &[Lexeme],
    first: usize,
) -> Result<(usize, Value), ComptimeError> {
    let marker = &tokens[first].1;
    let mut stack = vec![')'];
    let mut expr_tokens: Vec<crate::tokenizer::tokens::Token> = Vec::new();
    for (i, entry) in tokens.iter().enumerate().skip(first + 2) {
        let (token, range) = entry;
        if range.end.saturating_sub(marker.start) > MAX_BYTES || expr_tokens.len() >= MAX_TOKENS {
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
                let expr = parse_complete_expr(&expr_tokens)
                    .map_err(|e| ComptimeError::new(e.span, e.message))?;
                infer(&expr, 0)?;
                return Ok((i, eval(&expr)?));
            }
        }
        let raw = input.get(range.clone()).unwrap_or_default();
        // The regular parser coalesces single-char logical tokens. Here a
        // spaced operator pair is never allowed to become a different op.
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

fn allowed_token(kind: TokenKind, raw: &str, value: &str) -> bool {
    match kind {
        TokenKind::String => raw == value && valid_string(raw),
        TokenKind::Number => raw == value && raw.bytes().all(|b| b.is_ascii_digit()),
        _ if raw.trim_end_matches(' ') != value => false,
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

enum Value {
    Int(i64),
    Bool(bool),
    Str(String),
}

impl Value {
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

fn infer(e: &Expr, depth: usize) -> Result<Type, ComptimeError> {
    if depth >= MAX_DEPTH {
        return Err(ComptimeError::new(
            e.span,
            "compile-time expression is nested too deeply",
        ));
    }
    let child = |expr: &Expr| infer(expr, depth + 1);
    let mismatch = || ComptimeError::new(e.span, "incompatible operand types in comptime");
    match &e.kind {
        ExprKind::Literal(Literal::Int(_)) => Ok(Type::Int),
        ExprKind::Literal(Literal::Bool(_)) => Ok(Type::Bool),
        ExprKind::Literal(Literal::Str(s))
            if s.parts.iter().all(|p| matches!(p, StrPart::Lit(_))) =>
        {
            Ok(Type::Str)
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
                    | BinOp::BitXor,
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
        } if matches!(&callee.kind, ExprKind::Ident(n) if n == "comptime") && args.len() == 1 => {
            child(&args[0])
        }
        _ => Err(ComptimeError::new(
            e.span,
            "only pure scalar expressions are allowed in comptime",
        )),
    }
}

fn eval(e: &Expr) -> Result<Value, ComptimeError> {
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
        ExprKind::Unary { op, expr } => match (op, eval(expr)?) {
            (UnOp::Neg, Value::Int(n)) => n.checked_neg().map(Value::Int).ok_or_else(overflow),
            (UnOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
            _ => Err(invalid()),
        },
        ExprKind::Binary {
            op: BinOp::And,
            lhs,
            rhs,
        } => Ok(Value::Bool(
            eval(lhs)?.bool(lhs.span)? && eval(rhs)?.bool(rhs.span)?,
        )),
        ExprKind::Binary {
            op: BinOp::Or,
            lhs,
            rhs,
        } => Ok(Value::Bool(
            eval(lhs)?.bool(lhs.span)? || eval(rhs)?.bool(rhs.span)?,
        )),
        ExprKind::Binary { op, lhs, rhs } => match (eval(lhs)?, eval(rhs)?) {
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
        | ExprKind::Ternary { cond, then, els } => eval(if eval(cond)?.bool(cond.span)? {
            then
        } else {
            els
        }),
        ExprKind::Block(block) => eval(block.tail.as_deref().ok_or_else(invalid)?),
        ExprKind::Call { args, .. } if args.len() == 1 => eval(&args[0]),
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
