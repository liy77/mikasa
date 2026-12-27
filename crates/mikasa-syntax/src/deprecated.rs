//! Source-only deprecation annotations. Metadata never changes runtime layout.
//! Diagnostics use the parsed expression tree and lexical bindings, not text matching.
use crate::{
    ast::Span,
    expr::{Block, Expr, ExprKind as E, Literal, Pattern, Stmt, StrPart, Type},
    program::{self, ClassMember, ImportKind, Item, Program},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
#[derive(Clone, Debug)]
pub struct Error {
    pub span: Span,
    pub message: String,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}..{}: {}",
            self.span.start, self.span.end, self.message
        )
    }
}
#[derive(Clone, Debug)]
pub struct Warning {
    pub span: Span,
    pub message: String,
}
#[derive(Clone, Debug)]
struct Ann {
    span: Span,
    target: u32,
    note: String,
}
#[derive(Clone, Debug, Default)]
struct Symbol {
    note: Option<String>,
    ty: Option<Type>,
}
#[derive(Clone, Debug, Default)]
struct Record {
    members: BTreeMap<String, Symbol>,
}
#[derive(Clone, Debug, Default)]
struct Catalog {
    names: BTreeMap<String, Symbol>,
    records: BTreeMap<String, Record>,
    aliases: BTreeMap<String, String>,
    locals: BTreeMap<u32, String>,
}
type Tokens = Vec<(crate::tokenizer::tokens::Token, std::ops::Range<usize>)>;
fn tokens(s: &str) -> Tokens {
    Tokenizer::source_tokens(s)
        .filter(|(t, r)| {
            r.start < r.end
                && !matches!(
                    t.kind,
                    TokenKind::Whitespace
                        | TokenKind::Comment
                        | TokenKind::DocComment
                        | TokenKind::Newline
                        | TokenKind::Eof
                )
        })
        .collect()
}
fn error(span: Span, message: impl Into<String>) -> Error {
    Error {
        span,
        message: message.into(),
    }
}
fn scan(s: &str) -> Result<(Cow<'_, str>, Vec<Ann>), Error> {
    if !s.contains("@deprecated") {
        return Ok((Cow::Borrowed(s), vec![]));
    }
    let ts = tokens(s);
    let mut annotations = Vec::new();
    let mut i = 0;
    let v = |j: usize| ts.get(j).map(|(t, _)| t.value.as_str());
    while i < ts.len() {
        if ts[i].0.kind != TokenKind::AtIdent || v(i) != Some("@deprecated") {
            i += 1;
            continue;
        }
        let start = ts[i].1.start as u32;
        let mut end = ts[i].1.end as u32;
        let mut note = String::new();
        i += 1;
        if v(i) == Some("(") {
            i += 1;
            if v(i) != Some(")") {
                let Some((t, r)) = ts.get(i) else {
                    return Err(error(
                        Span::new(start, end),
                        "@deprecated expects an optional string literal",
                    ));
                };
                if t.kind != TokenKind::String {
                    return Err(error(
                        Span::new(start, r.end as u32),
                        "@deprecated message must be a string literal",
                    ));
                }
                let raw = s[r.clone()].trim();
                let (literal, errors) = crate::expr::parse_expr(raw);
                let Some(Expr {
                    kind: E::Literal(Literal::Str(template)),
                    ..
                }) = literal
                else {
                    return Err(error(
                        Span::new(start, r.end as u32),
                        "invalid @deprecated string literal",
                    ));
                };
                if !errors.is_empty() {
                    return Err(error(
                        Span::new(start, r.end as u32),
                        "invalid @deprecated string literal",
                    ));
                }
                for part in template.parts {
                    match part {
                        StrPart::Lit(s) => note.push_str(&s),
                        _ => {
                            return Err(error(
                                Span::new(start, r.end as u32),
                                "@deprecated message cannot interpolate expressions",
                            ))
                        }
                    }
                }
                if note.len() > 4096 || note.chars().any(|c| c.is_control()) {
                    return Err(error(
                        Span::new(start, r.end as u32),
                        "@deprecated message must be a single line of at most 4096 bytes",
                    ));
                }
                i += 1;
            }
            if v(i) != Some(")") {
                return Err(error(
                    Span::new(start, end),
                    "@deprecated expects zero or one string argument",
                ));
            }
            end = ts[i].1.end as u32;
            i += 1;
        }
        let mut j = i;
        // The usual declaration prefixes precede the actual named AST node.
        while let Some((t, _)) = ts.get(j) {
            if matches!(t.value.as_str(), "public" | "pub" | "private") {
                j += 1;
                if v(j) == Some("(") && v(j + 1) == Some("crate") && v(j + 2) == Some(")") {
                    j += 3
                }
            } else if matches!(
                t.value.as_str(),
                "unsafe" | "async" | "static" | "codable" | "const"
            ) {
                // const is a binding declaration itself on some profiles.
                if t.value == "const" {
                    break;
                }
                j += 1;
            } else if t.kind == TokenKind::Attribute {
                j += 1
            } else {
                break;
            }
        }
        let target = ts
            .get(j)
            .map(|(_, r)| r.start as u32)
            .ok_or_else(|| error(Span::new(start, end), "@deprecated requires a declaration"))?;
        annotations.push(Ann {
            span: Span::new(start, end),
            target,
            note,
        });
    }
    if annotations.is_empty() {
        return Ok((Cow::Borrowed(s), annotations));
    }
    let mut out = s.as_bytes().to_vec();
    for a in &annotations {
        for b in &mut out[a.span.start as usize..a.span.end as usize] {
            if !matches!(*b, b'\r' | b'\n') {
                *b = b' '
            }
        }
    }
    Ok((Cow::Owned(String::from_utf8(out).unwrap()), annotations))
}
fn parse_raw(s: &str) -> Program {
    let ts = Tokenizer::source_tokens(s)
        .map(|(mut t, r)| {
            if let Some(l) = &mut t.location_data {
                l.range = (r.start, r.end)
            }
            t
        })
        .collect();
    program::parse_tokenized(s, ts)
}
fn import_names(kind: &ImportKind) -> Vec<String> {
    match kind {
        ImportKind::Items(names) => names.clone(),
        ImportKind::AliasedItems(b) => b.iter().map(|b| b.local().to_owned()).collect(),
        ImportKind::Alias(a) => vec![a.clone()],
        _ => vec![],
    }
}
fn symbol(note: Option<String>, ty: Option<Type>) -> Symbol {
    Symbol { note, ty }
}
fn take_note(anns: &mut BTreeMap<u32, Ann>, span: Span) -> Option<String> {
    anns.remove(&span.start).map(|a| a.note)
}
fn named_type(name: &str) -> Type {
    Type::Named(name.to_owned(), vec![])
}
fn collect_nested(
    items: &[Item],
    anns: &mut BTreeMap<u32, Ann>,
    locals: &mut BTreeMap<u32, String>,
) {
    fn bind(span: Span, anns: &mut BTreeMap<u32, Ann>, locals: &mut BTreeMap<u32, String>) {
        if let Some(note) = take_note(anns, span) {
            locals.insert(span.start, note);
        }
    }
    fn expr(e: &Expr, a: &mut BTreeMap<u32, Ann>, l: &mut BTreeMap<u32, String>) {
        match &e.kind {
            E::Block(b) => block(b, a, l),
            E::Member { base, .. } => expr(base, a, l),
            E::Call { callee, args, .. } => {
                expr(callee, a, l);
                for x in args {
                    expr(x, a, l)
                }
            }
            E::Index { base, index } => {
                expr(base, a, l);
                expr(index, a, l)
            }
            E::Unary { expr: e, .. } | E::Cast { expr: e, .. } | E::Try { expr: e } => {
                expr(e, a, l)
            }
            E::Binary { lhs, rhs, .. } | E::NullCoalesce { lhs, rhs } => {
                expr(lhs, a, l);
                expr(rhs, a, l)
            }
            E::Range { start, end, .. } => {
                expr(start, a, l);
                expr(end, a, l)
            }
            E::Assign { target, value, .. } => {
                expr(target, a, l);
                expr(value, a, l)
            }
            E::Ternary { cond, then, els } => {
                expr(cond, a, l);
                expr(then, a, l);
                expr(els, a, l)
            }
            E::If { cond, then, els } => {
                expr(cond, a, l);
                expr(then, a, l);
                if let Some(x) = els {
                    expr(x, a, l)
                }
            }
            E::Match { scrutinee, arms } => {
                expr(scrutinee, a, l);
                for arm in arms {
                    if let Some(g) = &arm.guard {
                        expr(g, a, l)
                    }
                    expr(&arm.body, a, l)
                }
            }
            E::Closure { body, .. } => expr(body, a, l),
            E::Array(xs) | E::Tuple(xs) => {
                for x in xs {
                    expr(x, a, l)
                }
            }
            E::StructLit { fields, spread, .. } => {
                for (_, x) in fields {
                    expr(x, a, l)
                }
                if let Some(x) = spread {
                    expr(x, a, l)
                }
            }
            _ => {}
        }
    }
    fn stmt(s: &Stmt, a: &mut BTreeMap<u32, Ann>, l: &mut BTreeMap<u32, String>) {
        match s {
            Stmt::Let { span, value, .. } => {
                bind(*span, a, l);
                if let Some(e) = value {
                    expr(e, a, l)
                }
            }
            Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
                if let Some(e) = value {
                    expr(e, a, l)
                }
            }
            Stmt::Expr(e) | Stmt::IncDec { target: e, .. } => expr(e, a, l),
            Stmt::If {
                cond, then, els, ..
            } => {
                expr(cond, a, l);
                block(then, a, l);
                if let Some(s) = els {
                    stmt(s, a, l)
                }
            }
            Stmt::While { cond, body, .. } => {
                expr(cond, a, l);
                block(body, a, l)
            }
            Stmt::For { iter, body, .. } => {
                expr(iter, a, l);
                block(body, a, l)
            }
            Stmt::Guard { cond, els, .. } => {
                expr(cond, a, l);
                block(els, a, l)
            }
            Stmt::Unsafe { body, .. }
            | Stmt::Loop { body, .. }
            | Stmt::Defer { body, .. }
            | Stmt::BlockStmt(body) => block(body, a, l),
            _ => {}
        }
    }
    fn block(b: &Block, a: &mut BTreeMap<u32, Ann>, l: &mut BTreeMap<u32, String>) {
        for s in &b.stmts {
            stmt(s, a, l)
        }
        if let Some(e) = &b.tail {
            expr(e, a, l)
        }
    }
    fn function(
        params: &[crate::program::Param],
        body: &Block,
        a: &mut BTreeMap<u32, Ann>,
        l: &mut BTreeMap<u32, String>,
    ) {
        for p in params {
            bind(p.span, a, l)
        }
        block(body, a, l)
    }
    for item in items {
        match item {
            Item::Function { params, body, .. } | Item::GenericFunction { params, body, .. } => {
                function(params, body, anns, locals)
            }
            Item::Class { members, .. } => {
                for m in members {
                    match m {
                        ClassMember::Method { params, body, .. }
                        | ClassMember::Constructor { params, body, .. } => {
                            function(params, body, anns, locals)
                        }
                        _ => {}
                    }
                }
            }
            Item::Impl { items, .. } | Item::Trait { items, .. } => {
                collect_nested(items, anns, locals)
            }
            Item::Test { body, .. } => block(body, anns, locals),
            _ => {}
        }
    }
}
fn collect(p: &Program, anns: &mut BTreeMap<u32, Ann>) -> Catalog {
    let mut cat = Catalog::default();
    let ts = tokens(&p.source);
    for item in &p.items {
        match item {
            Item::Function {
                name,
                return_type,
                span,
                ..
            }
            | Item::GenericFunction {
                name,
                return_type,
                span,
                ..
            } => {
                cat.names.insert(
                    name.clone(),
                    symbol(take_note(anns, *span), return_type.clone()),
                );
            }
            Item::Struct {
                name, fields, span, ..
            } => {
                cat.names.insert(
                    name.clone(),
                    symbol(take_note(anns, *span), Some(named_type(name))),
                );
                let r = cat.records.entry(name.clone()).or_default();
                for f in fields {
                    r.members.insert(
                        f.name.clone(),
                        symbol(take_note(anns, f.span), f.ty.clone()),
                    );
                }
            }
            Item::Class {
                name,
                members,
                span,
                ..
            } => {
                cat.names.insert(
                    name.clone(),
                    symbol(take_note(anns, *span), Some(named_type(name))),
                );
                let r = cat.records.entry(name.clone()).or_default();
                for m in members {
                    match m {
                        ClassMember::Field(f) => {
                            r.members.insert(
                                f.name.clone(),
                                symbol(take_note(anns, f.span), f.ty.clone()),
                            );
                        }
                        ClassMember::Method {
                            name,
                            return_type,
                            span,
                            ..
                        } => {
                            r.members.insert(
                                name.clone(),
                                symbol(take_note(anns, *span), return_type.clone()),
                            );
                        }
                        ClassMember::Constructor { span, .. } => {
                            r.members.insert(
                                "<constructor>".into(),
                                symbol(take_note(anns, *span), Some(named_type(name))),
                            );
                        }
                    }
                }
            }
            Item::Enum {
                name,
                variants,
                span,
                ..
            } => {
                cat.names.insert(
                    name.clone(),
                    symbol(take_note(anns, *span), Some(named_type(name))),
                );
                let r = cat.records.entry(name.clone()).or_default();
                let names: BTreeSet<_> = variants
                    .iter()
                    .map(|v| v.split(['(', '{']).next().unwrap_or(v).trim())
                    .collect();
                let mut depth = 0;
                let mut payload = 0;
                for (t, range) in &ts {
                    if range.start < span.start as usize || range.end > span.end as usize {
                        continue;
                    }
                    match t.value.as_str() {
                        "{" => depth += 1,
                        "}" => depth -= 1,
                        "(" => payload += 1,
                        ")" => payload -= 1,
                        v if depth == 1 && payload == 0 && names.contains(v) => {
                            r.members.insert(
                                v.into(),
                                symbol(
                                    take_note(
                                        anns,
                                        Span::new(range.start as u32, range.end as u32),
                                    ),
                                    Some(named_type(name)),
                                ),
                            );
                        }
                        _ => {}
                    }
                }
            }
            Item::Trait {
                name, span, items, ..
            } => {
                cat.names.insert(
                    name.clone(),
                    symbol(take_note(anns, *span), Some(named_type(name))),
                );
                let r = cat.records.entry(name.clone()).or_default();
                for item in items {
                    if let Item::Function {
                        name,
                        return_type,
                        span,
                        ..
                    } = item
                    {
                        r.members.insert(
                            name.clone(),
                            symbol(take_note(anns, *span), return_type.clone()),
                        );
                    }
                }
            }
            Item::TypeAlias {
                name, value, span, ..
            } => {
                cat.names.insert(
                    name.clone(),
                    symbol(take_note(anns, *span), Some(value.clone())),
                );
                if let Type::Named(n, _) = value {
                    cat.aliases.insert(name.clone(), n.clone());
                }
            }
            Item::Impl { target, items, .. } => {
                let r = cat.records.entry(target.clone()).or_default();
                for item in items {
                    if let Item::Function {
                        name,
                        return_type,
                        span,
                        ..
                    } = item
                    {
                        r.members.insert(
                            name.clone(),
                            symbol(take_note(anns, *span), return_type.clone()),
                        );
                    }
                }
            }
            Item::Import { kind, span, .. } => {
                let names = import_names(kind);
                // Wildcard/textual import annotations have no explicit binding.
                // Reject those instead of silently removing the user's marker.
                let note = if names.is_empty() {
                    None
                } else {
                    take_note(anns, *span)
                };
                for n in names {
                    cat.names.insert(n, symbol(note.clone(), None));
                }
            }
            Item::Stmt(Stmt::Let { name, ty, span, .. }) => {
                cat.names
                    .insert(name.clone(), symbol(take_note(anns, *span), ty.clone()));
            }
            _ => {}
        }
    }
    collect_nested(&p.items, anns, &mut cat.locals);
    cat
}
fn annotated(s: &str) -> Result<(Cow<'_, str>, Program, Catalog), Error> {
    let (masked, annotations) = scan(s)?;
    let editor = crate::property_wrappers::editor_source_without_deprecated(&masked);
    let p = parse_raw(&editor);
    let mut a = BTreeMap::new();
    for ann in annotations {
        let span = ann.span;
        if a.insert(ann.target, ann).is_some() {
            return Err(error(span, "duplicate @deprecated on declaration"));
        }
    }
    let cat = collect(&p, &mut a);
    if let Some((_, a)) = a.into_iter().next() {
        return Err(error(
            a.span,
            "@deprecated must precede a supported named declaration",
        ));
    }
    Ok((masked, p, cat))
}
/// Remove annotations without changing source length/newline positions.
pub fn mask(source: &str) -> Result<Cow<'_, str>, Error> {
    if !source.contains("@deprecated") {
        return Ok(Cow::Borrowed(source));
    }
    let (_, anns) = scan(source)?;
    if anns.is_empty() {
        return Ok(Cow::Borrowed(source));
    }
    let (masked, _, _) = annotated(source)?;
    Ok(masked)
}
fn named(ty: &Type) -> Option<&str> {
    if let Type::Named(n, _) = ty {
        Some(n)
    } else {
        None
    }
}
fn resolve_module(path: &Path, name: &str, textual: bool) -> Option<std::path::PathBuf> {
    let n = name.trim_matches(['\'', '"']);
    if n.starts_with('@') || n.starts_with("pkg:") {
        return None;
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if textual {
        let p = crate::file_import::resolve_import_path(parent, n).ok()?;
        return matches!(p.extension().and_then(|x| x.to_str()), Some("mika" | "crs")).then_some(p);
    }
    if n.starts_with("crate::") {
        let root = parent
            .ancestors()
            .find(|p| p.join("properties.kson").is_file())
            .unwrap_or(parent);
        let candidate = crate::crate_namespace::select(root, n, Path::is_file).ok()??;
        return (candidate.kind == crate::crate_namespace::Kind::Mikasa).then_some(candidate.path);
    }
    if n.contains("::") || crate::ext::is_stdlib(n) {
        return None;
    }
    let p = parent.join(n.trim_start_matches("./"));
    if ((n.starts_with("./") || n.starts_with("../")) && p.join("Cargo.toml").is_file())
        || p.with_extension("rs").is_file()
    {
        return None;
    }
    crate::ext::SOURCE_EXTS
        .iter()
        .map(|e| p.with_extension(e))
        .find(|p| p.is_file())
}
fn imports(cat: &mut Catalog, p: &Program, path: &Path, target: crate::config::ConfigTarget<'_>) {
    use std::io::Read;
    const MAX_MODULE: u64 = 2 * 1024 * 1024;
    const MAX_TOTAL: u64 = 8 * 1024 * 1024;
    const MAX_IMPORTS: usize = 64;
    let mut attempted = 0usize;
    let mut remaining = MAX_TOTAL;
    for item in &p.items {
        let Item::Import {
            kind, path: module, ..
        } = item
        else {
            continue;
        };
        if attempted == MAX_IMPORTS || remaining == 0 {
            break;
        }
        attempted += 1;
        let Some(file) = resolve_module(path, module, matches!(kind, ImportKind::File)) else {
            continue;
        };
        let cap = MAX_MODULE.min(remaining);
        let Ok(meta) = std::fs::metadata(&file) else {
            continue;
        };
        if !meta.is_file() || meta.len() > cap {
            continue;
        }
        let Ok(input) = std::fs::File::open(&file) else {
            continue;
        };
        let Ok(meta) = input.metadata() else { continue };
        if !meta.is_file() || meta.len() > cap {
            continue;
        }
        let mut buffer = Vec::new();
        let _read = input.take(cap + 1).read_to_end(&mut buffer);
        remaining = remaining.saturating_sub(buffer.len() as u64);
        if _read.is_err() || buffer.len() as u64 > cap {
            continue;
        }
        let Ok(text) = String::from_utf8(buffer) else {
            continue;
        };
        if !text.contains("@deprecated") {
            continue;
        }
        let Ok(selected) = crate::config::filter_source(&text, target) else {
            continue;
        };
        let Ok((_, prog, remote)) = annotated(&selected) else {
            continue;
        };
        let visible = crate::visibility::scan_program(&prog);
        let local: Vec<(String, String)> = match kind {
            ImportKind::Items(ns) => ns.iter().map(|n| (n.clone(), n.clone())).collect(),
            ImportKind::AliasedItems(bs) => bs
                .iter()
                .map(|b| (b.name.clone(), b.local().to_owned()))
                .collect(),
            ImportKind::Glob | ImportKind::File => remote
                .names
                .keys()
                .map(|n| (n.clone(), n.clone()))
                .collect(),
            _ => vec![],
        };
        let same = crate::visibility::same_crate(path, &file);
        for (export, local) in local {
            if !matches!(kind, ImportKind::File) && !visible.is_exported(&export, same) {
                continue;
            }
            if let Some(entry) = remote.names.get(&export) {
                let mut entry = entry.clone();
                if let Some(old) = cat.names.get(&local).and_then(|x| x.note.clone()) {
                    entry.note = Some(old)
                }
                cat.names.insert(local.clone(), entry);
                if let Some(rec) = remote.records.get(&export) {
                    cat.records.insert(local.clone(), rec.clone());
                    if local != export {
                        cat.aliases.insert(export.clone(), local.clone());
                    }
                }
            }
        }
    }
}
type Scope = BTreeMap<String, Symbol>;
struct Walker<'a> {
    cat: &'a Catalog,
    out: Vec<Warning>,
    seen: BTreeSet<(u32, u32, String)>,
    ts: Tokens,
}
impl Walker<'_> {
    fn note(&mut self, span: Span, name: &str, note: &Option<String>) {
        if let Some(note) = note {
            let message = if note.is_empty() {
                format!("deprecated: {name}")
            } else {
                format!("deprecated: {name}: {note}")
            };
            if self.seen.insert((span.start, span.end, message.clone())) {
                self.out.push(Warning { span, message })
            }
        }
    }
    fn name_span(&self, span: Span, name: &str, last: bool) -> Span {
        let mut filtered = self.ts.iter().filter(|(t, r)| {
            r.start >= span.start as usize && r.end <= span.end as usize && t.value == name
        });
        let found = if last {
            filtered.next_back()
        } else {
            filtered.next()
        };
        found.map_or(span, |(_, r)| Span::new(r.start as u32, r.end as u32))
    }
    fn global(&mut self, span: Span, n: &str) -> Option<Type> {
        let s = self.cat.names.get(n)?.clone();
        self.note(self.name_span(span, n, false), n, &s.note);
        s.ty
    }
    fn member(&mut self, span: Span, ty: &Type, n: &str) -> Option<Type> {
        let mut owner = named(ty)?;
        if !self.cat.records.contains_key(owner) {
            owner = self.cat.aliases.get(owner)?.as_str()
        }
        let record = self.cat.records.get(owner)?;
        let symbol = record
            .members
            .get(n)
            .or_else(|| {
                (n == "new")
                    .then(|| record.members.get("<constructor>"))
                    .flatten()
            })?
            .clone();
        self.note(
            self.name_span(span, n, true),
            &format!("{owner}.{n}"),
            &symbol.note,
        );
        symbol.ty
    }
    fn ty(&mut self, span: Span, t: &Type) {
        match t {
            Type::Named(n, args) => {
                if let Some(s) = self.cat.names.get(n) {
                    self.note(self.name_span(span, n, true), n, &s.note.clone())
                }
                for t in args {
                    self.ty(span, t)
                }
            }
            Type::Vec(t) | Type::Option(t) => self.ty(span, t),
            Type::Fn(a, r) => {
                for t in a {
                    self.ty(span, t)
                }
                self.ty(span, r)
            }
            _ => {}
        }
    }
    fn pattern(&mut self, p: &Pattern, span: Span) {
        match p {
            Pattern::Ident(name) | Pattern::TupleStruct { name, .. } => {
                if let Some((owner, variant)) = name.split_once("::") {
                    self.global(span, owner);
                    self.member(span, &named_type(owner), variant);
                }
                if let Pattern::TupleStruct { elems, .. } = p {
                    for e in elems {
                        self.pattern(e, span)
                    }
                }
            }
            Pattern::Bind(_, p) => self.pattern(p, span),
            Pattern::Fields { fields, .. } => {
                for (_, p) in fields {
                    self.pattern(p, span)
                }
            }
            Pattern::Or(es) | Pattern::Tuple(es) => {
                for e in es {
                    self.pattern(e, span)
                }
            }
            _ => {}
        }
    }
    fn expr(&mut self, e: &Expr, scope: &mut Scope) -> Option<Type> {
        match &e.kind {
            E::Ident(n) => {
                if let Some(t) = scope.get(n) {
                    self.note(e.span, n, &t.note);
                    t.ty.clone()
                } else {
                    self.global(e.span, n)
                }
            }
            E::Path { segments } => {
                let first = segments.first()?;
                if scope.contains_key(first) {
                    return None;
                }
                let base = self.global(e.span, first);
                if segments.len() == 2 {
                    self.member(
                        e.span,
                        &base.unwrap_or_else(|| named_type(first)),
                        &segments[1],
                    )
                } else {
                    base
                }
            }
            E::Member { base, field, .. } => {
                let ty = self.expr(base, scope)?;
                self.member(e.span, &ty, field)
            }
            E::Call { callee, args, .. } => {
                let t = self.expr(callee, scope);
                for a in args {
                    self.expr(a, scope);
                }
                if let E::Ident(n) = &callee.kind {
                    if !scope.contains_key(n) && self.cat.records.contains_key(n) {
                        let _ = self.member(callee.span, &named_type(n), "<constructor>");
                        return Some(named_type(n));
                    }
                }
                t
            }
            E::StructLit {
                name,
                fields,
                spread,
            } => {
                self.global(e.span, name);
                let t = named_type(name);
                for (field, v) in fields {
                    self.member(Span::new(e.span.start, v.span.start), &t, field);
                    self.expr(v, scope);
                }
                if let Some(s) = spread {
                    self.expr(s, scope);
                }
                Some(t)
            }
            E::Literal(Literal::Str(t)) => {
                for p in &t.parts {
                    if let StrPart::Expr(e) = p {
                        self.expr(e, scope);
                    }
                }
                Some(Type::Str)
            }
            E::Literal(Literal::Int(_)) => Some(Type::Int),
            E::Literal(Literal::Float(_)) => Some(Type::Float),
            E::Literal(Literal::Bool(_)) => Some(Type::Bool),
            E::Cast { expr, ty } => {
                self.expr(expr, scope);
                self.ty(e.span, ty);
                Some(ty.clone())
            }
            E::Unary { expr, .. } | E::Try { expr } => self.expr(expr, scope),
            E::Index { base, index } => {
                let b = self.expr(base, scope);
                self.expr(index, scope);
                if let Some(Type::Vec(t)) = b {
                    Some(*t)
                } else {
                    None
                }
            }
            E::Binary { lhs, rhs, .. } | E::NullCoalesce { lhs, rhs } => {
                self.expr(lhs, scope);
                self.expr(rhs, scope);
                None
            }
            E::Assign { target, value, op } => {
                self.expr(target, scope);
                let inferred = self.expr(value, scope);
                if *op == crate::expr::AssignOp::Plain {
                    if let E::Ident(n) = &target.kind {
                        if let Some(v) = scope.get_mut(n) {
                            if v.ty != inferred {
                                v.ty = None
                            }
                        }
                    }
                }
                None
            }
            E::Range { start, end, .. } => {
                self.expr(start, scope);
                self.expr(end, scope);
                None
            }
            E::Ternary { cond, then, els } => {
                self.expr(cond, scope);
                let a = self.expr(then, &mut scope.clone());
                let b = self.expr(els, &mut scope.clone());
                if a == b {
                    a
                } else {
                    None
                }
            }
            E::Array(xs) | E::Tuple(xs) => {
                for x in xs {
                    self.expr(x, scope);
                }
                None
            }
            E::Closure { params, body } => {
                let mut nested = scope.clone();
                for name in params {
                    nested.insert(name.clone(), symbol(None, None));
                }
                self.expr(body, &mut nested);
                None
            }
            E::If { cond, then, els } => {
                self.expr(cond, scope);
                self.expr(then, &mut scope.clone());
                if let Some(e) = els {
                    self.expr(e, &mut scope.clone());
                }
                None
            }
            E::Match { scrutinee, arms } => {
                self.expr(scrutinee, scope);
                for arm in arms {
                    let mut nested = scope.clone();
                    self.pattern(
                        &arm.pattern,
                        Span::new(
                            arm.span.start,
                            arm.guard
                                .as_ref()
                                .map_or(arm.body.span.start, |g| g.span.start),
                        ),
                    );
                    bind_pattern(&arm.pattern, &mut nested);
                    if let Some(g) = &arm.guard {
                        self.expr(g, &mut nested);
                    }
                    self.expr(&arm.body, &mut nested);
                }
                None
            }
            E::Block(b) => self.block(b, &mut scope.clone()),
            E::Raw(_) => None,
        }
    }
    fn stmt(&mut self, s: &Stmt, scope: &mut Scope) {
        match s {
            Stmt::Let {
                name,
                ty,
                value,
                span,
                ..
            } => {
                if let Some(t) = ty {
                    self.ty(*span, t)
                }
                let inferred = value.as_ref().and_then(|e| self.expr(e, scope));
                scope.insert(
                    name.clone(),
                    symbol(
                        self.cat.locals.get(&span.start).cloned(),
                        ty.clone().or(inferred),
                    ),
                );
            }
            Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
                if let Some(e) = value {
                    self.expr(e, scope);
                }
            }
            Stmt::Expr(e) | Stmt::IncDec { target: e, .. } => {
                self.expr(e, scope);
            }
            Stmt::Contracts { clauses, .. } => {
                for clause in clauses {
                    let t = self.expr(&clause.expr, scope);
                    if let crate::contracts::ClauseKind::Ghost(name) = &clause.kind {
                        scope.insert(name.clone(), symbol(None, t));
                    }
                }
            }
            Stmt::If {
                cond,
                then,
                els,
                let_pattern,
                span,
            } => {
                self.expr(cond, scope);
                let mut nested = scope.clone();
                if let Some(p) = let_pattern {
                    self.pattern(p, Span::new(span.start, cond.span.start));
                    bind_pattern(p, &mut nested)
                }
                self.block(then, &mut nested);
                if let Some(e) = els {
                    self.stmt(e, &mut scope.clone())
                }
            }
            Stmt::While {
                cond,
                body,
                let_pattern,
                span,
            } => {
                self.expr(cond, scope);
                let mut nested = scope.clone();
                if let Some(p) = let_pattern {
                    self.pattern(p, Span::new(span.start, cond.span.start));
                    bind_pattern(p, &mut nested)
                }
                self.block(body, &mut nested);
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                self.expr(iter, scope);
                let mut nested = scope.clone();
                bind_pattern(pattern, &mut nested);
                self.block(body, &mut nested);
            }
            Stmt::Guard {
                cond,
                els,
                let_pattern,
                span,
            } => {
                self.expr(cond, scope);
                self.block(els, &mut scope.clone());
                if let Some(p) = let_pattern {
                    self.pattern(p, Span::new(span.start, cond.span.start));
                    bind_pattern(p, scope)
                }
            }
            Stmt::Unsafe { body, .. }
            | Stmt::Loop { body, .. }
            | Stmt::Defer { body, .. }
            | Stmt::BlockStmt(body) => {
                self.block(body, &mut scope.clone());
            }
            _ => {}
        }
    }
    fn block(&mut self, b: &Block, s: &mut Scope) -> Option<Type> {
        for stmt in &b.stmts {
            self.stmt(stmt, s)
        }
        b.tail.as_ref().and_then(|x| self.expr(x, s))
    }
    fn function(
        &mut self,
        params: &[crate::program::Param],
        ret: Option<&Type>,
        body: &Block,
        span: Span,
        owner: Option<&str>,
    ) {
        let mut scope = Scope::new();
        if let Some(owner) = owner {
            scope.insert("self".into(), symbol(None, Some(named_type(owner))));
        }
        if let Some(t) = ret {
            self.ty(Span::new(span.start, body.span.start), t)
        }
        for p in params {
            if let Some(t) = &p.ty {
                self.ty(p.span, t)
            }
            if p.name != "self" {
                scope.insert(
                    p.name.clone(),
                    symbol(self.cat.locals.get(&p.span.start).cloned(), p.ty.clone()),
                );
            }
        }
        self.block(body, &mut scope);
    }
    fn items(&mut self, items: &[Item], owner: Option<&str>) {
        let mut top = Scope::new();
        for item in items {
            match item {
                Item::Function {
                    params,
                    return_type,
                    body,
                    span,
                    ..
                }
                | Item::GenericFunction {
                    params,
                    return_type,
                    body,
                    span,
                    ..
                } => self.function(params, return_type.as_ref(), body, *span, owner),
                Item::Class { name, members, .. } => {
                    for m in members {
                        match m {
                            ClassMember::Field(f) => {
                                if let Some(t) = &f.ty {
                                    self.ty(f.span, t)
                                }
                            }
                            ClassMember::Method {
                                params,
                                return_type,
                                body,
                                span,
                                ..
                            } => {
                                self.function(params, return_type.as_ref(), body, *span, Some(name))
                            }
                            ClassMember::Constructor { params, body, span } => {
                                self.function(params, None, body, *span, Some(name))
                            }
                        }
                    }
                }
                Item::Struct { fields, .. } => {
                    for f in fields {
                        if let Some(t) = &f.ty {
                            self.ty(f.span, t)
                        }
                    }
                }
                Item::TypeAlias { value, span, .. } => self.ty(*span, value),
                Item::Const {
                    ty, value, span, ..
                } => {
                    self.ty(*span, ty);
                    self.expr(value, &mut top);
                }
                Item::Impl { items, target, .. } => self.items(items, Some(target)),
                Item::Trait { items, name, .. } => self.items(items, Some(name)),
                Item::Stmt(s) => {
                    if let Stmt::Let { ty, value, .. } = s {
                        if let Some(t) = ty {
                            self.ty(s.span(), t)
                        }
                        if let Some(v) = value {
                            self.expr(v, &mut top);
                        }
                    } else {
                        self.stmt(s, &mut top)
                    }
                }
                Item::Test { body, .. } => {
                    self.block(body, &mut Scope::new());
                }
                _ => {}
            }
        }
    }
}
fn bind_pattern(p: &Pattern, scope: &mut Scope) {
    match p {
        Pattern::Ident(n) if !n.contains("::") => {
            scope.insert(n.clone(), symbol(None, None));
        }
        Pattern::TupleStruct { elems, .. } | Pattern::Or(elems) | Pattern::Tuple(elems) => {
            for p in elems {
                bind_pattern(p, scope)
            }
        }
        Pattern::Bind(n, p) => {
            scope.insert(n.clone(), symbol(None, None));
            bind_pattern(p, scope)
        }
        Pattern::Fields { fields, .. } => {
            for (_, p) in fields {
                bind_pattern(p, scope)
            }
        }
        _ => {}
    }
}
/// Advisory usage warnings; imported declarations are inspected read-only.
pub fn analyze(
    source: &str,
    path: Option<&Path>,
    target: crate::config::ConfigTarget<'_>,
) -> Vec<Warning> {
    if !source.contains("@deprecated") && !source.contains("import") && !source.contains("use ") {
        return vec![];
    }
    let Ok(selected) = crate::config::filter_source(source, target) else {
        return vec![];
    };
    let Ok((_, p, mut cat)) = annotated(&selected) else {
        return vec![];
    };
    if let Some(path) = path {
        imports(&mut cat, &p, path, target)
    }
    let mut w = Walker {
        cat: &cat,
        out: vec![],
        seen: BTreeSet::new(),
        ts: tokens(source),
    };
    w.items(&p.items, None);
    w.out
}
/// Declaration note for editor completion/documentation; empty note is valid.
pub fn declaration_note(source: &str, name: &str) -> Option<String> {
    annotated(source).ok()?.2.names.get(name)?.note.clone()
}
pub fn member_note(source: &str, owner: &str, name: &str) -> Option<String> {
    annotated(source)
        .ok()?
        .2
        .records
        .get(owner)?
        .members
        .get(name)?
        .note
        .clone()
}

/// Emit one diagnostic per source span in a CLI invocation. Warnings stay on
/// stderr, preserving machine-readable program stdout.
/// Prints the warnings of one source, each once, and says whether it has any.
pub fn emit(
    source: &str,
    path: &Path,
    target: crate::config::ConfigTarget<'_>,
    allow_import_reads: bool,
) -> bool {
    use std::sync::{Mutex, OnceLock};
    type EmittedWarning = (std::path::PathBuf, u32, u32, String);
    static SEEN: OnceLock<Mutex<BTreeSet<EmittedWarning>>> = OnceLock::new();
    let warnings = analyze(source, allow_import_reads.then_some(path), target);
    let mut seen = SEEN
        .get_or_init(|| Mutex::new(BTreeSet::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let any = !warnings.is_empty();
    for w in warnings {
        if seen.insert((
            path.to_path_buf(),
            w.span.start,
            w.span.end,
            w.message.clone(),
        )) {
            let offset = w.span.start as usize;
            let prior = source.get(..offset).unwrap_or("");
            let line = prior.bytes().filter(|b| *b == b'\n').count() + 1;
            let column = prior.rsplit('\n').next().unwrap_or("").chars().count() + 1;
            eprintln!("warning: {}:{line}:{column}: {}", path.display(), w.message);
        }
    }
    any
}
pub fn visible_notes(
    source: &str,
    path: Option<&Path>,
    target: crate::config::ConfigTarget<'_>,
) -> BTreeMap<String, String> {
    let Ok(selected) = crate::config::filter_source(source, target) else {
        return BTreeMap::new();
    };
    let Ok((_, p, mut cat)) = annotated(&selected) else {
        return BTreeMap::new();
    };
    if let Some(path) = path {
        imports(&mut cat, &p, path, target)
    }
    cat.names
        .into_iter()
        .filter_map(|(name, s)| s.note.map(|note| (name, note)))
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn target() -> crate::config::ConfigTarget<'static> {
        crate::config::ConfigTarget::host("vm")
    }
    #[test]
    fn annotations_and_scoped_usage() {
        let s = r#"
@deprecated("Use b instead") func int a() { return 1 }
@deprecated() func int obsolete() { return 2 }
class Test {
    @deprecated("Use new prop instead") old: int;
    new_value: int;
    @deprecated("Use newer method") int method() { return self.old }
}
class Other { old: int; }
func int shadow(a: int) { return a }
func main() {
    println(a())
    println(obsolete())
    t = Test { old: 1, new_value: 2 }
    println(t.old)
    println(t.method())
    o = Other { old: 2 }
    println(o.old)
    println("a() t.old")
}
"#;
        let masked = mask(s).unwrap();
        assert_eq!(masked.len(), s.len());
        assert_eq!(declaration_note(s, "a").as_deref(), Some("Use b instead"));
        assert_eq!(
            member_note(s, "Test", "old").as_deref(),
            Some("Use new prop instead")
        );
        let warnings = analyze(s, None, target());
        let texts = warnings
            .iter()
            .map(|w| {
                (
                    &s[w.span.start as usize..w.span.end as usize],
                    w.message.as_str(),
                )
            })
            .collect::<Vec<_>>();
        eprintln!("{texts:?}");
        assert_eq!(
            warnings
                .iter()
                .filter(|w| w.message.contains("deprecated: a:"))
                .count(),
            1
        );
        assert_eq!(
            warnings
                .iter()
                .filter(|w| w.message.contains("deprecated: obsolete"))
                .count(),
            1
        );
        assert_eq!(
            warnings
                .iter()
                .filter(|w| w.message.contains("Test.old"))
                .count(),
            3
        );
        assert_eq!(
            warnings
                .iter()
                .filter(|w| w.message.contains("Test.method"))
                .count(),
            1
        );
        assert_eq!(warnings.len(), 6);
    }
    #[test]
    fn optional_and_invalid() {
        assert!(mask("@deprecated func int a() { return 1 }").is_ok());
        assert!(analyze("@deprecated func int a() { return 1 }", None, target()).is_empty());
        assert!(mask("@deprecated(1) func int a() { return 1 }").is_err());
        assert!(mask("@deprecated(\"x\",\"y\") func int a() { return 1 }").is_err());
        assert!(mask("func main() { @deprecated println(1) }").is_err());
    }

    #[test]
    fn locals_parameters_and_enum_variants() {
        let s = r#"enum Mode { @deprecated("new variant") Old, New }
@deprecated("new type") struct OldType { value: int }
type NewAlias = OldType
func int f(@deprecated("parameter") x: int) {
    @deprecated("local") saved = x
    return saved
}
func main() {
    v = Mode::Old
    println(f(1))
}
"#;
        assert!(mask(s).is_ok(), "{:?}", mask(s));
        let w = analyze(s, None, target());
        let messages = w.iter().map(|w| w.message.as_str()).collect::<Vec<_>>();
        eprintln!("{messages:?}");
        for needle in ["OldType", "parameter", "local", "Mode.Old"] {
            assert!(
                messages.iter().any(|m| m.contains(needle)),
                "{needle}: {messages:?}"
            )
        }
    }
    #[test]
    fn cross_file_named_alias_and_shadow() {
        let dir = std::env::temp_dir().join(format!("mika-deprecated-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let remote = dir.join("helper.mika");
        std::fs::write(
            &remote,
            "@deprecated(\"Use next\") pub func int old() { return 1 }
pub func int next() { return 2 }",
        )
        .unwrap();
        let input = dir.join("main.mika");
        let s = "import { old as legacy, next } from \"helper.mika\"
func int hidden(legacy: int) { return legacy }
func main() { println(legacy()) println(next()) }";
        std::fs::write(&input, s).unwrap();
        let w = analyze(s, Some(&input), target());
        assert_eq!(w.len(), 1, "{w:?}");
        assert_eq!(
            &s[w[0].span.start as usize..w[0].span.end as usize],
            "legacy"
        );
        assert!(w[0].message.contains("Use next"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
