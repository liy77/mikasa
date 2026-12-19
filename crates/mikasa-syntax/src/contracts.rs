use crate::{
    ast::Span,
    expr::{self, Expr, ExprKind, Literal, UnOp},
    tokenizer::{
        kind::TokenKind,
        tokenizer::Tokenizer,
        tokens::{Data, Token},
    },
};
use std::collections::HashSet;

/// A runtime contract clause shared by the Rust backend and the Astra VM.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Clause {
    pub kind: ClauseKind,
    pub expr: Expr,
    pub span: Span,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum ClauseKind {
    Requires,
    Ensures,
    Ghost(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractError {
    pub span: Span,
    pub message: String,
}

fn span(token: Option<&Token>) -> Span {
    token
        .and_then(|t| t.location_data.as_ref())
        .map(|loc| Span::new(loc.range.0 as u32, loc.range.1 as u32))
        .unwrap_or_default()
}

fn err(token: Option<&Token>, message: &str) -> ContractError {
    ContractError {
        span: span(token),
        message: message.into(),
    }
}

fn is_name(token: &Token) -> bool {
    matches!(
        token.kind,
        TokenKind::Identifier | TokenKind::Param | TokenKind::ParamType
    ) && token.value != "_"
}

fn skip_trivia(tokens: &[Token], mut at: usize) -> usize {
    while tokens.get(at).is_some_and(|token| {
        matches!(
            token.kind,
            TokenKind::Whitespace | TokenKind::Comment | TokenKind::Newline
        )
    }) {
        at += 1;
    }
    at
}

pub fn is_clause_name(name: &str) -> bool {
    matches!(name, "requires" | "ensures" | "ghost")
}

/// Return the first token after an arrow return type. A contextual clause
/// spelling is still a type identifier in the first type position or in a
/// path, reference, tuple, or generic argument.
pub fn arrow_type_end(tokens: &[Token], start: usize) -> usize {
    let mut at = start;
    let mut depth = 0usize;
    let mut needs_atom = true;
    while let Some(token) = tokens.get(at) {
        if matches!(
            token.kind,
            TokenKind::Whitespace | TokenKind::Comment | TokenKind::Newline
        ) {
            at += 1;
            continue;
        }
        let text = token.value.as_str();
        if matches!(token.kind, TokenKind::Eof)
            || (depth == 0
                && (matches!(text, "{" | "=" | "=>" | ";")
                    || (!needs_atom && is_clause_name(text))))
        {
            break;
        }
        match text {
            "(" | "<" | "[" => {
                depth += 1;
                needs_atom = true;
            }
            ")" | ">" | "]" => {
                depth = depth.saturating_sub(1);
                needs_atom = false;
            }
            "::" | ":" | "&" | "&&" | "*" | "mut" | "const" => needs_atom = true,
            _ => needs_atom = false,
        }
        at += 1;
    }
    at
}

pub fn old_argument(expr: &Expr) -> Option<&str> {
    if let ExprKind::Call {
        callee,
        args,
        turbofish: None,
    } = &expr.kind
    {
        if matches!(&callee.kind, ExprKind::Ident(name) if name == "old") {
            if let [Expr {
                kind: ExprKind::Ident(name),
                ..
            }] = args.as_slice()
            {
                return Some(name);
            }
        }
    }
    None
}

fn validate_expr(
    expr: &Expr,
    params: &HashSet<&str>,
    ghosts: &HashSet<String>,
    post: bool,
) -> Result<(), ContractError> {
    let bad = |message: &str| ContractError {
        span: expr.span,
        message: message.into(),
    };
    match &expr.kind {
        ExprKind::Literal(Literal::Int(_) | Literal::Float(_) | Literal::Bool(_)) => Ok(()),
        ExprKind::Ident(name)
            if params.contains(name.as_str())
                || ghosts.contains(name)
                || (post && name == "result") =>
        {
            Ok(())
        }
        ExprKind::Ident(name) => Err(bad(&format!(
            "unknown or out-of-scope contract name `{name}`"
        ))),
        ExprKind::Unary {
            op: UnOp::Neg | UnOp::Not,
            expr,
        } => validate_expr(expr, params, ghosts, post),
        ExprKind::Binary { lhs, rhs, .. } => {
            validate_expr(lhs, params, ghosts, post)?;
            validate_expr(rhs, params, ghosts, post)
        }
        ExprKind::Call { .. }
            if old_argument(expr).is_some_and(|name| post && params.contains(name)) =>
        {
            Ok(())
        }
        ExprKind::Call { .. } => Err(bad(
            "calls are not allowed in contracts; use old(parameter) only in ensures",
        )),
        _ => Err(bad(
            "contract expressions may only use scalar values, names, and pure scalar operators",
        )),
    }
}

/// Read one or more contextual clauses, beginning after a function signature.
/// The cursor in the success result points at the mandatory function body.
pub fn read_header(
    tokens: &[Token],
    start: usize,
    params: &[String],
) -> Result<Option<(Vec<Clause>, usize)>, ContractError> {
    let mut at = skip_trivia(tokens, start);
    if !tokens
        .get(at)
        .is_some_and(|t| is_name(t) && is_clause_name(&t.value))
    {
        return Ok(None);
    }
    let names: HashSet<_> = params.iter().map(String::as_str).collect();
    if names.contains("result") || names.contains("old") {
        return Err(err(
            tokens.get(at),
            "`result` and `old` are reserved in contracted function signatures",
        ));
    }
    let mut clauses = Vec::new();
    let mut ghosts = HashSet::new();
    while let Some(token) = tokens
        .get(at)
        .filter(|t| is_name(t) && is_clause_name(&t.value))
    {
        let keyword = token.value.as_str();
        let open = skip_trivia(tokens, at + 1);
        let close = match tokens.get(open).map(|t| t.kind) {
            Some(TokenKind::ParametersStart | TokenKind::ParenthesesStart) => ')',
            Some(TokenKind::BraceStart) => '}',
            _ => {
                return Err(err(
                    tokens.get(open),
                    "a contract clause requires `{ ... }` or `( ... )`",
                ))
            }
        };
        let mut stack = vec![close];
        let mut end = open + 1;
        while let Some(t) = tokens.get(end) {
            let closing = match t.kind {
                TokenKind::ParametersStart | TokenKind::ParenthesesStart => Some(')'),
                TokenKind::BraceStart => Some('}'),
                TokenKind::BracketStart => Some(']'),
                TokenKind::ParametersEnd
                | TokenKind::ParenthesesEnd
                | TokenKind::BraceEnd
                | TokenKind::BracketEnd => {
                    if stack.pop() != t.value.chars().next() {
                        return Err(err(Some(t), "mismatched delimiter in contract clause"));
                    }
                    if stack.is_empty() {
                        break;
                    }
                    None
                }
                _ => None,
            };
            if let Some(c) = closing {
                stack.push(c);
            }
            end += 1;
        }
        if !stack.is_empty() {
            return Err(err(Some(token), "unclosed contract clause"));
        }

        let mut value_at = skip_trivia(tokens, open + 1);
        let kind = match keyword {
            "requires" => ClauseKind::Requires,
            "ensures" => ClauseKind::Ensures,
            "ghost" => {
                let Some(name) = tokens
                    .get(value_at)
                    .filter(|t| value_at < end && is_name(t))
                else {
                    return Err(err(
                        tokens.get(value_at),
                        "ghost expects an immutable binding: ghost { name = expression }",
                    ));
                };
                if names.contains(name.value.as_str())
                    || ghosts.contains(&name.value)
                    || matches!(name.value.as_str(), "result" | "old")
                {
                    return Err(err(
                        Some(name),
                        "ghost binding cannot shadow an existing contract name",
                    ));
                }
                let equal = skip_trivia(tokens, value_at + 1);
                if equal >= end || !tokens.get(equal).is_some_and(|t| t.value == "=") {
                    return Err(err(tokens.get(equal), "ghost expects `name = expression`"));
                }
                value_at = skip_trivia(tokens, equal + 1);
                ClauseKind::Ghost(name.value.clone())
            }
            _ => unreachable!(),
        };
        if value_at >= end {
            return Err(err(Some(token), "empty contract expression"));
        }
        // The general AST parser falls back to 0 for an out-of-range literal.
        // Contract predicates must reject that input rather than check a
        // different expression.
        for literal in &tokens[value_at..end] {
            if literal.kind != TokenKind::Number {
                continue;
            }
            let valid = if literal.value.contains(['.', 'e', 'E']) {
                literal.value.parse::<f64>().is_ok_and(f64::is_finite)
            } else {
                literal.value.parse::<i64>().is_ok()
            };
            if !valid {
                return Err(err(
                    Some(literal),
                    "numeric literal outside contract scalar range",
                ));
            }
        }
        let (block, errors) = expr::parse_stmts_tokens(&tokens[value_at..end]);
        if let Some(e) = errors.into_iter().next() {
            return Err(ContractError {
                span: e.span,
                message: format!("bad {keyword} expression: {}", e.message),
            });
        }
        let Some(expr) = block.tail.filter(|_| block.stmts.is_empty()) else {
            return Err(err(
                Some(token),
                "a clause must contain a single scalar expression",
            ));
        };
        validate_expr(&expr, &names, &ghosts, kind == ClauseKind::Ensures)?;
        if let ClauseKind::Ghost(name) = &kind {
            ghosts.insert(name.clone());
        }
        clauses.push(Clause {
            kind,
            expr: *expr,
            span: Span::merge(span(Some(token)), span(tokens.get(end))),
        });
        at = skip_trivia(tokens, end + 1);
    }
    if !matches!(tokens.get(at).map(|t| t.kind), Some(TokenKind::BraceStart)) {
        return Err(err(
            tokens.get(at),
            "contracted functions require a braced body",
        ));
    }
    if !clauses
        .iter()
        .any(|clause| matches!(clause.kind, ClauseKind::Requires | ClauseKind::Ensures))
    {
        return Err(err(
            tokens.get(start),
            "a ghost binding is only allowed in a function with a contract",
        ));
    }
    Ok(Some((clauses, at)))
}

/// Reject a runtime reference, including string interpolation, to a ghost name.
/// Ghosts must never become a runtime variable merely by using the same name.
pub fn check_body(tokens: &[Token], clauses: &[Clause]) -> Result<(), ContractError> {
    let names: HashSet<_> = clauses
        .iter()
        .filter_map(|clause| match &clause.kind {
            ClauseKind::Ghost(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    fn mentions(token: &Token, names: &HashSet<&str>) -> bool {
        (is_name(token) && names.contains(token.value.as_str()))
            || match &token.data {
                Data::Interpolation { args, .. } => args.iter().any(|arg| {
                    Tokenizer::new(arg.clone())
                        .tokenize()
                        .iter()
                        .any(|inner| mentions(inner, names))
                }),
                _ => false,
            }
    }
    if let Some(token) = tokens.iter().find(|token| mentions(token, &names)) {
        return Err(err(
            Some(token),
            "ghost names cannot be used in the executable function body",
        ));
    }
    Ok(())
}
