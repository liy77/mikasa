//! Opt-in, intentionally incomplete proof pass for scalar source.
//! Uses the strict parser view. Never executes code or changes runtime checks.

use crate::ReportFormat;
use mikasa_syntax::{
    ast::Span,
    capabilities::parse_for_check,
    contracts::ClauseKind,
    expr::{BinOp, Block, Expr, ExprKind, Literal, Stmt, Type, UnOp},
    ext,
    program::Item,
    tokenizer::tokenizer::Tokenizer,
};
use serde_json::{json, Value as Json};
use std::{collections::HashMap, fs, path::Path};

pub(crate) struct Options<'a> {
    pub selected: Option<&'a str>,
    pub format: ReportFormat,
    pub max_findings: usize,
    pub show_proved: bool,
}

const MAX_SOURCE: u64 = 256 * 1024;

#[derive(Debug, Clone, Copy)]
struct Range {
    lo: i64,
    hi: i64,
    nonzero: bool,
}

impl Range {
    const ANY: Self = Self::new(i64::MIN, i64::MAX);

    const fn new(lo: i64, hi: i64) -> Self {
        Self {
            lo,
            hi,
            nonzero: false,
        }
    }

    const fn singleton(value: i64) -> Self {
        Self::new(value, value)
    }

    fn can_be(self, value: i64) -> bool {
        self.lo <= value && value <= self.hi && !(value == 0 && self.nonzero)
    }

    fn exact(self) -> Option<i64> {
        (self.lo == self.hi).then_some(self.lo)
    }
}

#[derive(Debug, Clone, Copy)]
enum Value {
    Int(Range),
    Array { len: usize, elements: Range },
    Bool,
    Unknown,
}

impl Value {
    fn int(self) -> Option<Range> {
        match self {
            Self::Int(range) => Some(range),
            _ => None,
        }
    }
}

#[derive(Debug)]
enum Evidence {
    Result(i128, i128),
    Index(Range, usize),
    Divisor(Range),
    Division(Range, Range),
}

impl Evidence {
    fn goal(&self) -> (&'static str, Json) {
        // Decimal strings preserve exact integer endpoints for JSON consumers.
        let range = |r: Range| json!({"lo":r.lo.to_string(), "hi":r.hi.to_string(), "excludes_zero":!r.can_be(0)});
        match self {
            Self::Result(lo, hi) => (
                "i32.min <= result <= i32.max",
                json!({"result":{"lo":lo.to_string(),"hi":hi.to_string()}}),
            ),
            Self::Index(i, len) => (
                "0 <= index < length",
                json!({"index":range(*i), "length":len}),
            ),
            Self::Divisor(b) => ("divisor != 0", json!({"divisor":range(*b)})),
            Self::Division(a, b) => (
                "divisor != -1 or dividend is neither i32.min nor i64.min",
                json!({"dividend":range(*a),"divisor":range(*b)}),
            ),
        }
    }
}

#[derive(Debug)]
struct Issue {
    span: Span,
    context: String,
    code: &'static str,
    reason: &'static str,
    evidence: Option<Evidence>,
}

#[derive(Debug, Default)]
struct Report {
    proved: usize,
    issues: Vec<Issue>,
    proved_findings: Option<Vec<Issue>>,
}

struct Checker<'a> {
    context: &'a str,
    source: &'a str,
    values: HashMap<String, Value>,
    report: &'a mut Report,
}

impl Checker<'_> {
    fn open(&mut self, span: Span, code: &'static str, reason: &'static str) {
        self.report.issues.push(Issue {
            span,
            context: self.context.to_owned(),
            code,
            reason,
            evidence: None,
        });
    }

    fn verify(
        &mut self,
        cond: bool,
        span: Span,
        code: &'static str,
        reason: &'static str,
        proof: &'static str,
        evidence: Evidence,
    ) {
        if cond {
            self.report.proved += 1;
            if let Some(findings) = &mut self.report.proved_findings {
                findings.push(Issue {
                    span,
                    context: self.context.to_owned(),
                    code,
                    reason: proof,
                    evidence: Some(evidence),
                });
            }
        } else {
            self.report.issues.push(Issue {
                span,
                context: self.context.to_owned(),
                code,
                reason,
                evidence: Some(evidence),
            });
        }
    }

    // Model inferred integers no wider than signed i32 for arithmetic facts.
    // Explicit int/i64 inputs keep their actual bounds. Overflows outside the
    // smaller range remain open instead of yielding a wrapping proof.
    fn computed(&mut self, lo: i128, hi: i128, span: Span) -> Value {
        let fits = lo >= i128::from(i32::MIN) && hi <= i128::from(i32::MAX);
        self.verify(
            fits,
            span,
            "integer_overflow",
            "integer arithmetic may overflow (inferred width or range not proved)",
            "result range fits in a signed 32-bit integer",
            Evidence::Result(lo, hi),
        );
        if fits {
            Value::Int(Range::new(lo as i64, hi as i64))
        } else {
            Value::Unknown
        }
    }

    fn expr(&mut self, node: &Expr) -> Value {
        match &node.kind {
            ExprKind::Literal(Literal::Int(n))
                if i32::try_from(*n).is_ok()
                    && source_at(self.source, node.span).parse::<i64>() == Ok(*n) =>
            {
                Value::Int(Range::singleton(*n))
            }
            ExprKind::Literal(Literal::Bool(_)) => Value::Bool,
            ExprKind::Ident(name) => self.values.get(name).copied().unwrap_or_else(|| {
                self.open(
                    node.span,
                    "unknown_local",
                    "name is not a known local or parameter",
                );
                Value::Unknown
            }),
            ExprKind::Unary {
                op: UnOp::Neg,
                expr,
            } => {
                if let Some(r) = self.expr(expr).int() {
                    self.computed(-i128::from(r.hi), -i128::from(r.lo), node.span)
                } else {
                    self.open(
                        node.span,
                        "unsupported_operand",
                        "negation needs a proved integer range",
                    );
                    Value::Unknown
                }
            }
            ExprKind::Unary {
                op: UnOp::Not,
                expr,
            } => {
                if !matches!(self.expr(expr), Value::Bool) {
                    self.open(
                        node.span,
                        "unsupported_operand",
                        "logical negation requires a boolean",
                    );
                }
                Value::Bool
            }
            ExprKind::Array(items) => {
                let mut lo = i64::MAX;
                let mut hi = i64::MIN;
                for item in items {
                    let Some(r) = self.expr(item).int() else {
                        self.open(
                            item.span,
                            "unsupported_array",
                            "only flat array literals of scalar integers are supported",
                        );
                        return Value::Unknown;
                    };
                    lo = lo.min(r.lo);
                    hi = hi.max(r.hi);
                }
                Value::Array {
                    len: items.len(),
                    elements: Range::new(lo, hi),
                }
            }
            ExprKind::Index { base, index } => {
                let open_before = self.report.issues.len();
                let base = self.expr(base);
                if self.report.issues.len() != open_before {
                    return Value::Unknown;
                }
                let i = self.expr(index_before_usize_cast(self.source, index)).int();
                if let (Value::Array { len, elements }, Some(r)) = (base, i) {
                    let in_bounds =
                        r.lo >= 0 && u128::try_from(r.hi).is_ok_and(|end| end < len as u128);
                    self.verify(
                        in_bounds,
                        node.span,
                        "index_bounds",
                        "index may be out of bounds",
                        "index range fits within this array literal",
                        Evidence::Index(r, len),
                    );
                    if in_bounds {
                        return Value::Int(elements);
                    }
                } else {
                    self.open(
                        node.span,
                        "unsupported_index",
                        "index needs a known array literal length and an integer range",
                    );
                }
                Value::Unknown
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let open_before = self.report.issues.len();
                let a = self.expr(lhs);
                // An unsupported left operand could have changed local facts.
                if self.report.issues.len() != open_before {
                    return Value::Unknown;
                }
                let b = self.expr(rhs);
                if self.report.issues.len() != open_before {
                    return Value::Unknown;
                }
                match op {
                    BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
                        if a.int().is_some() && b.int().is_some() =>
                    {
                        Value::Bool
                    }
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => {
                        match (a.int(), b.int()) {
                            (Some(a), Some(b)) => self.arithmetic(*op, a, b, node.span, rhs.span),
                            _ => {
                                self.open(
                                    node.span,
                                    "unsupported_operand",
                                    "arithmetic needs supported integer operands",
                                );
                                Value::Unknown
                            }
                        }
                    }
                    // Analyze both operands conservatively; no right-operand
                    // assumptions from short circuit or relation tracking yet.
                    BinOp::And | BinOp::Or
                        if matches!(a, Value::Bool) && matches!(b, Value::Bool) =>
                    {
                        Value::Bool
                    }
                    _ => {
                        self.open(
                            node.span,
                            "unsupported_operator",
                            "operator or operand type is outside the checked subset",
                        );
                        Value::Unknown
                    }
                }
            }
            _ => {
                self.open(
                    node.span,
                    "unsupported_expression",
                    "expression is outside the checked subset",
                );
                Value::Unknown
            }
        }
    }

    fn arithmetic(&mut self, op: BinOp, a: Range, b: Range, span: Span, divisor: Span) -> Value {
        let (al, ah, bl, bh) = (
            i128::from(a.lo),
            i128::from(a.hi),
            i128::from(b.lo),
            i128::from(b.hi),
        );
        match op {
            BinOp::Add => self.computed(al + bl, ah + bh, span),
            BinOp::Sub => self.computed(al - bh, ah - bl, span),
            BinOp::Mul => {
                let corners = [al * bl, al * bh, ah * bl, ah * bh];
                self.computed(
                    *corners.iter().min().unwrap(),
                    *corners.iter().max().unwrap(),
                    span,
                )
            }
            BinOp::Div | BinOp::Rem => {
                let nonzero = !b.can_be(0);
                let fits = !b.can_be(-1) || (!a.can_be(i64::MIN) && !a.can_be(i64::from(i32::MIN)));
                self.verify(
                    nonzero,
                    divisor,
                    "divisor_nonzero",
                    "divisor may be zero",
                    "divisor range excludes zero",
                    Evidence::Divisor(b),
                );
                self.verify(
                    fits,
                    span,
                    "division_overflow",
                    "signed division or remainder may overflow",
                    "operand ranges exclude the signed MIN / -1 overflow case",
                    Evidence::Division(a, b),
                );
                if !nonzero || !fits {
                    return Value::Unknown;
                }
                let exact = a.exact().zip(b.exact()).and_then(|(a, b)| match op {
                    BinOp::Div => a.checked_div(b),
                    _ => a.checked_rem(b),
                });
                Value::Int(exact.map_or(Range::ANY, Range::singleton))
            }
            _ => unreachable!("only integer arithmetic is dispatched here"),
        }
    }

    fn assumption(&mut self, expr: &Expr) -> Result<(), (&'static str, &'static str)> {
        let unsupported = ("unsupported_precondition", "requires assumption is unsupported (use conjunctions of integer parameter comparisons against constants)");
        let contradiction = (
            "contradictory_precondition",
            "requires assumptions are contradictory",
        );
        match &expr.kind {
            ExprKind::Literal(Literal::Bool(true)) => Ok(()),
            ExprKind::Literal(Literal::Bool(false)) => Err(contradiction),
            ExprKind::Binary {
                op: BinOp::And,
                lhs,
                rhs,
            } => {
                self.assumption(lhs)?;
                self.assumption(rhs)
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let (name, op, constant) = match (&lhs.kind, &rhs.kind) {
                    (ExprKind::Ident(name), _) => (name, *op, literal_int(rhs)),
                    (_, ExprKind::Ident(name)) => (name, flip(*op), literal_int(lhs)),
                    _ => return Err(unsupported),
                };
                let n = constant.ok_or(unsupported)?;
                let Some(Value::Int(r)) = self.values.get_mut(name) else {
                    return Err(unsupported);
                };
                match op {
                    BinOp::Eq => {
                        r.lo = r.lo.max(n);
                        r.hi = r.hi.min(n);
                    }
                    BinOp::Ne if n == 0 => r.nonzero = true,
                    BinOp::Lt => r.hi = r.hi.min(n.checked_sub(1).ok_or(contradiction)?),
                    BinOp::Le => r.hi = r.hi.min(n),
                    BinOp::Gt => r.lo = r.lo.max(n.checked_add(1).ok_or(contradiction)?),
                    BinOp::Ge => r.lo = r.lo.max(n),
                    _ => return Err(unsupported),
                }
                if r.lo > r.hi || (r.nonzero && r.exact() == Some(0)) {
                    Err(contradiction)
                } else {
                    Ok(())
                }
            }
            _ => Err(unsupported),
        }
    }

    fn body(&mut self, body: &Block) {
        // Refine only from supported pure preconditions before traversing the
        // body. An opaque or contradictory precondition leaves this body open.
        if let Some(Stmt::Contracts { clauses, .. }) = body.stmts.first() {
            for clause in clauses.iter().filter(|c| c.kind == ClauseKind::Requires) {
                if let Err((code, reason)) = self.assumption(&clause.expr) {
                    self.open(clause.span, code, reason);
                    return;
                }
            }
        }
        for stmt in &body.stmts {
            let open_before = self.report.issues.len();
            match stmt {
                Stmt::Contracts { .. } => {}
                Stmt::Let {
                    name,
                    mutable: false,
                    ty,
                    value: Some(value),
                    span,
                } if ty.is_none() || explicit_local_i64(self.source, *span) => {
                    let result = self.expr(value);
                    if ty.is_some() && result.int().is_none() {
                        self.open(
                            *span,
                            "unsupported_binding",
                            "explicit int binding needs an integer value",
                        );
                    }
                    self.values.insert(name.clone(), result);
                }
                Stmt::Return { value, .. } => {
                    if let Some(value) = value {
                        self.expr(value);
                    }
                    // Direct return is the only supported terminating edge.
                    return;
                }
                Stmt::Expr(value) => {
                    self.expr(value);
                }
                _ => {
                    self.open(
                        stmt.span(),
                        "unsupported_statement",
                        "statement or control flow is outside the checked subset",
                    );
                    // An unsupported statement may invalidate all local
                    // facts. Do not certify anything that follows it.
                    return;
                }
            }
            // Opaque/rejected expressions may have effects on later facts.
            if self.report.issues.len() != open_before {
                return;
            }
        }
        if let Some(value) = &body.tail {
            self.expr(value);
        }
    }
}

// The usual Rust-target spelling for a variable index is 'i as usize'.
// Prove bounds on the original value, so a narrowing cast cannot help the
// proof. General casts (including a usize cast outside [] ) remain opaque.
fn index_before_usize_cast<'a>(source: &str, index: &'a Expr) -> &'a Expr {
    if let ExprKind::Cast {
        expr,
        ty: Type::Int,
    } = &index.kind
    {
        let suffix = source.get(expr.span.end as usize..index.span.end as usize);
        if suffix.is_some_and(|text| text.split_whitespace().eq(["as", "usize"])) {
            return expr;
        }
    }
    index
}

fn literal_int(expr: &Expr) -> Option<i64> {
    match &expr.kind {
        ExprKind::Literal(Literal::Int(n)) => Some(*n),
        ExprKind::Unary {
            op: UnOp::Neg,
            expr,
        } => {
            if let ExprKind::Literal(Literal::Int(n)) = expr.kind {
                n.checked_neg()
            } else {
                None
            }
        }
        _ => None,
    }
}

fn flip(op: BinOp) -> BinOp {
    match op {
        BinOp::Lt => BinOp::Gt,
        BinOp::Le => BinOp::Ge,
        BinOp::Gt => BinOp::Lt,
        BinOp::Ge => BinOp::Le,
        op => op,
    }
}

fn source_at(source: &str, span: Span) -> &str {
    source
        .get(span.start as usize..span.end as usize)
        .unwrap_or("")
}

fn explicit_i64(text: &str) -> bool {
    matches!(text.trim(), "i64" | "int")
}

fn explicit_local_i64(source: &str, span: Span) -> bool {
    source_at(source, span)
        .split_once('=')
        .and_then(|(lhs, _)| lhs.split_once(':'))
        .is_some_and(|(_, ty)| explicit_i64(ty))
}

fn check_tokens(source: &str) -> Result<(), Failure> {
    use mikasa_syntax::tokenizer::kind::TokenKind;
    let mut delimiters = Vec::new();
    let mut last_error = None;
    let mut count = 0;
    for (token, range) in Tokenizer::source_tokens(source) {
        if token.value.trim().is_empty()
            || matches!(
                token.kind,
                TokenKind::Comment | TokenKind::DocComment | TokenKind::Eof
            )
        {
            continue;
        }
        count += 1;
        let problem = match token.kind {
            TokenKind::Unknown => Some("unrecognized or unparsed source"),
            TokenKind::BraceStart => {
                delimiters.push('}');
                None
            }
            TokenKind::BracketStart => {
                delimiters.push(']');
                None
            }
            TokenKind::ParametersStart | TokenKind::ParenthesesStart => {
                delimiters.push(')');
                None
            }
            TokenKind::BraceEnd
            | TokenKind::BracketEnd
            | TokenKind::ParametersEnd
            | TokenKind::ParenthesesEnd
                if delimiters.pop() != token.value.chars().next() =>
            {
                Some("unrecognized or unparsed source (mismatched delimiter)")
            }
            _ => None,
        };
        if let Some((code, error)) = problem.map(|p| ("syntax_error", p)).or_else(|| {
            // Bound recursion in the shared recovering parser (nested syntax
            // and long undelimited chains) for the experimental verifier.
            (delimiters.len() > 96 || count > 2048).then_some((
                "source_limit",
                "verified source exceeds the experimental token or nesting limit",
            ))
        }) {
            last_error = Some((range.start, code, error));
            break;
        }
    }
    if let Some((start, code, message)) = last_error {
        return Err(Failure::at(
            code,
            message,
            source,
            Span::empty(start as u32),
        ));
    }
    if !delimiters.is_empty() {
        return Err(Failure::new("syntax_error", "unclosed source delimiter"));
    }
    Ok(())
}

fn verify_source(source: &str, options: &Options<'_>) -> Result<Report, Failure> {
    check_tokens(source)?;
    let parsed = parse_for_check(source);
    if let Some(error) = parsed.errors.first() {
        return Err(Failure::at(
            "syntax_error",
            &error.message,
            source,
            error.span,
        ));
    }
    let selected = options.selected;
    let mut report = Report {
        proved_findings: options.show_proved.then(Vec::new),
        ..Report::default()
    };
    let mut count = 0;
    for item in &parsed.items {
        match item {
            Item::Function {
                name,
                params,
                return_type,
                is_unsafe,
                body,
                span,
            } if selected.is_none_or(|sel| sel == name) => {
                count += 1;
                let mut checker = Checker {
                    context: name,
                    source,
                    values: HashMap::new(),
                    report: &mut report,
                };
                if *is_unsafe || !supported_return(source, *span, name, return_type.as_ref()) {
                    checker.open(
                        *span,
                        "unsupported_function",
                        "unsafe function or unsupported return type",
                    );
                    continue;
                }
                let mut supported = true;
                for p in params {
                    let exact_type = source_at(source, p.span)
                        .split_once(':')
                        .is_some_and(|(_, ty)| explicit_i64(ty));
                    if p.ty != Some(Type::Int)
                        || !exact_type
                        || checker
                            .values
                            .insert(p.name.clone(), Value::Int(Range::ANY))
                            .is_some()
                    {
                        checker.open(p.span, "unsupported_parameter", "only uniquely named parameters typed int/i64 without defaults are supported");
                        supported = false;
                    }
                }
                if supported {
                    checker.body(body);
                }
            }
            Item::GenericFunction { name, span, .. } if selected.is_none_or(|sel| sel == name) => {
                count += 1;
                Checker {
                    context: name,
                    source,
                    values: HashMap::new(),
                    report: &mut report,
                }
                .open(
                    *span,
                    "unsupported_function",
                    "generic functions are outside the checked subset",
                );
            }
            Item::Stmt(stmt) if selected.is_none() => {
                Checker {
                    context: "top level",
                    source,
                    values: HashMap::new(),
                    report: &mut report,
                }
                .open(
                    stmt.span(),
                    "unsupported_statement",
                    "top-level statements are outside the checked subset",
                );
            }
            // Declarations/imports are not resolved. They cannot contribute a
            // proof, since only locals, parameters and array literals qualify.
            _ => {}
        }
    }
    if let Some(name) = selected {
        if count != 1 {
            let code = if count == 0 {
                "function_not_found"
            } else {
                "function_ambiguous"
            };
            return Err(Failure::new(
                code,
                format!("expected one free function named '{name}', found {count}"),
            ));
        }
    }
    Ok(report)
}

fn supported_return(source: &str, span: Span, name: &str, ty: Option<&Type>) -> bool {
    match ty {
        None | Some(Type::Bool | Type::Unit) => true,
        Some(Type::Int) => {
            // The AST collapses every integer width into Type::Int. Use the
            // original tokens to recognize only the two supported spellings.
            let src = source_at(source, span);
            let tokens: Vec<_> = Tokenizer::source_tokens(src)
                .filter(|(t, _)| !t.value.trim().is_empty())
                .map(|(t, _)| t.value)
                .collect();
            if matches!(tokens.as_slice(), [first, result, func, ..] if first == "func" && explicit_i64(result) && func == name)
            {
                return true;
            }
            // The lexer can either combine or split ->.
            matches!(tokens.iter().position(|t| t == ")"), Some(end) if
                matches!(tokens.get(end+1..), Some([arrow, ty, ..]) if arrow == "->" && explicit_i64(ty)) ||
                matches!(tokens.get(end+1..), Some([dash, arrow, ty, ..]) if dash == "-" && arrow == ">" && explicit_i64(ty))
            )
        }
        _ => false,
    }
}

fn line_col(source: &str, span: Span) -> (usize, usize) {
    let prefix = source.get(..span.start as usize).unwrap_or("");
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let col = prefix.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    (line, col)
}

#[derive(Debug)]
struct Failure {
    code: &'static str,
    reason: String,
    location: Option<(usize, usize)>,
}

impl Failure {
    fn new(code: &'static str, reason: impl Into<String>) -> Self {
        Self {
            code,
            reason: reason.into(),
            location: None,
        }
    }

    fn at(code: &'static str, reason: impl Into<String>, source: &str, span: Span) -> Self {
        let mut result = Self::new(code, reason);
        result.location = Some(line_col(source, span));
        result
    }
}

// Cap decoded strings as well as row count. Untrusted source, paths and
// diagnostic text are reported as data (never ANSI terminal controls).
fn brief(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let mut output: String = chars
        .by_ref()
        .take(max)
        .map(|c| {
            if c.is_control()
                || matches!(c,
                '\u{061c}' | '\u{200e}'..='\u{200f}' |
                '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            {
                ' '
            } else {
                c
            }
        })
        .collect();
    if chars.next().is_some() {
        output.push('\u{2026}');
    }
    output
}

fn location(position: Option<(usize, usize)>) -> Json {
    position.map_or(
        Json::Null,
        |(line, column)| json!({ "line": line, "column": column }),
    )
}

fn summary(proved: usize, open: usize, shown: usize, omitted: usize) -> Json {
    json!({ "proved": proved, "open": open, "shown": shown, "omitted": omitted })
}

fn print_json(
    path: Option<&Path>,
    options: &Options<'_>,
    status: &str,
    reason: &str,
    summary: Json,
    findings: Vec<Json>,
) {
    if options.format == ReportFormat::Goals {
        let (goals, errors) = if status == "error" {
            (Vec::new(), findings)
        } else {
            (findings, Vec::new())
        };
        println!(
            "{}",
            json!({
                "schema": "mikasa.verify.goals.v1",
                "file": path.map(|p| brief(&p.to_string_lossy(), 192)),
                "selected_function": options.selected.map(|s| brief(s, 72)),
                "scope": "selected_straight_line_integer_checks",
                "caller_contracts_checked": false,
                "facts_may_assume_declared_preconditions": true,
                "status": status,
                "reason": reason,
                "summary": summary,
                "goals": goals,
                "errors": errors
            })
        );
        return;
    }
    if options.format == ReportFormat::Compact {
        let rows: Vec<_> = findings
            .iter()
            .map(|f| {
                let pos = &f["location"];
                let coords = (!pos.is_null()).then(|| (&pos["line"], &pos["column"]));
                (
                    &f["status"],
                    &f["code"],
                    &f["function"],
                    &f["reason"],
                    coords,
                )
            })
            .collect();
        println!(
            "{}",
            json!([
                "mv1",
                path.map(|p| brief(&p.to_string_lossy(), 192)),
                options.selected.map(|s| brief(s, 72)),
                status,
                reason,
                [
                    &summary["proved"],
                    &summary["open"],
                    &summary["shown"],
                    &summary["omitted"]
                ],
                rows
            ])
        );
        return;
    }
    println!(
        "{}",
        json!({
            "schema_version": 1,
            "command": "mikasa.verify",
            "scope": "selected_straight_line_integer_checks",
            "path": path.map(|p| brief(&p.to_string_lossy(), 192)),
            "function": options.selected.map(|s| brief(s, 72)),
            "status": status,
            "reason": reason,
            "summary": summary,
            "findings": findings,
        })
    );
}

fn fail(path: Option<&Path>, options: &Options<'_>, failure: Failure) -> i32 {
    if options.format != ReportFormat::Text {
        print_json(
            path,
            options,
            "error",
            failure.code,
            summary(0, 0, 1, 0),
            vec![json!({
                "status": "error",
                "code": failure.code,
                "function": options.selected.map(|s| brief(s, 72)),
                "reason": brief(&failure.reason, 160),
                "location": location(failure.location),
            })],
        );
    } else if let Some(path) = path {
        if let Some((line, col)) = failure.location {
            eprintln!("{}:{line}:{col}: {}", path.display(), failure.reason);
        } else {
            eprintln!("{}: {}", path.display(), failure.reason);
        }
    } else {
        eprintln!("verify: {}", failure.reason);
    }
    2
}

fn named_goal(source: &str, issue: &Issue, status: &str) -> Json {
    let (kind, target, facts) = match &issue.evidence {
        Some(evidence) => {
            let (target, facts) = evidence.goal();
            ("safety", Some(target), facts)
        }
        None => ("analysis_blocker", None, Json::Null),
    };
    let start = issue.span.start;
    let end = issue.span.end;
    json!({"id":format!("{}:{}:{}",issue.code,start,end), "code":issue.code,"kind":kind,"status":status,
        "function":(issue.context != "top level").then(|| brief(&issue.context,72)),
        "span_bytes":[start,end],"location":location(Some(line_col(source,issue.span))),"target":target,"facts":facts,
        "reason":issue.reason})
}

fn make_finding(source: &str, issue: &Issue, status: &str) -> Json {
    json!({
        "status": status,
        "code": issue.code,
        "function": (issue.context != "top level").then(|| brief(&issue.context, 72)),
        "reason": brief(issue.reason, 160),
        "location": location(Some(line_col(source, issue.span))),
    })
}

pub(crate) fn run(explicit: Option<&Path>, options: Options<'_>) -> i32 {
    // An explicit file in machine mode doesn't need to read a second file
    // for project configuration. The default input path works as before.
    if let (true, Some(path)) = (options.format != ReportFormat::Text, explicit) {
        return run_file(path, &options);
    }
    let project = match crate::cli_project::Project::locate(explicit) {
        Ok(project) => project,
        Err(error) => return fail(None, &options, Failure::new("project_error", error)),
    };
    let path = project.input(explicit, "main.mika");
    run_file(&path, &options)
}

fn run_file(path: &Path, options: &Options<'_>) -> i32 {
    let result = (|| {
        if !path
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(ext::is_source)
        {
            return Err(Failure::new(
                "unsupported_file",
                "expected a Mikasa source file (.mika or .crs)",
            ));
        }
        let io_error = |e: std::io::Error| Failure::new("source_io", e.to_string());
        let metadata = fs::metadata(path).map_err(io_error)?;
        if !metadata.is_file() {
            return Err(Failure::new(
                "unsupported_file",
                "expected a regular file of at most 256 KiB",
            ));
        }
        if metadata.len() > MAX_SOURCE {
            return Err(Failure::new(
                "source_limit",
                "expected a regular file of at most 256 KiB",
            ));
        }
        use std::io::Read;
        let mut source = String::new();
        fs::File::open(path)
            .and_then(|file| file.take(MAX_SOURCE + 1).read_to_string(&mut source))
            .map_err(io_error)?;
        if source.len() as u64 > MAX_SOURCE {
            return Err(Failure::new(
                "source_limit",
                "expected a file of at most 256 KiB",
            ));
        }
        if ext::source_is_mui(&source) {
            return Err(Failure::new(
                "unsupported_mocidaui",
                "MocidaUI documents are outside the checked subset",
            ));
        }
        let report = verify_source(&source, options)?;
        Ok((source, report))
    })();
    let (source, report) = match result {
        Ok(result) => result,
        Err(error) => return fail(Some(path), options, error),
    };

    let has_open = !report.issues.is_empty();
    let no_checks = report.proved == 0 && !has_open;
    let exit = i32::from(report.proved == 0 || has_open);
    if options.format != ReportFormat::Text {
        let proved = report.proved_findings.as_deref().unwrap_or(&[]);
        let findings: Vec<_> = report
            .issues
            .iter()
            .map(|i| (i, "open"))
            .chain(proved.iter().map(|i| (i, "proved")))
            .take(options.max_findings)
            .map(|(issue, status)| {
                if options.format == ReportFormat::Goals {
                    named_goal(&source, issue, status)
                } else {
                    make_finding(&source, issue, status)
                }
            })
            .collect();
        let shown = findings.len();
        let eligible_rows = report.issues.len() + proved.len();
        print_json(
            Some(path),
            options,
            if exit == 0 { "proved" } else { "open" },
            if no_checks {
                "no_supported_obligations"
            } else if has_open {
                "open_findings"
            } else {
                "all_selected_obligations_proved"
            },
            summary(
                report.proved,
                report.issues.len(),
                shown,
                eligible_rows - shown,
            ),
            findings,
        );
        return exit;
    }

    for issue in &report.issues {
        let (line, col) = line_col(&source, issue.span);
        eprintln!(
            "{}:{line}:{col}: open in {}: {}",
            path.display(),
            issue.context,
            issue.reason
        );
    }
    println!(
        "verify: {} obligation(s) proved, {} open finding(s) in {}; limited straight-line integer checks only, not a proof of the program",
        report.proved, report.issues.len(), options.selected.unwrap_or("top-level free functions in this file")
    );
    if no_checks {
        eprintln!("verify: no supported obligations found");
    }
    exit
}
