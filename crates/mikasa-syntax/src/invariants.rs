//! Contextual type predicates on sealed, named scalar structs.
use crate::{
    ast::Span,
    contracts::ContractError,
    expr::{self, BinOp, Expr, ExprKind, Literal, UnOp},
    tokenizer::{kind::TokenKind, tokens::Token},
};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Scalar {
    Int,
    Float,
    Bool,
}

impl Scalar {
    pub fn rust(self) -> &'static str {
        match self {
            Self::Int => "i64",
            Self::Float => "f64",
            Self::Bool => "bool",
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Spec {
    pub name: String,
    pub fields: Vec<(String, Scalar)>,
    pub predicates: Vec<Expr>,
    pub span: Span,
}

type Check<T> = Result<T, ContractError>;

fn fail<T>(span: Span, message: impl Into<String>) -> Check<T> {
    Err(ContractError {
        span,
        message: message.into(),
    })
}

fn trivia(t: &Token) -> bool {
    matches!(
        t.kind,
        TokenKind::Newline | TokenKind::Whitespace | TokenKind::Comment | TokenKind::DocComment
    )
}

fn next(tokens: &[Token], at: usize) -> usize {
    (at..tokens.len())
        .find(|i| !trivia(&tokens[*i]))
        .unwrap_or(tokens.len())
}

fn at(tokens: &[Token], i: usize, text: &str) -> bool {
    tokens.get(i).is_some_and(|t| {
        !matches!(t.kind, TokenKind::String | TokenKind::InterpolatedString) && t.value == text
    })
}

fn span(t: Option<&Token>) -> Span {
    t.and_then(|v| v.location_data.as_ref())
        .map(|v| Span::new(v.range.0 as u32, v.range.1 as u32))
        .unwrap_or_default()
}

fn identifier(s: &str) -> bool {
    let mut bytes = s.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !matches!(
            s,
            "old"
                | "result"
                | "self"
                | "Self"
                | "crate"
                | "super"
                | "type"
                | "match"
                | "mod"
                | "fn"
                | "pub"
                | "impl"
                | "trait"
                | "struct"
                | "mut"
                | "unsafe"
                | "as"
                | "move"
                | "in"
                | "use"
                | "extern"
                | "ref"
                | "static"
                | "const"
                | "return"
                | "loop"
                | "true"
                | "false"
                | "async"
                | "await"
                | "dyn"
                | "where"
                | "enum"
                | "let"
                | "for"
                | "while"
                | "if"
                | "else"
                | "break"
                | "continue"
                | "union"
        )
}

fn type_name(name: &str) -> bool {
    identifier(name)
        && !matches!(
            name,
            "Response"
                | "Reflected"
                | "object"
                | "String"
                | "Vec"
                | "Option"
                | "Result"
                | "Box"
                | "str"
                | "bool"
                | "int"
                | "float"
                | "i64"
                | "f64"
                | "std"
                | "reflect"
        )
}

pub fn close(tokens: &[Token], start: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, t) in tokens.iter().enumerate().skip(start) {
        match t.kind {
            TokenKind::BraceStart => depth += 1,
            TokenKind::BraceEnd => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Read an opt-in declaration. Ordinary structs stay in the legacy parser.
pub fn read_at(tokens: &[Token], start: usize) -> Check<Option<(Spec, usize)>> {
    let is_struct = at(tokens, start, "struct");
    if !is_struct && !at(tokens, start, "class") {
        return Ok(None);
    }
    let name_at = next(tokens, start + 1);
    let name = tokens.get(name_at).map_or("", |t| t.value.as_str());
    let after_name = next(tokens, name_at + 1);
    let open = (after_name..tokens.len()).find(|&i| {
        matches!(
            tokens[i].kind,
            TokenKind::BraceStart | TokenKind::Semicolon | TokenKind::Eof
        ) || (i == after_name
            && matches!(
                tokens[i].kind,
                TokenKind::ParametersStart | TokenKind::ParenthesesStart
            ))
    });
    let Some(open) = open.filter(|&i| tokens[i].kind == TokenKind::BraceStart) else {
        return Ok(None);
    };
    let end = close(tokens, open);
    let stop = end.unwrap_or(tokens.len());
    let mut cursor = open + 1;
    let mut clauses = Vec::new();
    while cursor < stop {
        if at(tokens, cursor, "invariant") {
            let delim = next(tokens, cursor + 1);
            let previous = tokens[..cursor].iter().rfind(|t| !trivia(t));
            if (at(tokens, delim, "{") || at(tokens, delim, "("))
                && previous.is_none_or(|t| t.value != ":")
            {
                if !at(tokens, delim, "{") {
                    return fail(
                        span(tokens.get(delim)),
                        "type invariant expects a braced predicate",
                    );
                }
                let Some(finish) = close(tokens, delim).filter(|&j| j < stop) else {
                    return fail(span(tokens.get(cursor)), "unclosed type invariant");
                };
                clauses.push((cursor, delim + 1, finish));
                cursor = finish + 1;
                continue;
            }
        }
        if tokens[cursor].kind == TokenKind::BraceStart {
            cursor = close(tokens, cursor).map_or(stop, |j| j + 1);
        } else {
            cursor += 1;
        }
    }
    if clauses.is_empty() {
        return Ok(None);
    }
    let where_at = span(tokens.get(start));
    let Some(end) = end else {
        return fail(where_at, "unclosed invariant struct");
    };
    if !is_struct || open != after_name || !type_name(name) {
        return fail(
            where_at,
            "type invariants need a plain, non-generic, non-reserved struct name",
        );
    }
    let prior = tokens[..start]
        .iter()
        .rev()
        .find(|t| !trivia(t) && t.value != "pub");
    if prior.is_some_and(|t| t.value == "codable" || t.kind == TokenKind::Attribute) {
        return fail(
            where_at,
            "codable and attributes are not supported on invariant structs",
        );
    }
    let mut fields = Vec::new();
    let mut seen = HashSet::new();
    let mut i = open + 1;
    while i < end {
        if trivia(&tokens[i]) || matches!(tokens[i].value.as_str(), "," | ";") {
            i += 1;
            continue;
        }
        if let Some((_, _, finish)) = clauses.iter().find(|c| c.0 == i) {
            i = *finish + 1;
            continue;
        }
        let field = tokens[i].value.as_str();
        let colon = next(tokens, i + 1);
        let ty_at = next(tokens, colon + 1);
        if !identifier(field) || !seen.insert(field) || !at(tokens, colon, ":") || ty_at >= end {
            return fail(
                span(tokens.get(i)),
                "expected a unique named scalar field or an invariant clause",
            );
        }
        let ty = match tokens[ty_at].value.as_str() {
            "int" | "i64" => Scalar::Int,
            "float" | "f64" => Scalar::Float,
            "bool" => Scalar::Bool,
            _ => {
                return fail(
                    span(tokens.get(ty_at)),
                    "invariant fields must be i64, f64 or bool",
                )
            }
        };
        fields.push((field.to_owned(), ty));
        i = ty_at + 1;
    }
    let mut predicates = Vec::with_capacity(clauses.len());
    for (_, begin, finish) in clauses {
        for literal in &tokens[begin..finish] {
            if literal.kind == TokenKind::Number {
                let valid = if literal.value.contains(['.', 'e', 'E']) {
                    literal.value.parse::<f64>().is_ok_and(f64::is_finite)
                } else {
                    literal.value.parse::<i64>().is_ok()
                };
                if !valid {
                    return fail(
                        span(Some(literal)),
                        "numeric literal outside invariant scalar range",
                    );
                }
            }
        }
        let (block, errors) = expr::parse_stmts_tokens(&tokens[begin..finish]);
        if let Some(e) = errors.into_iter().next() {
            return fail(
                e.span,
                format!("bad type invariant expression: {}", e.message),
            );
        }
        let Some(predicate) = block.tail.filter(|_| block.stmts.is_empty()) else {
            return fail(
                span(tokens.get(begin)),
                "an invariant needs one boolean expression",
            );
        };
        predicates.push(*predicate);
    }
    let spec = Spec {
        name: name.to_owned(),
        fields,
        predicates,
        span: Span::merge(where_at, span(tokens.get(end))),
    };
    validate(&spec)?;
    Ok(Some((spec, end + 1)))
}

/// Revalidate untrusted serialized AST metadata too.
pub fn validate(spec: &Spec) -> Check<()> {
    if !type_name(&spec.name) || spec.predicates.is_empty() || spec.fields.is_empty() {
        return fail(
            spec.span,
            "invalid or reserved invariant struct declaration",
        );
    }
    let fields: BTreeMap<_, _> = spec.fields.iter().map(|(n, t)| (n.as_str(), *t)).collect();
    if fields.len() != spec.fields.len() || fields.keys().any(|name| !identifier(name)) {
        return fail(spec.span, "invalid invariant field declarations");
    }
    for predicate in &spec.predicates {
        if scalar_type(predicate, &fields) != Some(Scalar::Bool) {
            return fail(
                predicate.span,
                "type invariant needs a pure boolean expression over compatible scalar fields",
            );
        }
    }
    Ok(())
}

fn scalar_type(expr: &Expr, fields: &BTreeMap<&str, Scalar>) -> Option<Scalar> {
    use BinOp::*;
    use Scalar::*;
    match &expr.kind {
        ExprKind::Literal(Literal::Int(_)) => Some(Int),
        ExprKind::Literal(Literal::Float(n)) if n.is_finite() => Some(Float),
        ExprKind::Literal(Literal::Bool(_)) => Some(Bool),
        ExprKind::Ident(name) => fields.get(name.as_str()).copied(),
        ExprKind::Unary { op, expr } => match (*op, scalar_type(expr, fields)?) {
            (UnOp::Neg, t @ (Int | Float)) => Some(t),
            (UnOp::Not, Bool) => Some(Bool),
            _ => None,
        },
        ExprKind::Binary { op, lhs, rhs } => {
            let t = scalar_type(lhs, fields)?;
            if scalar_type(rhs, fields)? != t {
                return None;
            }
            match (*op, t) {
                (Add | Sub | Mul | Div | Rem, Int | Float) => Some(t),
                (Eq | Ne | Lt | Le | Gt | Ge, _) | (And | Or, Bool) => Some(Bool),
                (BitAnd | BitOr | BitXor, Int | Bool) | (Shl | Shr, Int) => Some(t),
                _ => None,
            }
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::program::{parse_program, Item};

    #[test]
    fn contextual_and_typed() {
        let program = parse_program("struct Plain { invariant: int }\nstruct Inventory { count: int, capacity: int, invariant { count >= 0 && count <= capacity } }\n");
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        assert!(matches!(program.items[0], Item::Struct { .. }));
        assert!(matches!(program.items[1], Item::InvariantStruct(_)));
        for source in [
            "struct Inventory { count: int, invariant { count } }",
            "struct Inventory { count: int, invariant { check(count) } }",
            "struct Inventory<T> { count: int, invariant { count >= 0 } }",
            "struct Inventory { count: &int, invariant { true } }",
            "struct Inventory { count: int, invariant { count >= 0.0 } }",
        ] {
            let program = parse_program(source);
            assert!(!program.errors.is_empty(), "{source}: {:?}", program.items);
        }
    }
}
