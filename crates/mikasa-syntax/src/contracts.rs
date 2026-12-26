use crate::{
    ast::Span,
    expr::{self, Expr, ExprKind, Literal, UnOp},
    tokenizer::{
        kind::TokenKind,
        tokenizer::Tokenizer,
        tokens::{Data, Token},
    },
};
use std::collections::{BTreeMap, BTreeSet, HashSet};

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

/// The addressable places in an entry snapshot. Field places are separate
/// from ordinary parameter values: they copy a scalar, not an aggregate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContractPlace<'a> {
    Parameter(&'a str),
    Field { parameter: &'a str, field: &'a str },
}

fn plain_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|ch| ch == '_' || ch.is_ascii_alphabetic())
        && chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
        && name != "_"
}

/// Only an ordinary one-level named field. Getter calls, optional access,
/// paths and projections such as `a.b.c` never match.
pub fn direct_field(expr: &Expr) -> Option<(&str, &str)> {
    if let ExprKind::Member {
        base,
        field,
        optional: false,
    } = &expr.kind
    {
        if let ExprKind::Ident(name) = &base.kind {
            if plain_identifier(name) && plain_identifier(field) {
                return Some((name, field));
            }
        }
    }
    None
}

pub fn old_place(expr: &Expr) -> Option<ContractPlace<'_>> {
    if let ExprKind::Call {
        callee,
        args,
        turbofish: None,
    } = &expr.kind
    {
        if matches!(&callee.kind, ExprKind::Ident(name) if name == "old") {
            if let [arg] = args.as_slice() {
                if let ExprKind::Ident(name) = &arg.kind {
                    return Some(ContractPlace::Parameter(name));
                }
                if let Some((parameter, field)) = direct_field(arg) {
                    return Some(ContractPlace::Field { parameter, field });
                }
            }
        }
    }
    None
}

/// `name.len()`: how many items a vector parameter, or `result`, holds. Reading a length runs
/// no user code, so it is the one method call a contract may make.
pub fn measured(expr: &Expr) -> Option<&str> {
    let ExprKind::Call {
        callee,
        args,
        turbofish: None,
    } = &expr.kind
    else {
        return None;
    };
    match direct_field(callee) {
        Some((name, "len")) if args.is_empty() => Some(name),
        _ => None,
    }
}

/// The vector parameters whose length the clauses read. It is taken on entry, like every
/// parameter value in a contract; `result` is not among them.
pub fn measured_parameters(clauses: &[Clause]) -> BTreeSet<&str> {
    fn scan<'a>(expr: &'a Expr, out: &mut BTreeSet<&'a str>) {
        if let Some(name) = measured(expr) {
            if name != "result" {
                out.insert(name);
            }
            return;
        }
        match &expr.kind {
            ExprKind::Unary { expr, .. } => scan(expr, out),
            ExprKind::Binary { lhs, rhs, .. } => {
                scan(lhs, out);
                scan(rhs, out);
            }
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    for clause in clauses {
        scan(&clause.expr, &mut out);
    }
    out
}

pub fn old_argument(expr: &Expr) -> Option<&str> {
    match old_place(expr) {
        Some(ContractPlace::Parameter(name)) => Some(name),
        _ => None,
    }
}

/// The spelling is deliberately narrower than Rust's reference grammar. In
/// particular aliases, qualified types, lifetime annotations, nested refs
/// and generic receivers are not silently coerced into this feature.
pub fn mutable_struct_name(ty: &str) -> Option<&str> {
    let name = ty.trim().strip_prefix("&mut ")?.trim();
    plain_identifier(name).then_some(name)
}

pub type FieldRoots = BTreeMap<String, String>;

/// AST-side counterpart of the Rust token parser's exact parameter form.
pub fn field_roots_for_params(params: &[crate::program::Param]) -> FieldRoots {
    params
        .iter()
        .filter_map(|param| {
            let Some(expr::Type::Named(ty, arguments)) = &param.ty else {
                return None;
            };
            if !arguments.is_empty() {
                return None;
            }
            Some((param.name.clone(), mutable_struct_name(ty)?.to_owned()))
        })
        .collect()
}

/// We only agree to project fields declared in an ordinary, non-generic
/// top-level struct in this source unit. Retain exactly the scalar spellings
/// that the Rust emitter's Copy guard and Astra's scalar model share.
#[derive(Default)]
pub struct FieldSchemas {
    fields: BTreeMap<String, BTreeSet<String>>,
    invariant_structs: BTreeSet<String>,
}

impl FieldSchemas {
    pub fn scan(tokens: &[Token]) -> Self {
        if !tokens.iter().any(|t| t.value == "ensures") {
            return Self::default();
        }
        let mut schemas = BTreeMap::new();
        let mut invariant_structs = BTreeSet::new();
        let mut depth = 0usize;
        for (at, tok) in tokens.iter().enumerate() {
            match tok.kind {
                TokenKind::BraceStart => depth += 1,
                TokenKind::BraceEnd => depth = depth.saturating_sub(1),
                TokenKind::Struct if depth == 0 => {
                    let name = skip_trivia(tokens, at + 1);
                    let Some(name) = tokens.get(name).filter(|t| plain_identifier(&t.value)) else {
                        continue;
                    };
                    // Name is always the first nontrivia token after struct.
                    let name_at = skip_trivia(tokens, at + 1);
                    let open = skip_trivia(tokens, name_at + 1);
                    if !tokens
                        .get(open)
                        .is_some_and(|t| t.kind == TokenKind::BraceStart)
                    {
                        continue;
                    }
                    let mut fields = BTreeSet::new();
                    let mut member = open + 1;
                    let mut nested = 0usize;
                    for (end, part) in tokens.iter().enumerate().skip(open + 1) {
                        // An invariant-bearing declaration may be represented
                        // by a wrapper, not a directly destructurable struct.
                        // A field simply named `invariant:` stays ordinary.
                        if nested == 0
                            && part.value == "invariant"
                            && tokens
                                .get(skip_trivia(tokens, end + 1))
                                .is_some_and(|next| next.kind == TokenKind::BraceStart)
                        {
                            invariant_structs.insert(name.value.clone());
                        }
                        let close = part.kind == TokenKind::BraceEnd && nested == 0;
                        let separator = nested == 0
                            && (close
                                || matches!(
                                    part.kind,
                                    TokenKind::Comma | TokenKind::Newline | TokenKind::Semicolon
                                ));
                        if separator {
                            let fragment = tokens[member..end]
                                .iter()
                                .filter(|t| {
                                    !matches!(
                                        t.kind,
                                        TokenKind::Whitespace
                                            | TokenKind::Comment
                                            | TokenKind::DocComment
                                    )
                                })
                                .collect::<Vec<_>>();
                            let fragment = if fragment.first().is_some_and(|t| t.value == "pub") {
                                &fragment[1..]
                            } else {
                                &fragment[..]
                            };
                            if let [field, colon, ty] = fragment {
                                if plain_identifier(&field.value)
                                    && colon.value == ":"
                                    && matches!(
                                        crate::lexicon::convert_type(&ty.value).as_str(),
                                        "i64" | "f64" | "bool"
                                    )
                                {
                                    fields.insert(field.value.clone());
                                }
                            }
                            if close {
                                // A duplicate declaration is not a source of
                                // trustworthy field shape either.
                                schemas
                                    .entry(name.value.clone())
                                    .and_modify(|entry: &mut BTreeSet<String>| entry.clear())
                                    .or_insert(fields);
                                break;
                            }
                            member = end + 1;
                        }
                        match part.value.as_str() {
                            "<" | "(" | "[" | "{" => nested += 1,
                            ">" | ")" | "]" | "}" => nested = nested.saturating_sub(1),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        Self {
            fields: schemas,
            invariant_structs,
        }
    }

    pub fn contains(&self, structure: &str, field: &str) -> bool {
        self.fields
            .get(structure)
            .is_some_and(|fields| fields.contains(field))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct FieldUse {
    pub snapshot: bool,
    pub current: bool,
}

/// The bounded contract subset only composes unary/binary expressions, old,
/// scalar names and direct fields. Do not descend into unsupported code.
pub fn field_uses(clauses: &[Clause]) -> BTreeMap<(&str, &str), FieldUse> {
    fn scan<'a>(expr: &'a Expr, out: &mut BTreeMap<(&'a str, &'a str), FieldUse>) {
        if let Some(ContractPlace::Field { parameter, field }) = old_place(expr) {
            out.entry((parameter, field)).or_default().snapshot = true;
        } else if let Some(place) = direct_field(expr) {
            out.entry(place).or_default().current = true;
        } else {
            match &expr.kind {
                ExprKind::Unary { expr, .. } => scan(expr, out),
                ExprKind::Binary { lhs, rhs, .. } => {
                    scan(lhs, out);
                    scan(rhs, out);
                }
                _ => {}
            }
        }
    }
    let mut uses = BTreeMap::new();
    for clause in clauses {
        scan(&clause.expr, &mut uses);
    }
    uses
}

fn validate_expr(
    expr: &Expr,
    params: &HashSet<&str>,
    ghosts: &HashSet<String>,
    post: bool,
    roots: &FieldRoots,
    schemas: &FieldSchemas,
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
        ExprKind::Unary { op: UnOp::Neg | UnOp::Not, expr } => {
            validate_expr(expr, params, ghosts, post, roots, schemas)
        }
        ExprKind::Binary { lhs, rhs, .. } => {
            validate_expr(lhs, params, ghosts, post, roots, schemas)?;
            validate_expr(rhs, params, ghosts, post, roots, schemas)
        }
        ExprKind::Member { .. } => {
            let (parameter, field) = direct_field(expr)
                .ok_or_else(|| bad("contract fields must be direct named fields (parameter.field)"))?;
            validate_field(parameter, field, post, roots, schemas).map_err(bad)
        }
        ExprKind::Call { .. }
            if measured(expr)
                .is_some_and(|name| params.contains(name) || (post && name == "result")) =>
        {
            Ok(())
        }
        ExprKind::Call { .. } => match old_place(expr) {
            Some(ContractPlace::Parameter(name)) if post && params.contains(name) => Ok(()),
            Some(ContractPlace::Field { parameter, field }) => {
                validate_field(parameter, field, post, roots, schemas).map_err(bad)
            }
            _ => Err(bad(
                "calls are not allowed in contracts; use vector.len(), or old(parameter) and old(parameter.field) only in ensures",
            )),
        },
        _ => Err(bad(
            "contract expressions may only use scalar values, names, and pure scalar operators",
        )),
    }
}

fn validate_field(
    parameter: &str,
    field: &str,
    post: bool,
    roots: &FieldRoots,
    schemas: &FieldSchemas,
) -> Result<(), &'static str> {
    if !post {
        return Err("field observations are only allowed in ensures");
    }
    let root = roots
        .get(parameter)
        .ok_or("contract field needs a plain `parameter: &mut Struct`")?;
    if schemas.invariant_structs.contains(root) {
        return Err("field contracts on invariant-bearing structures are not supported");
    }
    if !schemas.contains(root, field) {
        return Err("contract field must be a declared int, float or bool field of a nongeneric struct in this source file");
    }
    Ok(())
}

/// Read one or more contextual clauses, beginning after a function signature.
/// The cursor in the success result points at the mandatory function body.
pub fn read_header(
    tokens: &[Token],
    start: usize,
    params: &[String],
) -> Result<Option<(Vec<Clause>, usize)>, ContractError> {
    read_header_with_fields(
        tokens,
        start,
        params,
        &FieldRoots::new(),
        &FieldSchemas::default(),
    )
}

/// Read contracts with plain, typed mutable fields enabled.
pub fn read_header_with_fields(
    tokens: &[Token],
    start: usize,
    params: &[String],
    roots: &FieldRoots,
    schemas: &FieldSchemas,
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
                if equal >= end || tokens.get(equal).is_none_or(|t| t.value != "=") {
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
        validate_expr(
            &expr,
            &names,
            &ghosts,
            kind == ClauseKind::Ensures,
            roots,
            schemas,
        )?;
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
    let field_roots: BTreeSet<_> = field_uses(clauses)
        .into_keys()
        .map(|(root, _)| root)
        .collect();
    if !field_roots.is_empty() {
        for (at, token) in tokens.iter().enumerate() {
            if field_roots.contains(token.value.as_str())
                && tokens.get(skip_trivia(tokens, at + 1)).is_some_and(|next| {
                    matches!(
                        next.value.as_str(),
                        "=" | ":" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^="
                    )
                })
            {
                return Err(err(
                    Some(token),
                    "a field contract's parameter cannot be rebound; mutate its fields instead",
                ));
            }
        }
    }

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
