use mikasa_syntax::{
    contracts::{self, Clause, ClauseKind, ContractPlace, FieldRoots},
    expr::{BinOp, Expr, ExprKind, Literal, UnOp},
    tokenizer::{
        kind::TokenKind,
        tokens::{LocationData, Token},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fmt::Write,
};

#[derive(Default)]
pub(super) struct Plans {
    pub start: BTreeMap<usize, Start>,
    pub finish: BTreeMap<usize, String>,
    pub errors: Vec<String>,
}

pub(super) struct Start {
    pub prefix: String,
    pub return_slot: Option<String>,
}

const TAG: usize = 1 << (usize::BITS - 1);

pub(super) fn offset(token: &Token) -> Option<usize> {
    token
        .location_data
        .as_ref()
        .and_then(|loc| (loc.range.0 & TAG != 0).then_some(loc.range.0 & !TAG))
}

fn mark(token: &mut Token, id: usize) {
    let location = token.location_data.get_or_insert(LocationData {
        first_line: 0,
        first_column: 0,
        last_line: 0,
        last_column: 0,
        range: (0, 0),
    });
    location.range = (TAG | id, TAG | id);
}

fn matching(tokens: &[Token], first: usize, parens: bool) -> Option<usize> {
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(first) {
        match (parens, token.kind) {
            (true, TokenKind::ParametersStart | TokenKind::ParenthesesStart)
            | (false, TokenKind::BraceStart) => depth += 1,
            (true, TokenKind::ParametersEnd | TokenKind::ParenthesesEnd)
            | (false, TokenKind::BraceEnd) => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

fn params(tokens: &[Token]) -> Option<(Vec<String>, FieldRoots)> {
    let data = tokens
        .iter()
        .filter(|t| {
            !matches!(
                t.kind,
                TokenKind::Newline | TokenKind::Whitespace | TokenKind::Comment
            )
        })
        .collect::<Vec<_>>();
    let mut names = Vec::new();
    let mut roots = FieldRoots::new();
    let mut begin = 0;
    let mut depth = 0usize;
    for end in 0..=data.len() {
        if let Some(tok) = data.get(end) {
            if !(tok.kind == TokenKind::Comma && depth == 0) {
                match tok.value.as_str() {
                    "(" | "<" | "[" | "{" => depth += 1,
                    ")" | ">" | "]" | "}" => depth = depth.saturating_sub(1),
                    _ => {}
                }
                continue;
            }
        }
        let part = &data[begin..end];
        if !part.is_empty() {
            let name = match part {
                [name, colon, ..] if colon.value == ":" => *name,
                [modifier, name, colon, ..] if modifier.value == "mut" && colon.value == ":" => {
                    *name
                }
                // The Rust and Astra backends initially share plain named arguments only.
                _ => return None,
            };
            if !matches!(
                name.kind,
                TokenKind::Identifier | TokenKind::Param | TokenKind::ParamType
            ) || name.value == "_"
            {
                return None;
            }
            if let [_, colon, borrow, modifier, structure] = part {
                if colon.value == ":" && borrow.value == "&" && modifier.value == "mut" {
                    let ty = format!("&mut {}", structure.value);
                    if let Some(structure) = contracts::mutable_struct_name(&ty) {
                        roots.insert(name.value.clone(), structure.into());
                    }
                }
            }
            names.push(name.value.clone());
        }
        begin = end + 1;
    }
    Some((names, roots))
}

/// Remove clauses before the generic syntax rewrites. Keep the original body braces
/// and instrument their source offsets after rewrites have run.
pub(super) fn take(mut tokens: Vec<Token>) -> (Vec<Token>, Plans) {
    let mut plans = Plans::default();
    if !tokens
        .iter()
        .any(|token| contracts::is_clause_name(&token.value))
    {
        return (tokens, plans);
    }
    let field_schemas = contracts::FieldSchemas::scan(&tokens);
    let mut deletes = Vec::new();
    let mut sites = Vec::new();
    let mut depth = 0usize;
    let words: HashSet<_> = tokens.iter().map(|token| token.value.as_str()).collect();
    for (i, token) in tokens.iter().enumerate() {
        if token.kind == TokenKind::BraceStart {
            depth += 1;
        } else if token.kind == TokenKind::BraceEnd {
            depth = depth.saturating_sub(1);
        }
        if token.value != "func" || token.kind != TokenKind::Keyword {
            continue;
        }

        let Some(open) = (i + 1..tokens.len()).find(|&j| {
            matches!(
                tokens[j].kind,
                TokenKind::ParametersStart
                    | TokenKind::ParenthesesStart
                    | TokenKind::BraceStart
                    | TokenKind::Semicolon
                    | TokenKind::Newline
                    | TokenKind::Eof
            )
        }) else {
            continue;
        };
        if !matches!(
            tokens[open].kind,
            TokenKind::ParametersStart | TokenKind::ParenthesesStart
        ) {
            continue;
        }
        let Some(close) = matching(&tokens, open, true) else {
            continue;
        };
        let mut clause = close + 1;
        let skip_lines = |j: &mut usize| {
            while tokens.get(*j).is_some_and(|t| t.kind == TokenKind::Newline) {
                *j += 1;
            }
        };
        skip_lines(&mut clause);
        let mut remove_from = close + 1;
        if tokens.get(clause).is_some_and(|t| t.value == "->")
            || (tokens.get(clause).is_some_and(|t| t.value == "-")
                && tokens.get(clause + 1).is_some_and(|t| t.value == ">"))
        {
            clause += if tokens[clause].value == "->" { 1 } else { 2 };
            clause = contracts::arrow_type_end(&tokens, clause);
            remove_from = clause;
            while remove_from > close + 1 && tokens[remove_from - 1].kind == TokenKind::Newline {
                remove_from -= 1;
            }
        }
        if !tokens
            .get(clause)
            .is_some_and(|t| contracts::is_clause_name(&t.value))
        {
            continue;
        }
        let report =
            |message: &str, offset: usize| format!("Mikasa contract at token {offset}: {message}");
        let Some((pnames, roots)) = params(&tokens[open + 1..close]) else {
            plans.errors.push(report(
                "contracted functions need plain named parameters",
                open,
            ));
            continue;
        };
        let (clauses, body) = match contracts::read_header_with_fields(
            &tokens,
            clause,
            &pnames,
            &roots,
            &field_schemas,
        ) {
            Ok(Some(x)) => x,
            Ok(None) => continue,
            Err(error) => {
                plans.errors.push(report(&error.message, clause));
                continue;
            }
        };
        deletes.push(remove_from..body);
        let async_fn = i
            .checked_sub(1)
            .and_then(|j| tokens.get(j))
            .is_some_and(|t| t.value == "async");
        let generic_fn = tokens.get(i + 1).is_some_and(|t| t.value == "<")
            || tokens.get(open - 1).is_some_and(|t| t.value == ">");
        if generic_fn {
            plans.errors.push(report(
                "requires/ensures/ghost are not supported on generic functions",
                i,
            ));
            continue;
        }
        if depth != 0 || async_fn {
            plans.errors.push(report(
                "contracts currently support synchronous free functions only",
                i,
            ));
            continue;
        }
        let Some(end) = matching(&tokens, body, false) else {
            plans.errors.push(report(
                "missing closing brace for contracted function",
                body,
            ));
            continue;
        };
        if let Err(error) = contracts::check_body(&tokens[body + 1..end], &clauses) {
            plans.errors.push(report(&error.message, clause));
            continue;
        }
        let name = &tokens[open - 1].value;
        let compiled = Emission::new(&clauses, &pnames, &roots, name, body, &words);
        sites.push(body);
        plans.start.insert(body, compiled.start);
        if let Some(finish) = compiled.finish {
            sites.push(end);
            plans.finish.insert(end, finish);
        }
    }
    for id in sites {
        mark(&mut tokens[id], id);
    }
    if deletes.is_empty() {
        return (tokens, plans);
    }
    let mut ranges = deletes.into_iter().peekable();
    let without_contracts = tokens
        .into_iter()
        .enumerate()
        .filter_map(|(index, token)| {
            while ranges.peek().is_some_and(|range| range.end <= index) {
                ranges.next();
            }
            ranges
                .peek()
                .is_none_or(|range| !range.contains(&index))
                .then_some(token)
        })
        .collect();
    (without_contracts, plans)
}

struct Emission {
    start: Start,
    finish: Option<String>,
}

fn collect_params(expr: &Expr, names: &mut BTreeSet<String>, params: &[String]) {
    if let Some(name) = contracts::old_argument(expr) {
        names.insert(name.into());
        return;
    }
    match &expr.kind {
        ExprKind::Ident(name) if params.contains(name) => {
            names.insert(name.clone());
        }
        ExprKind::Unary { expr, .. } => collect_params(expr, names, params),
        ExprKind::Binary { lhs, rhs, .. } => {
            collect_params(lhs, names, params);
            collect_params(rhs, names, params);
        }
        _ => {}
    }
}

fn reads_length(expr: &Expr) -> bool {
    contracts::measured(expr).is_some()
        || match &expr.kind {
            ExprKind::Unary { expr, .. } => reads_length(expr),
            ExprKind::Binary { lhs, rhs, .. } => reads_length(lhs) || reads_length(rhs),
            _ => false,
        }
}

impl Emission {
    fn new(
        clauses: &[Clause],
        params: &[String],
        roots: &FieldRoots,
        function: &str,
        offset: usize,
        source_words: &HashSet<&str>,
    ) -> Self {
        let mut ident_counter = 0;
        let mut new_ident = || loop {
            let ident = format!("__mikasa_contract_{offset}_{ident_counter}");
            ident_counter += 1;
            if !source_words.contains(ident.as_str()) {
                break ident;
            }
        };
        let mut prefix = String::new();
        let mut post = String::new();
        let checked_scalar = new_ident();
        let scalar = new_ident();
        let slot = new_ident();
        let math = new_ident();
        // This sealed local marker prevents custom operator implementations,
        // reference aliasing or user-controlled Clone from entering a predicate.
        writeln!(
            prefix,
            "\n#[allow(non_camel_case_types)] trait {scalar}: ::core::marker::Copy {{}}"
        )
        .unwrap();
        for ty in ["bool", "i64", "f64"] {
            writeln!(prefix, "impl {scalar} for ::core::primitive::{ty} {{}}").unwrap();
        }
        writeln!(
            prefix,
            "fn {checked_scalar}<T: {scalar}>(value: T) -> T {{ value }}"
        )
        .unwrap();
        checked_math(&mut prefix, &math);
        let mut used = BTreeSet::new();
        for clause in clauses {
            collect_params(&clause.expr, &mut used, params);
        }
        let mut bindings = BTreeMap::new();
        for name in used {
            let id = new_ident();
            writeln!(prefix, "let {id} = {checked_scalar}({name});").unwrap();
            bindings.insert(name, id);
        }
        // Only the standard vectors and slices have a length here, so no user `len` can run.
        let length = new_ident();
        let measured = contracts::measured_parameters(clauses);
        if clauses.iter().any(|clause| reads_length(&clause.expr)) {
            writeln!(
                prefix,
                "#[allow(non_camel_case_types, dead_code)] trait {length} {{ fn contract_length(&self) -> i64; }}\nimpl<T> {length} for ::std::vec::Vec<T> {{ fn contract_length(&self) -> i64 {{ self.len() as i64 }} }}\nimpl<T: {length} + ?Sized> {length} for &T {{ fn contract_length(&self) -> i64 {{ (**self).contract_length() }} }}\nimpl<T: {length} + ?Sized> {length} for &mut T {{ fn contract_length(&self) -> i64 {{ (**self).contract_length() }} }}"
            )
            .unwrap();
        }
        for name in measured {
            let id = new_ident();
            writeln!(prefix, "let {id} = {length}::contract_length(&{name});").unwrap();
            bindings.insert(format!("{name}.len()"), id);
        }
        bindings.insert(
            "result.len()".into(),
            format!("{length}::contract_length(&{slot})"),
        );
        let mut fields = FieldBindings::default();
        for ((parameter, field), usage) in contracts::field_uses(clauses) {
            let structure = &roots[parameter];
            let value = new_ident();
            // Pattern matching on a borrowed concrete struct does not invoke
            // user-defined Deref or getters. The sealed scalar guard rejects
            // non-Copy and non-scalar values at native compile time.
            let read = format!(
                "{{ let &{structure} {{ {field}: {value}, .. }} = &*{parameter}; {checked_scalar}({value}) }}"
            );
            if usage.snapshot {
                let id = new_ident();
                writeln!(prefix, "let {id} = {read};").unwrap();
                fields.entry.insert((parameter, field), id);
            }
            if usage.current {
                fields.current.insert((parameter, field), read);
            }
        }
        for (index, clause) in clauses.iter().enumerate() {
            let expr = if fields.entry.is_empty() && fields.current.is_empty() {
                emit_expr(&clause.expr, &bindings, &slot, &checked_scalar, &math)
            } else {
                emit_expr_with_fields(
                    &clause.expr,
                    &bindings,
                    &fields,
                    &slot,
                    &checked_scalar,
                    &math,
                )
            };
            let message = |name| {
                format!(
                    "contract {name} failed in {function} (clause {})",
                    index + 1
                )
            };
            match &clause.kind {
                ClauseKind::Requires => writeln!(
                    prefix,
                    "::core::assert!({expr}, {:?});",
                    message("requires")
                )
                .unwrap(),
                ClauseKind::Ensures => {
                    writeln!(post, "::core::assert!({expr}, {:?});", message("ensures")).unwrap()
                }
                ClauseKind::Ghost(name) => {
                    let id = new_ident();
                    writeln!(prefix, "let {id} = {checked_scalar}({expr});").unwrap();
                    bindings.insert(name.clone(), id);
                }
            }
        }
        let (return_slot, finish) = if post.is_empty() {
            (None, None)
        } else {
            let finish = format!("\n}})();\n{post}{slot}\n");
            (Some(slot), Some(finish))
        };
        Self {
            start: Start {
                prefix,
                return_slot,
            },
            finish,
        }
    }
}

fn checked_math(out: &mut String, trait_name: &str) {
    let methods = [
        ("contract_add", "checked_add", "+"),
        ("contract_sub", "checked_sub", "-"),
        ("contract_mul", "checked_mul", "*"),
        ("contract_div", "checked_div", "/"),
        ("contract_rem", "checked_rem", "%"),
    ];
    writeln!(
        out,
        "#[allow(non_camel_case_types, dead_code)] trait {trait_name}: Sized {{"
    )
    .unwrap();
    for (name, _, _) in methods {
        writeln!(out, "fn {name}(self, other: Self) -> Self;").unwrap();
    }
    writeln!(out, "fn contract_neg(self) -> Self;\n}}").unwrap();
    for (ty, checked) in [("i64", true), ("f64", false)] {
        writeln!(out, "impl {trait_name} for ::core::primitive::{ty} {{").unwrap();
        for (name, intrinsic, op) in methods {
            let expr = if checked {
                format!("self.{intrinsic}(other).expect(\"contract integer arithmetic overflow or division by zero\")")
            } else {
                format!("self {op} other")
            };
            writeln!(out, "fn {name}(self, other: Self) -> Self {{ {expr} }}").unwrap();
        }
        let neg = if checked {
            "self.checked_neg().expect(\"contract integer arithmetic overflow\")"
        } else {
            "-self"
        };
        writeln!(out, "fn contract_neg(self) -> Self {{ {neg} }}\n}}").unwrap();
    }
}

#[derive(Default)]
struct FieldBindings<'a> {
    entry: BTreeMap<(&'a str, &'a str), String>,
    current: BTreeMap<(&'a str, &'a str), String>,
}

fn emit_expr(
    expr: &Expr,
    bindings: &BTreeMap<String, String>,
    slot: &str,
    scalar: &str,
    math: &str,
) -> String {
    emit_expr_with_fields(
        expr,
        bindings,
        &FieldBindings::default(),
        slot,
        scalar,
        math,
    )
}

fn emit_expr_with_fields(
    expr: &Expr,
    bindings: &BTreeMap<String, String>,
    fields: &FieldBindings<'_>,
    slot: &str,
    scalar: &str,
    math: &str,
) -> String {
    match contracts::old_place(expr) {
        Some(ContractPlace::Parameter(name)) => return bindings[name].clone(),
        Some(ContractPlace::Field { parameter, field }) => {
            return fields.entry[&(parameter, field)].clone()
        }
        None => {}
    }
    if let Some(name) = contracts::measured(expr) {
        return bindings[&format!("{name}.len()")].clone();
    }
    if let Some(place) = contracts::direct_field(expr) {
        return fields.current[&place].clone();
    }
    let child = |e| emit_expr_with_fields(e, bindings, fields, slot, scalar, math);
    match &expr.kind {
        ExprKind::Ident(name) if name == "result" => format!("{scalar}({slot})"),
        ExprKind::Ident(name) => bindings[name].clone(),
        ExprKind::Literal(Literal::Int(value)) => format!("{value}i64"),
        ExprKind::Literal(Literal::Float(value)) => format!("{value:?}f64"),
        ExprKind::Literal(Literal::Bool(value)) => value.to_string(),
        ExprKind::Unary { op, expr } => {
            let value = child(expr);
            match op {
                UnOp::Neg => format!("{math}::contract_neg({value})"),
                UnOp::Not => {
                    format!("(!{{ let value: ::core::primitive::bool = {value}; value }})")
                }
                _ => unreachable!("shared contract validation"),
            }
        }
        ExprKind::Binary { op, lhs, rhs } => {
            let left = child(lhs);
            let right = child(rhs);
            let arithmetic = match op {
                BinOp::Add => Some("contract_add"),
                BinOp::Sub => Some("contract_sub"),
                BinOp::Mul => Some("contract_mul"),
                BinOp::Div => Some("contract_div"),
                BinOp::Rem => Some("contract_rem"),
                _ => None,
            };
            if let Some(method) = arithmetic {
                return format!("{math}::{method}({left}, {right})");
            }
            if matches!(op, BinOp::Shl | BinOp::Shr) {
                let method = if *op == BinOp::Shl { "shl" } else { "shr" };
                return format!(
                    "::core::primitive::i64::checked_{method}({left}, \
                     <::core::primitive::u32 as ::core::convert::TryFrom<::core::primitive::i64>>::try_from({right}).unwrap_or(64))\
                     .expect(\"shift amount must be from 0 to 63\")"
                );
            }
            let symbol = match op {
                BinOp::Eq => "==",
                BinOp::Ne => "!=",
                BinOp::Lt => "<",
                BinOp::Le => "<=",
                BinOp::Gt => ">",
                BinOp::Ge => ">=",
                BinOp::And => "&&",
                BinOp::Or => "||",
                BinOp::BitAnd => "&",
                BinOp::BitOr => "|",
                BinOp::BitXor => "^",
                _ => unreachable!("arithmetic handled above"),
            };
            format!("({left} {symbol} {right})")
        }
        _ => unreachable!("shared contract validation"),
    }
}

pub(super) fn emit_invariant_check(spec: &mikasa_syntax::invariants::Spec) -> String {
    let mut out = String::new();
    let math = "__mikasa_invariant_math";
    checked_math(&mut out, math);
    let bindings = spec
        .fields
        .iter()
        .map(|(field, _)| (field.clone(), format!("__mikasa_value.{field}")))
        .collect();
    let predicate = spec
        .predicates
        .iter()
        .map(|expr| emit_expr(expr, &bindings, "", "", math))
        .collect::<Vec<_>>()
        .join(" && ");
    out.push_str(&predicate);
    out
}
