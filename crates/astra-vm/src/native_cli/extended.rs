//! Lowering of forms the established direct paths refuse: implicit async,
//! typed synchronization objects, and a few collection and JSON forms.
//!
//! [`super::compile_direct`] and its callers try this only after a refusal,
//! so a program accepted before keeps its exact output.
use crate::native_contract::ast_walk::{self, call, ident};
use crate::native_sync as sync;
use crate::native_time::TimeOp;
use mikasa_syntax::{
    ast::Span,
    expr::{BinOp, Block, Expr, ExprKind as E, Literal, Pattern, Stmt, StrPart, Type, UnOp},
    program::{parse_program, ImportKind, Item, Param, Program},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

mod objects;
mod tasks;
mod values;

pub(crate) const PREFIX: &str = "__mika_x_";
/// Marks a program that needs the larger bank of shared cells.
pub(crate) const BANK: &str = "__mika_x_bank";
pub(crate) const DIAGNOSTIC: &str = "native lowering @ ";
const MARKER: &str = "<native extended>";
const RUNTIME: &str = include_str!("extended/runtime.mika");

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

/// Runs `work` with this lowering enabled in the loader.
pub(crate) fn enabled<T>(work: impl FnOnce() -> T) -> T {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            ACTIVE.with(|a| a.set(self.0));
        }
    }
    let _reset = Reset(ACTIVE.with(|a| a.replace(true)));
    work()
}

pub(crate) fn active() -> bool {
    ACTIVE.with(Cell::get)
}

/// What the loader learned while reading one program in this mode.
#[derive(Default)]
pub(crate) struct Seen {
    pub(crate) applied: bool,
    asynchronous: Vec<String>,
    objects: Vec<String>,
    pub(crate) hosted: bool,
}

impl Seen {
    pub(crate) fn finish(self, items: &mut Vec<Item>) {
        if !self.applied {
            return;
        }
        let mut names: Vec<String> = self
            .asynchronous
            .iter()
            .map(|n| format!("async:{n}"))
            .chain(self.objects.iter().map(|n| format!("object:{n}")))
            .collect();
        if self.hosted {
            names.push("hosted".into());
        }
        items.push(Item::Import {
            kind: ImportKind::Items(names),
            path: MARKER.into(),
            span: Span::default(),
        });
    }
}

/// Significant tokens of a source, with their byte ranges.
pub(crate) struct Tokens<'a> {
    source: &'a str,
    list: Vec<(&'a str, Range<usize>)>,
}

impl<'a> Tokens<'a> {
    fn new(source: &'a str) -> Self {
        let list = Tokenizer::source_tokens(source)
            .filter(|(t, _)| {
                !matches!(
                    t.kind,
                    TokenKind::Whitespace
                        | TokenKind::Comment
                        | TokenKind::DocComment
                        | TokenKind::Newline
                        | TokenKind::Eof
                )
            })
            .filter_map(|(_, r)| source.get(r.clone()).map(|s| (s, r)))
            .filter(|(s, _)| !s.trim().is_empty())
            .collect();
        Self { source, list }
    }
    fn at(&self, i: usize) -> &'a str {
        self.list.get(i).map_or("", |t| t.0)
    }
    fn before(&self, i: usize) -> &'a str {
        if i == 0 {
            ""
        } else {
            self.at(i - 1)
        }
    }
    fn len(&self) -> usize {
        self.list.len()
    }
    fn range(&self, i: usize) -> Range<usize> {
        self.list[i].1.clone()
    }
    fn close(&self, open: usize) -> Option<usize> {
        let mut depth = 0;
        for i in open..self.len() {
            match self.at(i) {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        None
    }
    /// Source between two tokens, exclusive.
    fn between(&self, a: usize, b: usize) -> &'a str {
        &self.source[self.list[a].1.end..self.list[b].1.start]
    }
    /// Splits the tokens strictly inside `open..close` at top-level commas.
    fn split(&self, open: usize, close: usize) -> Vec<(usize, usize)> {
        let mut parts = Vec::new();
        let (mut depth, mut start) = (0, open + 1);
        for i in open + 1..close {
            match self.at(i) {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => depth -= 1,
                "," if depth == 0 => {
                    parts.push((start, i));
                    start = i + 1;
                }
                _ => {}
            }
        }
        if start < close {
            parts.push((start, close));
        }
        parts
    }
    fn text(&self, from: usize, to: usize) -> &'a str {
        if from >= to {
            return "";
        }
        &self.source[self.list[from].1.start..self.list[to - 1].1.end]
    }
    fn starts_line(&self, i: usize) -> bool {
        i == 0 || self.between(i - 1, i).contains('\n')
    }
    fn has(&self, word: &str) -> bool {
        self.list.iter().any(|t| t.0 == word)
    }
}

fn splice(source: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|e| e.0.start);
    let mut out = String::with_capacity(source.len());
    let mut at = 0;
    for (range, text) in edits {
        out.push_str(&source[at..range.start]);
        out.push_str(&text);
        at = range.end;
    }
    out.push_str(&source[at..]);
    out
}

/// Whether a refused source could use this lowering.
pub(crate) fn candidate(source: &str) -> bool {
    [
        "async", "await", "@sync", "@atomic", "json", ".map(", ".filter(",
    ]
    .iter()
    .any(|w| source.contains(w))
}

/// Rewrites syntax the shared parser does not read. `None` leaves the source alone.
pub(crate) fn prepare(source: &str, seen: &mut Seen) -> Result<Option<String>, String> {
    if source.contains(PREFIX) {
        return Err("reserved compiler prefix `__mika_x_`".into());
    }
    let tokens = Tokens::new(source);
    let mut text = None;
    if tasks::wanted(&tokens) {
        text = Some(tasks::prepare(&tokens, seen).map_err(|e| {
            // A stray `await` keeps the established diagnostic.
            if tokens.has("async") {
                error(Span::default(), e)
            } else {
                e
            }
        })?);
        seen.applied = true;
    }
    let current = text.as_deref().unwrap_or(source);
    let tokens = Tokens::new(current);
    if let Some(changed) = objects::prepare(&tokens, seen) {
        text = Some(changed);
        seen.applied = true;
    }
    let current = text.as_deref().unwrap_or(source);
    if values::wanted(&Tokens::new(current)) {
        seen.applied = true;
        text.get_or_insert_with(|| source.to_owned());
    }
    Ok(text)
}

/// Adjusts the parsed imports of a prepared source.
pub(crate) fn imports(program: &mut Program, seen: &mut Seen) -> Result<(), String> {
    objects::imports(program, seen);
    for item in &mut program.items {
        if let Item::Import {
            path,
            kind: ImportKind::Items(names),
            ..
        } = item
        {
            if matches!(
                path.trim_matches(['\'', '"']).trim_start_matches('@'),
                "async" | "task" | "tasks" | "native_tasks"
            ) && names.iter().any(|n| n == "Task")
            {
                seen.hosted = true;
                for implicit in ["TaskResult", "await_task"] {
                    if !names.iter().any(|n| n == implicit) {
                        names.push(implicit.into());
                    }
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn marked(program: &Program) -> bool {
    program
        .items
        .iter()
        .any(|i| matches!(i, Item::Import { path, .. } if path == MARKER))
}

/// Lowers a program the loader marked. Returns whether it did.
pub(crate) fn lower(program: &mut Program) -> Result<bool, String> {
    let Some(at) = program
        .items
        .iter()
        .position(|i| matches!(i, Item::Import { path, .. } if path == MARKER))
    else {
        return Ok(false);
    };
    let Item::Import {
        kind: ImportKind::Items(names),
        ..
    } = program.items.remove(at)
    else {
        return Err("invalid extended lowering marker".into());
    };
    let pick = |p: &str| -> HashSet<String> {
        names
            .iter()
            .filter_map(|n| n.strip_prefix(p))
            .map(str::to_owned)
            .collect()
    };
    let asynchronous = pick("async:");
    let imported = pick("object:");
    let hosted = names.iter().any(|n| n == "hosted");
    if !imported.is_empty() {
        objects::lower(program, &imported)?;
    }
    if !asynchronous.is_empty() {
        tasks::lower(program, &asynchronous, hosted)?;
    }
    // Without async or objects, keep the established diagnostic.
    let own = !imported.is_empty() || !asynchronous.is_empty();
    values::lower(program).map_err(|e| if own { e } else { e.replace(DIAGNOSTIC, "") })?;
    link(program)?;
    Ok(true)
}

fn raw(name: &str) -> Option<&'static str> {
    Some(match name {
        "x_load" => sync::LOAD,
        "x_store" => sync::STORE,
        "x_cas" => sync::CAS,
        "x_wait" => sync::WAIT,
        "x_tid" => sync::TID,
        "x_fail" => sync::FAIL,
        "x_join" => sync::JOIN,
        "x_yield" => sync::YIELD,
        "x_text_load" => sync::TEXT_LOAD,
        "x_text_store" => sync::TEXT_STORE,
        "x_bytes" => crate::native_contract::NATIVE_TEXT_JOIN_BYTES,
        "x_now" => TimeOp::MonoNanos.private(),
        "x_sleep" => TimeOp::SleepNanos.private(),
        _ => return None,
    })
}

/// Adds the runtime functions the program calls.
fn link(program: &mut Program) -> Result<(), String> {
    let mut roots = Vec::new();
    let mut present = HashSet::new();
    for item in &program.items {
        if let Item::Function { body, name, .. } = item {
            present.insert(name.clone());
            calls(body, &mut roots);
        }
    }
    roots.retain(|r| !present.contains(r));
    if roots.is_empty() {
        return Ok(());
    }
    let mut library = parse(RUNTIME)?;
    let mut seen = HashSet::new();
    while let Some(name) = roots.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let body = library
            .iter()
            .find_map(|i| match i {
                Item::Function { name: n, body, .. } if *n == name => Some(body),
                _ => None,
            })
            .ok_or_else(|| format!("missing runtime function `{name}`"))?;
        calls(body, &mut roots);
    }
    library.retain(|i| matches!(i, Item::Function { name, .. } if seen.contains(name)));
    for item in &mut library {
        if let Item::Function { body, .. } = item {
            ast_walk::rewrite_block(body, &mut |e| {
                if let E::Ident(name) = &mut e.kind {
                    if let Some(sealed) = raw(name) {
                        *name = sealed.into();
                    }
                }
                Ok(())
            })?;
        }
    }
    program.items.extend(library);
    program
        .items
        .extend(parse(&format!("func void {BANK}() {{ }}"))?);
    Ok(())
}

fn calls(body: &Block, out: &mut Vec<String>) {
    visit(body, &mut |e| {
        if let Some(name) = ast_walk::callee(e) {
            if name.starts_with(PREFIX) {
                out.push(name.to_owned());
            }
        }
    });
}

// ---- shared helpers

pub(crate) fn error(at: Span, message: impl std::fmt::Display) -> String {
    format!("{DIAGNOSTIC}{}..{}: {message}", at.start, at.end)
}

fn parse(source: &str) -> Result<Vec<Item>, String> {
    let parsed = parse_program(source);
    if let Some(e) = parsed.errors.first() {
        return Err(format!("invalid extended runtime: {}", e.message));
    }
    Ok(parsed.items)
}

fn visit(body: &Block, f: &mut dyn FnMut(&Expr)) {
    fn walk(e: &Expr, f: &mut dyn FnMut(&Expr)) {
        f(e);
        ast_walk::children(e, &mut |c| walk(c, f));
    }
    ast_walk::block_children(body, &mut |e| walk(e, f));
}

fn rt(name: &str, args: Vec<Expr>, at: Span) -> Expr {
    call(&format!("{PREFIX}{name}"), args, at)
}

fn spawn(worker: &str, input: Expr, at: Span) -> Expr {
    call(&format!("{}{worker}>", sync::SPAWN_PREFIX), vec![input], at)
}

fn bare(e: &Expr) -> Option<&str> {
    match &e.kind {
        E::Ident(n) => Some(n),
        _ => None,
    }
}

fn literal(e: &Expr) -> Option<&str> {
    match &e.kind {
        E::Literal(Literal::Str(t)) => match t.parts.as_slice() {
            [] => Some(""),
            [StrPart::Lit(s)] => Some(s),
            _ => None,
        },
        _ => None,
    }
}

fn method(e: &Expr) -> Option<(&Expr, &str, &[Expr])> {
    match &e.kind {
        E::Call {
            callee,
            args,
            turbofish: None,
        } => match &callee.kind {
            E::Member {
                base,
                field,
                optional: false,
            } => Some((base, field, args)),
            _ => None,
        },
        _ => None,
    }
}

fn direct(e: &Expr) -> Option<(&str, &[Expr])> {
    match &e.kind {
        E::Call {
            callee,
            args,
            turbofish: None,
        } => bare(callee).map(|n| (n, args.as_slice())),
        _ => None,
    }
}

fn path(e: &Expr) -> Option<(String, &[Expr])> {
    match &e.kind {
        E::Call {
            callee,
            args,
            turbofish: None,
        } => match &callee.kind {
            E::Path { segments } => Some((segments.join("::"), args)),
            _ => None,
        },
        _ => None,
    }
}

fn function(name: &str, params: Vec<(&str, Type)>, result: Type, body: Block) -> Item {
    let span = body.span;
    Item::Function {
        name: name.into(),
        params: params
            .into_iter()
            .map(|(n, ty)| Param {
                name: n.into(),
                ty: Some(ty),
                span,
            })
            .collect(),
        return_type: Some(result),
        is_unsafe: false,
        body,
        span,
    }
}

fn ret(value: Option<Expr>, span: Span) -> Stmt {
    Stmt::Return { value, span }
}

fn defer(stmt: Stmt, span: Span) -> Stmt {
    Stmt::Defer {
        body: ast_walk::block(vec![stmt], span),
        span,
    }
}

fn deref(e: &Expr) -> Option<&Expr> {
    match &e.kind {
        E::Unary {
            op: UnOp::Deref,
            expr,
        } => Some(expr),
        _ => None,
    }
}

fn bound(pattern: &Pattern, out: &mut Vec<String>) {
    match pattern {
        Pattern::Ident(n) => out.push(n.clone()),
        Pattern::TupleStruct { elems, .. } | Pattern::Or(elems) | Pattern::Tuple(elems) => {
            elems.iter().for_each(|p| bound(p, out))
        }
        Pattern::Bind(n, inner) => {
            out.push(n.clone());
            bound(inner, out);
        }
        Pattern::Fields { fields, .. } => fields.iter().for_each(|(_, p)| bound(p, out)),
        _ => {}
    }
}

/// The child blocks of a statement.
fn blocks_mut(
    stmt: &mut Stmt,
    f: &mut dyn FnMut(&mut Block) -> Result<(), String>,
) -> Result<(), String> {
    match stmt {
        Stmt::If { then, els, .. } => {
            f(then)?;
            if let Some(els) = els {
                blocks_mut(els, f)?;
            }
        }
        Stmt::While { body, .. }
        | Stmt::For { body, .. }
        | Stmt::Guard { els: body, .. }
        | Stmt::Loop { body, .. }
        | Stmt::Unsafe { body, .. }
        | Stmt::Defer { body, .. }
        | Stmt::BlockStmt(body) => f(body)?,
        _ => {}
    }
    Ok(())
}

/// Moves a tail expression into the statements.
fn flatten(body: &mut Block) {
    if let Some(tail) = body.tail.take() {
        body.stmts.push(Stmt::Expr(*tail));
    }
}

/// The spelling of a type without spaces.
fn spelled(ty: &Type) -> String {
    match ty {
        Type::Int => "int".into(),
        Type::Bool => "bool".into(),
        Type::Str => "str".into(),
        Type::Float => "float".into(),
        Type::Unit => "void".into(),
        Type::Vec(t) => format!("Vec<{}>", spelled(t)),
        Type::Option(t) => format!("Option<{}>", spelled(t)),
        Type::Named(n, args) if args.is_empty() => n.replace(' ', ""),
        Type::Named(n, args) => format!(
            "{n}<{}>",
            args.iter().map(spelled).collect::<Vec<_>>().join(",")
        ),
        _ => "?".into(),
    }
}

fn scalar(ty: &Type) -> Option<Type> {
    match spelled(ty).as_str() {
        "int" | "i64" => Some(Type::Int),
        "bool" => Some(Type::Bool),
        "str" | "String" | "string" => Some(Type::Str),
        _ => None,
    }
}

type Signatures = HashMap<String, (Vec<Option<Type>>, Option<Type>)>;

fn signatures(items: &[Item]) -> Signatures {
    items
        .iter()
        .filter_map(|i| match i {
            Item::Function {
                name,
                params,
                return_type,
                ..
            } => Some((
                name.clone(),
                (
                    params.iter().map(|p| p.ty.clone()).collect(),
                    return_type.clone(),
                ),
            )),
            _ => None,
        })
        .collect()
}

/// A modest guess at the type of an expression.
fn guess(e: &Expr, locals: &HashMap<String, Type>, functions: &Signatures) -> Option<Type> {
    match &e.kind {
        E::Literal(Literal::Int(_)) => Some(Type::Int),
        E::Literal(Literal::Bool(_)) => Some(Type::Bool),
        E::Literal(Literal::Str(_)) => Some(Type::Str),
        E::Literal(Literal::Float(_)) => Some(Type::Float),
        E::Ident(n) => locals.get(n).cloned(),
        E::Array(items) => Some(Type::Vec(Box::new(guess(
            items.first()?,
            locals,
            functions,
        )?))),
        E::Index { base, .. } => match guess(base, locals, functions)? {
            Type::Vec(t) => Some(*t),
            _ => None,
        },
        E::Unary { op, expr } => match op {
            UnOp::Not => Some(Type::Bool),
            _ => guess(expr, locals, functions),
        },
        E::Binary { op, lhs, .. } => match op {
            BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::And
            | BinOp::Or => Some(Type::Bool),
            _ => guess(lhs, locals, functions),
        },
        E::Ternary { then, .. } => guess(then, locals, functions),
        E::Cast { ty, .. } => Some(ty.clone()),
        E::Call { .. } => {
            if let Some((name, _)) = direct(e) {
                if matches!(
                    name,
                    "__mika_x_cat" | "__mika_x_int_text" | "__mika_x_bool_text"
                ) {
                    return Some(Type::Str);
                }
                return functions.get(name)?.1.clone();
            }
            let (base, name, _) = method(e)?;
            let of = guess(base, locals, functions);
            match name {
                "len" | "byte_len" | "byte_at" | "find" | "count" => Some(Type::Int),
                "contains" | "starts_with" | "ends_with" | "is_empty" | "is_ok" | "is_err" => {
                    Some(Type::Bool)
                }
                "trim" | "trim_start" | "trim_end" | "to_lowercase" | "to_uppercase"
                | "replace" | "slice" | "to_string" | "join" => Some(Type::Str),
                "clone" => of,
                "unwrap" => match of? {
                    Type::Option(t) => Some(*t),
                    Type::Named(n, args) if n == "Result" => args.first().cloned(),
                    _ => None,
                },
                _ => None,
            }
        }
        _ => None,
    }
}

/// Lowers sibling operands left to right. When a later operand needs
/// statements before it, an earlier operand with effects runs first.
fn in_order<'e>(
    operands: impl IntoIterator<Item = &'e mut Expr>,
    out: &mut Vec<Stmt>,
    mut lower: impl FnMut(&mut Expr, &mut Vec<Stmt>) -> Result<(), String>,
    mut hold: impl FnMut(&Expr) -> Result<Option<String>, String>,
) -> Result<(), String> {
    let mut operands: Vec<&mut Expr> = operands.into_iter().collect();
    for i in 0..operands.len() {
        let mut before = Vec::new();
        lower(operands[i], &mut before)?;
        if before.is_empty() {
            continue;
        }
        for earlier in &mut operands[..i] {
            if let Some(name) = hold(earlier)? {
                let at = earlier.span;
                out.push(ast_walk::bind(&name, None, (**earlier).clone(), false, at));
                **earlier = var(&name, at);
            }
        }
        out.append(&mut before);
    }
    Ok(())
}

/// Whether evaluating `e` later could change what it does or reads.
fn movable(e: &Expr) -> bool {
    match &e.kind {
        E::Literal(Literal::Str(t)) => t.parts.iter().all(|p| matches!(p, StrPart::Lit(_))),
        E::Literal(_) | E::Path { .. } | E::Closure { .. } => true,
        E::Ident(n) => n.starts_with(PREFIX),
        _ => false,
    }
}

fn var(name: &str, at: Span) -> Expr {
    ident(name, at)
}
