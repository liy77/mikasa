//! File-local declarative Mikasa macros. This pass never executes source code.
//! It operates on lexer ranges, preserving trivia and literal contents.
#![forbid(unsafe_code)]
use crate::{
    ast::Span,
    expr::parse_macro_expr,
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    fmt,
    ops::Range,
};

const MAX_RULES: usize = 128;
const MAX_PARAMS: usize = 32;
const MAX_ARGS: usize = 256;
const MAX_DEPTH: usize = 32;
const MAX_NESTING: usize = 128;
const MAX_EXPANSIONS: usize = 1024;
const MAX_OUTPUT: usize = 8 * 1024 * 1024;
const MAX_TEMPLATE: usize = 65536;
const MAX_ARG_BYTES: usize = 65536;
const MAX_WORK: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacroError {
    pub span: Span,
    pub message: String,
}
impl fmt::Display for MacroError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "macro @ {}..{}: {}",
            self.span.start, self.span.end, self.message
        )
    }
}
impl std::error::Error for MacroError {}
fn span(r: Range<usize>) -> Span {
    Span::new(
        r.start.min(u32::MAX as usize) as u32,
        r.end.min(u32::MAX as usize) as u32,
    )
}
fn error(s: Span, m: impl Into<String>) -> MacroError {
    MacroError {
        span: s,
        message: m.into(),
    }
}

/// A source map maps generated text to its invoking source range, and copies
/// untouched text byte-for-byte. ASTs still use the expanded source.
#[derive(Debug, Clone)]
pub struct Expansion<'a> {
    pub source: Cow<'a, str>,
    segments: Vec<Segment>,
}
#[derive(Debug, Clone)]
struct Segment {
    out: Range<usize>,
    original: Span,
    generated: bool,
}
impl Expansion<'_> {
    pub fn original_span(&self, s: Span) -> Span {
        if self.segments.is_empty() {
            return s;
        }
        let start = s.start as usize;
        let end = s.end as usize;
        let first = self
            .segments
            .iter()
            .find(|p| p.out.contains(&start))
            .or_else(|| self.segments.last());
        let last = self
            .segments
            .iter()
            .find(|p| p.out.contains(&end.saturating_sub(1)))
            .or(first);
        let map = |p: &Segment, pos: usize, is_end: bool| {
            if p.generated {
                if is_end {
                    p.original.end
                } else {
                    p.original.start
                }
            } else {
                p.original
                    .start
                    .saturating_add(pos.saturating_sub(p.out.start).min(p.out.len()) as u32)
            }
        };
        match (first, last) {
            (Some(a), Some(b)) => Span::new(
                map(a, start, false),
                map(b, end, true).max(map(a, start, false)),
            ),
            _ => s,
        }
    }
}
#[derive(Default)]
struct Output {
    source: String,
    segments: Vec<Segment>,
}
impl Output {
    fn push(&mut self, text: &str, origin: Span, generated: bool) -> Result<(), MacroError> {
        if self.source.len().saturating_add(text.len()) > MAX_OUTPUT {
            return Err(error(origin, "expanded source exceeds 8 MiB"));
        }
        if text.is_empty() {
            return Ok(());
        }
        let start = self.source.len();
        self.source.push_str(text);
        self.segments.push(Segment {
            out: start..self.source.len(),
            original: origin,
            generated,
        });
        Ok(())
    }
    fn append(&mut self, other: Output, origin: Span) -> Result<(), MacroError> {
        if self.source.len().saturating_add(other.source.len()) > MAX_OUTPUT {
            return Err(error(origin, "expanded source exceeds 8 MiB"));
        }
        let start = self.source.len();
        self.source.push_str(&other.source);
        self.segments
            .extend(other.segments.into_iter().map(|mut s| {
                s.out.start += start;
                s.out.end += start;
                s
            }));
        Ok(())
    }
}
#[derive(Clone)]
struct Tok<'a> {
    raw: &'a str,
    r: Range<usize>,
    kind: TokenKind,
}
fn lex(s: &str) -> Vec<Tok<'_>> {
    Tokenizer::source_tokens(s)
        .filter_map(|(t, r)| {
            if r.is_empty()
                || matches!(
                    t.kind,
                    TokenKind::Whitespace
                        | TokenKind::Comment
                        | TokenKind::DocComment
                        | TokenKind::Eof
                )
                || (t.kind == TokenKind::Newline && s.get(r.clone()) != Some(";"))
            {
                return None;
            }
            let raw = s.get(r.clone())?.trim();
            (!raw.is_empty()).then_some(Tok {
                raw,
                r,
                kind: t.kind,
            })
        })
        .collect()
}
fn closer(raw: &str) -> Option<&'static str> {
    match raw {
        "(" => Some(")"),
        "[" => Some("]"),
        "{" => Some("}"),
        _ => None,
    }
}
fn closing(raw: &str) -> bool {
    matches!(raw, ")" | "]" | "}")
}
fn valid_ident(s: &str) -> bool {
    !s.is_empty() && s.as_bytes()[0].is_ascii_alphabetic() || s.starts_with('_')
}
fn identifier(s: &str) -> bool {
    valid_ident(s)
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !matches!(
            s,
            "macro"
                | "macro_rules"
                | "func"
                | "fn"
                | "return"
                | "if"
                | "else"
                | "for"
                | "while"
                | "mut"
                | "const"
                | "struct"
                | "class"
                | "enum"
                | "true"
                | "false"
                | "let"
                | "import"
                | "from"
                | "pub"
                | "public"
                | "match"
                | "break"
                | "continue"
                | "repeat"
        )
}
fn close(ts: &[Tok], open: usize, origin: Span) -> Result<usize, MacroError> {
    let first = ts
        .get(open)
        .and_then(|t| closer(t.raw))
        .ok_or_else(|| error(origin, "expected opening delimiter"))?;
    let mut stack = vec![first];
    for (i, t) in ts.iter().enumerate().skip(open + 1) {
        if let Some(c) = closer(t.raw) {
            stack.push(c);
            if stack.len() > MAX_NESTING {
                return Err(error(origin, "macro delimiter nesting limit exceeded"));
            }
        } else if closing(t.raw) {
            if stack.pop() != Some(t.raw) {
                return Err(error(origin, "mismatched macro delimiter"));
            }
            if stack.is_empty() {
                return Ok(i);
            }
        }
    }
    Err(error(origin, "unterminated macro delimiter"))
}
fn args<'a>(
    source: &'a str,
    ts: &[Tok],
    open: usize,
    end: usize,
    origin: Span,
) -> Result<Vec<(&'a str, Range<usize>)>, MacroError> {
    let mut values = Vec::new();
    let mut first = ts[open].r.end;
    let mut i = open + 1;
    while i < end {
        if closer(ts[i].raw).is_some() {
            i = close(ts, i, origin)? + 1;
            continue;
        }
        if ts[i].raw == "," {
            let r = first..ts[i].r.start;
            let v = &source[r.clone()];
            if v.is_empty() || lex(v).is_empty() {
                return Err(error(origin, "empty macro argument"));
            }
            if values.len() >= MAX_ARGS || v.len() > MAX_ARG_BYTES {
                return Err(error(origin, "macro argument count or byte limit exceeded"));
            }
            values.push((v, r));
            first = ts[i].r.end;
        }
        i += 1;
    }
    let r = first..ts[end].r.start;
    let v = &source[r.clone()];
    if !lex(v).is_empty() {
        if values.len() >= MAX_ARGS || v.len() > MAX_ARG_BYTES {
            return Err(error(origin, "macro argument count or byte limit exceeded"));
        }
        values.push((v, r));
    }
    if values.len() > MAX_ARGS {
        return Err(error(origin, "macro argument limit exceeded"));
    }
    Ok(values)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Expr,
    Ident,
    Block,
    Tokens,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Param {
    name: String,
    kind: Kind,
    variadic: bool,
}
#[derive(Clone)]
struct Rule {
    params: Vec<Param>,
    body: String,
    body_start: usize,
    origin: Span,
}
struct Rules {
    by_name: BTreeMap<String, Vec<Rule>>,
    ranges: Vec<Range<usize>>,
}
fn legacy_macro_end(ts: &[Tok], i: usize) -> Option<usize> {
    if ts.get(i)?.raw != "macro_rules" || ts.get(i + 1)?.raw != "!" {
        return None;
    }
    let open = i + 3;
    close(ts, open, span(ts[i].r.clone()))
        .ok()
        .map(|end| end + 1)
}
fn parse_rules(source: &str) -> Result<Rules, MacroError> {
    let ts = lex(source);
    let mut rules = Rules {
        by_name: BTreeMap::new(),
        ranges: vec![],
    };
    let mut i = 0;
    let mut depth = 0usize;
    while i < ts.len() {
        if let Some(end) = legacy_macro_end(&ts, i) {
            i = end;
            continue;
        }
        if ts[i].raw != "macro" {
            if closer(ts[i].raw).is_some() {
                depth += 1;
            } else if closing(ts[i].raw) {
                depth = depth.saturating_sub(1);
            }
            i += 1;
            continue;
        }
        let origin = span(ts[i].r.clone());
        if depth != 0 {
            return Err(error(origin, "declare macros at file scope"));
        }
        if i > 0
            && (matches!(ts[i - 1].raw, "pub" | "public") || ts[i - 1].kind == TokenKind::Attribute)
        {
            return Err(error(origin,"macros are file-local; visibility and non-config attributes are not allowed on declarations"));
        }
        let name = ts
            .get(i + 1)
            .filter(|t| identifier(t.raw))
            .ok_or_else(|| error(origin, "expected macro name"))?;
        if ts.get(i + 2).map(|t| t.raw) != Some("(") {
            return Err(error(
                origin,
                "expected macro name(parameters) { template }",
            ));
        }
        let stop = close(&ts, i + 2, origin)?;
        let specs = args(source, &ts, i + 2, stop, origin)?;
        if specs.len() > MAX_PARAMS {
            return Err(error(origin, "too many macro parameters"));
        }
        let mut params = Vec::new();
        let mut names = HashSet::new();
        for (idx, (spec, r)) in specs.iter().enumerate() {
            let at = span(r.clone());
            let (name, kind) = spec
                .split_once(':')
                .ok_or_else(|| error(at, "expected name: expr, ident, block or tokens"))?;
            let name = name.trim();
            if !identifier(name) || !names.insert(name) {
                return Err(error(at, "invalid or duplicate macro parameter name"));
            }
            let kind = kind.trim();
            let variadic = kind.ends_with("...");
            let kind = match kind.strip_suffix("...").unwrap_or(kind).trim() {
                "expr" => Kind::Expr,
                "ident" => Kind::Ident,
                "block" => Kind::Block,
                "tokens" => Kind::Tokens,
                _ => {
                    return Err(error(
                        at,
                        "unknown macro parameter kind (expected expr, ident, block or tokens)",
                    ))
                }
            };
            if variadic && idx + 1 != specs.len() {
                return Err(error(at, "only the final macro parameter may be variadic"));
            }
            params.push(Param {
                name: name.into(),
                kind,
                variadic,
            });
        }
        if ts.get(stop + 1).map(|t| t.raw) != Some("{") {
            return Err(error(
                origin,
                "expected { template } after macro parameters",
            ));
        }
        let end = close(&ts, stop + 1, origin)?;
        let body = source[ts[stop + 1].r.end..ts[end].r.start].to_owned();
        if body.len() > MAX_TEMPLATE {
            return Err(error(origin, "macro template exceeds 64 KiB"));
        }
        let rule = Rule {
            params,
            body,
            body_start: ts[stop + 1].r.end,
            origin: span(ts[i].r.start..ts[end].r.end),
        };
        validate_template(&rule)?;
        let entry = rules.by_name.entry(name.raw.to_owned()).or_default();
        if entry.iter().any(|old| {
            old.params
                .iter()
                .map(|p| (p.kind, p.variadic))
                .eq(rule.params.iter().map(|p| (p.kind, p.variadic)))
        }) {
            return Err(error(
                origin,
                format!("duplicate macro rule for {}", name.raw),
            ));
        }
        entry.push(rule);
        let mut next = end + 1;
        if ts.get(next).is_some_and(|t| t.raw == ";") {
            next += 1;
        }
        rules.ranges.push(ts[i].r.start..ts[next - 1].r.end);
        if rules.ranges.len() > MAX_RULES {
            return Err(error(origin, "macro rule limit exceeded"));
        }
        i = next;
    }
    Ok(rules)
}
fn dollar<'a>(
    ts: &[Tok<'a>],
    i: usize,
    origin: Span,
) -> Result<(usize, bool, &'a str), MacroError> {
    let t = ts
        .get(i + 1)
        .ok_or_else(|| error(origin, "expected $parameter or $$local"))?;
    if t.r.start != ts[i].r.end {
        return Err(error(origin, "macro placeholder must not contain spaces"));
    }
    let fresh = t.raw == "$";
    let end = i + usize::from(fresh) + 1;
    let name = ts
        .get(end)
        .filter(|n| identifier(n.raw))
        .ok_or_else(|| error(origin, "expected identifier after $ or $$"))?;
    if fresh && name.r.start != t.r.end {
        return Err(error(
            origin,
            "macro fresh identifier must not contain spaces",
        ));
    }
    Ok((end, fresh, name.raw))
}
fn repeat<'a>(
    ts: &[Tok<'a>],
    i: usize,
    origin: Span,
) -> Result<Option<(usize, usize, &'a str)>, MacroError> {
    if ts.get(i).is_none_or(|t| t.raw != "repeat") || ts.get(i + 1).is_none_or(|t| t.raw != "(") {
        return Ok(None);
    }
    let stop = close(ts, i + 1, origin)?;
    if stop != i + 3 || !identifier(ts[i + 2].raw) || ts.get(stop + 1).is_none_or(|t| t.raw != "{")
    {
        return Err(error(
            origin,
            "template repetition syntax is repeat(variadic_parameter) { ... }",
        ));
    }
    let end = close(ts, stop + 1, origin)?;
    Ok(Some((stop + 1, end, ts[i + 2].raw)))
}
fn validate_template(rule: &Rule) -> Result<(), MacroError> {
    let ts = lex(&rule.body);
    let mut i = 0;
    while i < ts.len() {
        if ts[i].raw == "macro" || ts[i].raw == "macro_rules" {
            return Err(error(
                rule.origin,
                "macro templates cannot declare additional macros",
            ));
        }
        if ts[i].raw == "$" {
            let at = span(rule.body_start + ts[i].r.start..rule.body_start + ts[i].r.end);
            let (end, fresh, name) = dollar(&ts, i, at)?;
            if !fresh && !rule.params.iter().any(|p| p.name == name) {
                return Err(error(
                    span(rule.body_start + ts[i].r.start..rule.body_start + ts[end].r.end),
                    format!("unknown macro parameter ${name}"),
                ));
            }
            i = end + 1;
            continue;
        }
        if let Some((_, _, name)) = repeat(&ts, i, rule.origin)? {
            if !rule.params.iter().any(|p| p.name == name && p.variadic) {
                return Err(error(rule.origin, "repeat requires the variadic parameter"));
            }
        }
        i += 1;
    }
    Ok(())
}
fn matches_kind(kind: Kind, s: &str) -> bool {
    let ts = lex(s);
    match kind {
        Kind::Tokens => !ts.is_empty(),
        Kind::Ident => {
            ts.len() == 1
                && identifier(ts[0].raw)
                && matches!(
                    ts[0].kind,
                    TokenKind::Identifier | TokenKind::Param | TokenKind::ModuleVar
                )
        }
        Kind::Block => {
            ts.first().is_some_and(|t| t.raw == "{")
                && close(&ts, 0, span(0..s.len())).ok() == Some(ts.len() - 1)
        }
        Kind::Expr => {
            let tokens = Tokenizer::source_tokens(s)
                .filter_map(|(t, r)| {
                    (!r.is_empty()
                        && !matches!(
                            t.kind,
                            TokenKind::Whitespace
                                | TokenKind::Comment
                                | TokenKind::DocComment
                                | TokenKind::Eof
                                | TokenKind::Newline
                        ))
                    .then_some(t)
                })
                .collect::<Vec<_>>();
            !tokens.is_empty() && parse_macro_expr(&tokens).is_ok()
        }
    }
}
fn select<'a>(
    rules: &'a [Rule],
    values: &[String],
    name: &str,
    origin: Span,
) -> Result<&'a Rule, MacroError> {
    let mut found = Vec::new();
    for rule in rules {
        let fixed = rule.params.len() - usize::from(rule.params.last().is_some_and(|p| p.variadic));
        let var = rule.params.last().is_some_and(|p| p.variadic);
        if values.len() < fixed || (!var && values.len() != fixed) {
            continue;
        }
        if !values.iter().enumerate().all(|(i, v)| {
            matches_kind(
                rule.params[i.min(rule.params.len().saturating_sub(1))].kind,
                v,
            )
        }) {
            continue;
        }
        // Prefer fixed arity, then more constrained argument kinds.
        let score = (
            usize::from(!var),
            rule.params
                .iter()
                .map(|p| match p.kind {
                    Kind::Ident | Kind::Block => 2,
                    Kind::Expr => 1,
                    Kind::Tokens => 0,
                })
                .sum::<usize>(),
        );
        found.push((score, rule));
    }
    found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    match found.as_slice() {
        [] => Err(error(
            origin,
            format!(
                "no rule of macro {name}! matches {} argument(s)",
                values.len()
            ),
        )),
        [(score, _), (next, _), ..] if score == next => {
            Err(error(origin, format!("ambiguous macro invocation {name}!")))
        }
        [(_, rule), ..] => Ok(*rule),
    }
}
struct Engine {
    rules: BTreeMap<String, Vec<Rule>>,
    used: HashSet<String>,
    next: usize,
    expanded: usize,
    work: usize,
    prefix: u64,
}
impl Engine {
    fn fresh(&mut self, name: &str, locals: &mut HashMap<String, String>) -> String {
        if let Some(id) = locals.get(name) {
            return id.clone();
        }
        loop {
            self.next += 1;
            let id = format!("__mika_macro_{:x}_{}_{}", self.prefix, self.next, name);
            if self.used.insert(id.clone()) {
                locals.insert(name.to_owned(), id.clone());
                return id;
            }
        }
    }
    fn render(
        &mut self,
        body: &str,
        bindings: &HashMap<String, (Kind, Vec<String>)>,
        locals: &mut HashMap<String, String>,
        repeated: Option<(&str, &str)>,
        origin: Span,
    ) -> Result<String, MacroError> {
        let ts = lex(body);
        let mut output = String::new();
        let mut written = 0;
        let mut i = 0;
        while i < ts.len() {
            if ts[i].raw == "$" {
                let (end, fresh, name) = dollar(&ts, i, origin)?;
                output.push_str(&body[written..ts[i].r.start]);
                if fresh {
                    output.push_str(&self.fresh(name, locals));
                } else {
                    let (kind, values) = bindings
                        .get(name)
                        .ok_or_else(|| error(origin, format!("unknown macro parameter ${name}")))?;
                    let splice = |out: &mut String, value: &str| -> Result<(), MacroError> {
                        if out.len().saturating_add(value.len()).saturating_add(2) > MAX_OUTPUT {
                            return Err(error(origin, "macro splice exceeds output limit"));
                        }
                        if *kind == Kind::Expr {
                            out.push('(');
                            out.push_str(value);
                            out.push(')');
                        } else {
                            out.push_str(value);
                        }
                        Ok(())
                    };
                    if let Some((n, v)) = repeated.filter(|(n, _)| *n == name) {
                        let _ = n;
                        splice(&mut output, v)?;
                    } else {
                        for (idx, v) in values.iter().enumerate() {
                            if idx != 0 {
                                output.push_str(", ");
                            }
                            splice(&mut output, v)?;
                        }
                    }
                }
                written = ts[end].r.end;
                i = end + 1;
            } else if let Some((open, end, name)) = repeat(&ts, i, origin)? {
                if repeated.is_some() {
                    return Err(error(origin, "nested macro repetitions are not supported"));
                }
                output.push_str(&body[written..ts[i].r.start]);
                let (_, values) = bindings
                    .get(name)
                    .ok_or_else(|| error(origin, "unknown repetition parameter"))?;
                for value in values {
                    let mut iteration_locals = locals.clone();
                    let part = self.render(
                        &body[ts[open].r.end..ts[end].r.start],
                        bindings,
                        &mut iteration_locals,
                        Some((name, value)),
                        origin,
                    )?;
                    if output.len().saturating_add(part.len()) > MAX_OUTPUT {
                        return Err(error(origin, "macro repetition exceeds output limit"));
                    }
                    output.push_str(&part);
                    output.push('\n');
                }
                written = ts[end].r.end;
                i = end + 1;
            } else {
                i += 1;
            }
            if output.len() > MAX_OUTPUT {
                return Err(error(
                    origin,
                    "macro template expansion exceeds output limit",
                ));
            }
        }
        output.push_str(&body[written..]);
        if output.len() > MAX_OUTPUT {
            return Err(error(
                origin,
                "macro template expansion exceeds output limit",
            ));
        }
        Ok(output)
    }
    fn expand(
        &mut self,
        text: &str,
        forced: Option<Span>,
        base: usize,
        depth: usize,
    ) -> Result<Output, MacroError> {
        let origin = |r: Range<usize>| forced.unwrap_or_else(|| span(base + r.start..base + r.end));
        if depth > MAX_DEPTH {
            return Err(error(
                origin(0..text.len()),
                "macro recursion limit exceeded (32)",
            ));
        }
        let ts = lex(text);
        let mut out = Output::default();
        let mut written = 0;
        let mut i = 0;
        while i < ts.len() {
            if let Some(end) = legacy_macro_end(&ts, i) {
                i = end;
                continue;
            }
            let name = ts[i].raw;
            if !self.rules.contains_key(name)
                || i > 0 && matches!(ts[i - 1].raw, "." | "::" | "?.")
                || ts.get(i + 1).is_none_or(|t| t.raw != "!")
                || ts.get(i + 2).is_none_or(|t| t.raw != "(")
            {
                i += 1;
                continue;
            }
            let call_start = ts[i].r.start;
            let marker = origin(call_start..ts[i].r.end);
            let close = close(&ts, i + 2, marker)?;
            let call_end = ts[close].r.end;
            let call = origin(call_start..call_end);
            self.expanded += 1;
            if self.expanded > MAX_EXPANSIONS {
                return Err(error(call, "macro invocation limit exceeded (1024)"));
            }
            let mut values = Vec::new();
            let mut total = 0usize;
            for (arg, r) in args(text, &ts, i + 2, close, call)? {
                let value = self.expand(arg, forced, base + r.start, depth + 1)?.source;
                total = total.saturating_add(value.len());
                if total > MAX_OUTPUT {
                    return Err(error(call, "expanded arguments exceed 8 MiB"));
                }
                values.push(value);
            }
            let rule = select(&self.rules[name], &values, name, call)?.clone();
            let mut bindings = HashMap::new();
            for (idx, p) in rule.params.iter().enumerate() {
                let vs = if p.variadic {
                    values[idx..].to_vec()
                } else {
                    vec![values[idx].clone()]
                };
                bindings.insert(p.name.clone(), (p.kind, vs));
            }
            let rendered = self.render(&rule.body, &bindings, &mut HashMap::new(), None, call)?;
            self.work = self.work.saturating_add(rendered.len());
            if self.work > MAX_WORK {
                return Err(error(call, "macro expansion work limit exceeded (32 MiB)"));
            }
            let expanded = self
                .expand(&rendered, Some(call), 0, depth + 1)
                .map_err(|mut e| {
                    if !e.message.contains(" while expanding ") {
                        e.message.push_str(&format!(" while expanding {name}!"));
                    }
                    e
                })?;
            out.push(
                &text[written..call_start],
                origin(written..call_start),
                forced.is_some(),
            )?;
            out.append(expanded, call)?;
            written = call_end;
            i = close + 1;
        }
        out.push(
            &text[written..],
            origin(written..text.len()),
            forced.is_some(),
        )?;
        Ok(out)
    }
}
/// Expand source-defined macros, leaving existing macro calls, comments and
/// literal contents untouched. Must run after target filtering and before
/// comptime/capability checking. Definitions are visible throughout one file.
/// The built-in `cat!` macro is expanded afterwards unless the file defines `cat`.
pub fn expand_source(source: &str) -> Result<Expansion<'_>, MacroError> {
    let ruled = expand_rules(source)?;
    if defines_cat(source)? {
        return Ok(ruled);
    }
    expand_builtin_cat(ruled)
}

fn defines_cat(source: &str) -> Result<bool, MacroError> {
    if !source.contains("macro") {
        return Ok(false);
    }
    Ok(parse_rules(source)?.by_name.contains_key("cat"))
}

fn expand_rules(source: &str) -> Result<Expansion<'_>, MacroError> {
    if !source.contains("macro") {
        return Ok(Expansion {
            source: Cow::Borrowed(source),
            segments: vec![],
        });
    }
    let rules = parse_rules(source)?;
    if rules.ranges.is_empty() {
        return Ok(Expansion {
            source: Cow::Borrowed(source),
            segments: vec![],
        });
    }
    if source.len() > MAX_OUTPUT {
        return Err(error(span(0..source.len()), "macro source exceeds 8 MiB"));
    }
    let mut bytes = source.as_bytes().to_vec();
    for r in rules.ranges {
        for b in &mut bytes[r] {
            if !matches!(*b, b'\n' | b'\r') {
                *b = b' ';
            }
        }
    }
    let masked = String::from_utf8(bytes).expect("mask preserves UTF-8");
    let mut hash = 0xcbf29ce484222325u64;
    for b in source.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let used = lex(source)
        .into_iter()
        .filter(|t| identifier(t.raw))
        .map(|t| t.raw.to_owned())
        .collect();
    let output = Engine {
        rules: rules.by_name,
        used,
        next: 0,
        expanded: 0,
        work: 0,
        prefix: hash,
    }
    .expand(&masked, None, 0, 0)?;
    Ok(Expansion {
        source: Cow::Owned(output.source),
        segments: output.segments,
    })
}

fn expand_builtin_cat(input: Expansion<'_>) -> Result<Expansion<'_>, MacroError> {
    if !input.source.contains("cat!") {
        return Ok(input);
    }
    let mut calls = 0usize;
    let output = expand_cat_text(&input.source, &mut calls, 0)?;
    if output.source == input.source.as_ref() {
        return Ok(input);
    }
    let segments = output
        .segments
        .into_iter()
        .map(|segment| Segment {
            out: segment.out,
            original: input.original_span(segment.original),
            generated: segment.generated,
        })
        .collect();
    Ok(Expansion {
        source: Cow::Owned(output.source),
        segments,
    })
}

fn expand_cat_text(text: &str, calls: &mut usize, depth: usize) -> Result<Output, MacroError> {
    if depth > MAX_DEPTH {
        return Err(error(
            span(0..text.len()),
            "macro recursion limit exceeded (32)",
        ));
    }
    let ts = lex(text);
    let mut out = Output::default();
    let mut written = 0;
    let mut i = 0;
    while i < ts.len() {
        let name = ts[i].raw;
        if name != "cat"
            || i > 0 && matches!(ts[i - 1].raw, "." | "::" | "?.")
            || ts.get(i + 1).is_none_or(|t| t.raw != "!")
            || ts.get(i + 2).is_none_or(|t| t.raw != "(")
        {
            i += 1;
            continue;
        }
        let call_start = ts[i].r.start;
        let marker = span(call_start..ts[i].r.end);
        let close_at = close(&ts, i + 2, marker)?;
        let call_end = ts[close_at].r.end;
        let call = span(call_start..call_end);
        *calls += 1;
        if *calls > MAX_EXPANSIONS {
            return Err(error(call, "macro invocation limit exceeded (1024)"));
        }
        let mut values = Vec::new();
        for (arg, _) in args(text, &ts, i + 2, close_at, call)? {
            let expanded = expand_cat_text(arg, calls, depth + 1)?;
            values.push(expanded.source);
        }
        let rendered = fold_cat(&values);
        out.push(&text[written..call_start], span(written..call_start), false)?;
        out.push(&rendered, call, true)?;
        written = call_end;
        i = close_at + 1;
    }
    out.push(&text[written..], span(written..text.len()), false)?;
    Ok(out)
}

fn fold_cat(values: &[String]) -> String {
    let Some((first, rest)) = values.split_first() else {
        return "\"\"".into();
    };
    let mut joined = format!("({})", first.trim());
    for value in rest {
        joined = format!("({joined} + ({}))", value.trim());
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_rules_nested_calls_and_repetition() {
        let source = r#"
macro add(a: expr, b: expr) { $a + $b }
macro twice(a: expr) { add!($a,$a) }
macro emit(name: ident, body: block) { func int $name() $body }
macro print_each(values: expr...) { repeat(values) { println($values) } }
macro choose(x: expr) { $x }
macro choose(x: expr, y: expr) { add!($x,$y) }
emit!(answer,{ return choose!(twice!(2),3) })
func main() {
    print_each!(answer(), (3+4), 8)
    print_each!()
}
"#;
        let out = expand_source(source).unwrap();
        assert!(out.source.contains("func int answer()"));
        assert!(out.source.contains("println((answer()))"));
        assert!(!out.source.contains("add!("));
        let p = crate::program::parse_program(&out.source);
        assert!(p.errors.is_empty(), "{:?}\n{}", p.errors, out.source);
    }
    #[test]
    fn fresh_bindings_are_deterministic_and_distinct() {
        let s = r#"
macro into(target: ident, value: expr) {
    mut $$tmp = $value
    $target = $$tmp + 1
}
func main() {
    mut tmp = 42
    mut x = 0
    into!(x,3)
    into!(x,x)
    println(tmp)
}
"#;
        let a = expand_source(s).unwrap();
        let b = expand_source(s).unwrap();
        assert_eq!(a.source, b.source);
        let names = lex(&a.source)
            .into_iter()
            .filter(|t| t.raw.starts_with("__mika_macro_"))
            .map(|t| t.raw.to_owned())
            .collect::<Vec<_>>();
        assert_eq!(names.len(), 4, "{}", a.source);
        assert_eq!(names[0], names[1]);
        assert_eq!(names[2], names[3]);
        assert_ne!(names[0], names[2]);
        let generated = a.source.find(&names[0]).unwrap();
        let original = a.original_span(span(generated..generated + names[0].len()));
        assert_eq!(
            &s[original.start as usize..original.end as usize],
            "into!(x,3)"
        );
        let p = crate::program::parse_program(&a.source);
        assert!(p.errors.is_empty(), "{:?}\n{}", p.errors, a.source);
    }
    #[test]
    fn literals_comments_unknown_and_legacy_macros_are_not_rewritten() {
        let s = r#"
macro id(x: tokens) { $x }
macro_rules! rust_rule { ($x:expr)=>{ id!($x) }; }
func main(){
    println("id!(99) and macro ignored")
    // id!(99)
    /* id!(99) */
    rust_rule!(id!(7))
    #[derive(Debug)]
    id!(println(10))
}
"#;
        let out = expand_source(s).unwrap().source;
        assert!(
            out.contains("macro_rules! rust_rule { ($x:expr)=>{ id!($x) }; }"),
            "{out}"
        );
        assert!(out.contains("\"id!(99) and macro ignored\""));
        assert!(out.contains("// id!(99)"));
        assert!(out.contains("/* id!(99) */"));
        assert!(out.contains("#[derive(Debug)]"));
        assert!(
            out.split_whitespace()
                .collect::<String>()
                .contains("rust_rule!(7)"),
            "{out}"
        );
    }
    #[test]
    fn malformed_calls_report_original_range() {
        let s = "macro only(x: ident) { $x }\nfunc main(){ only!(1+2) }";
        let e = expand_source(s).unwrap_err();
        assert_eq!(&s[e.span.start as usize..e.span.end as usize], "only!(1+2)");
        assert!(e.message.contains("no rule"));
        assert!(expand_source("macro f(a: expr) {$unknown}")
            .unwrap_err()
            .message
            .contains("unknown macro parameter"));
        assert!(expand_source("macro f(a: expr..., b: expr) {$a}")
            .unwrap_err()
            .message
            .contains("final"));
        assert!(expand_source("macro f(x: expr) { f!($x) }\nf!(1)")
            .unwrap_err()
            .message
            .contains("recursion limit"));
        assert!(expand_source("macro f(a: tokens) { $a }\nf!([1,2))")
            .unwrap_err()
            .message
            .contains("mismatched"));
    }
    #[test]
    fn fixed_arity_preferred_and_variadics_forward() {
        let s = r#"
macro call(xs: expr...) { println($xs) }
macro select(x: expr) { 1 }
macro select(xs: expr...) { 2 }
func main(){ call!(select!(3), select!(4,5)) }
"#;
        let text = expand_source(s).unwrap().source;
        assert!(text.contains("1"));
        assert!(text.contains("2"));
        assert!(!text.contains("select!("));
    }

    #[test]
    fn real_example_expands_parses_and_comptime_lowers() {
        let source = include_str!("../../../examples/native/declarative_macros.mika");
        let expansion = expand_source(source).unwrap();
        let lowered = crate::comptime::lower_source(&expansion.source).unwrap();
        let program = crate::program::parse_program(&lowered);
        assert!(
            program.errors.is_empty(),
            "{:?}\n{}",
            program.errors,
            lowered
        );
        assert!(
            !lowered.contains("comptime(") && lowered.contains("21"),
            "{lowered}"
        );
        assert!(!lowered.contains("accumulate!("));
    }

    #[test]
    fn target_selection_and_generated_config_and_needs_are_checked() {
        use crate::config::{filter_source, ConfigTarget};
        let s = r#"
#[config(backend = "vm")]
macro value() { 42 }
#[config(not(backend = "vm"))]
macro value() { $undefined }
macro emit() {
    #[config(backend = "vm")]
    func int result() { return value!() }
    #[config(not(backend = "vm"))]
    func int unwanted() { return 0 }
}
emit!()
func main() { println(result()) }
"#;
        let t = ConfigTarget::host("vm");
        let source = filter_source(s, t).unwrap();
        let expanded = expand_source(&source).unwrap();
        let selected = filter_source(&expanded.source, t).unwrap();
        let parsed = crate::program::parse_program(&selected);
        assert!(
            parsed.errors.is_empty(),
            "{:?}\n{}",
            parsed.errors,
            selected
        );
        assert!(selected.contains("return  42") || selected.contains("42"));
        assert!(!selected.contains("unwanted"));
        let effect = r#"
macro effect() { println(42) }
#[needs()]
func main() { effect!() }
"#;
        assert!(crate::capabilities::prepare_source(effect).is_err());
        let effect_generated = r#"
macro declare() { #[needs()] func main() { println(42) } }
declare!()
"#;
        assert!(crate::capabilities::prepare_source(effect_generated).is_err());
    }

    #[test]
    fn line_comment_and_argument_spans_survive_nested_expansion() {
        let s="macro val(x:expr) {$x}\nmacro outer(x:expr) {$x}\nfunc main(){ println(outer!(val!(7 // comment\n))) }";
        let out = expand_source(s).unwrap();
        assert!(out.source.contains("// comment\n"));
        let p = crate::program::parse_program(&out.source);
        assert!(p.errors.is_empty(), "{:?}\n{}", p.errors, out.source);
        let invalid = "macro a(x:ident){$x}\nmacro b(x:tokens){$x}\nfunc main(){ b!(a!(7)) }";
        let e = expand_source(invalid).unwrap_err();
        assert_eq!(
            &invalid[e.span.start as usize..e.span.end as usize],
            "a!(7)"
        );
    }

    #[test]
    fn ambiguous_rule_and_nested_repeat_are_diagnostic() {
        let s = "macro f(a:expr,b:tokens){1}\nmacro f(a:tokens,b:expr){2}\nf!(1,2)";
        assert!(expand_source(s).unwrap_err().message.contains("ambiguous"));
        let s = "macro f(a:expr...){repeat(a){repeat(a){println($a)}}}\nf!(1)";
        assert!(expand_source(s).unwrap_err().message.contains("nested"));
    }

    #[test]
    fn builtin_cat_joins_any_number_of_parts() {
        let out =
            expand_source("func main() { println(cat!(\"a\", \"b\", \"c\", cat!(\"d\", \"e\"))) }")
                .unwrap();
        assert!(out.source.contains("(((\"a\") + (\"b\")) + (\"c\"))"));
        assert!(out.source.contains("((\"d\") + (\"e\"))"));
        assert!(!out.source.contains("cat!"));
        let kept =
            expand_source("macro cat(x: expr) { $x }\nfunc main() { println(cat!(1)) }").unwrap();
        assert!(kept.source.contains("println((1))") || kept.source.contains("(1)"));
        assert!(!kept.source.contains(" + "));
    }
}
