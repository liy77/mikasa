//! Rust spellings the checked backends do not have on their own, rewritten into the forms
//! they do: constants, static items that change, enum variants with named fields, and `match` on numbers, text and
//! tuples with ranges, guards and bindings. Runs once per program, after its files are merged
//! and before a backend sees it.
#![forbid(unsafe_code)]

use crate::{
    ast::Span,
    expr::{
        type_from_source, AssignOp, BinOp, Block, Expr, ExprKind, Literal, MatchArm, Pattern, Stmt,
        StrPart, Type,
    },
    program::{ClassMember, Field, Item, Program, ProgramError},
};
use std::collections::{HashMap, HashSet};

pub mod statics;

type Check<T> = Result<T, ProgramError>;
fn error(span: Span, message: impl Into<String>) -> ProgramError {
    ProgramError {
        span,
        message: message.into(),
    }
}

/// `native`: for direct AOT, which keeps one value in a variant and jumps out of a function
/// only from a statement.
pub fn lower(program: &mut Program, native: bool) -> Check<()> {
    let mut lower = Lower {
        native,
        packed: HashSet::new(),
        enums: HashMap::new(),
        owner: None,
        next: 0,
    };
    let records = lower.variants(&mut program.items)?;
    program.items.extend(records);
    statics::lower(&mut program.items)?;
    let constants = constants(&mut program.items)?;
    if !constants.is_empty() {
        let scope = Scope(constants);
        for item in &mut program.items {
            scope.item(item);
        }
    }
    for item in &mut program.items {
        lower.item(item)?;
    }
    let mut out = Vec::with_capacity(program.items.len());
    for item in std::mem::take(&mut program.items) {
        // A free statement may need its temporaries before it.
        if let Item::Stmt(stmt) = item {
            let mut stmts = Vec::new();
            lower.stmt(stmt, &mut stmts, false)?;
            out.extend(stmts.into_iter().map(Item::Stmt));
        } else {
            out.push(item);
        }
    }
    program.items = out;
    Ok(())
}

// ------------------------------------------------------------------ constants

/// Takes the constants out of the program, each with the earlier ones already in place.
fn constants(items: &mut Vec<Item>) -> Check<HashMap<String, Expr>> {
    let mut found: Vec<(String, Expr, Span)> = Vec::new();
    let mut names = HashSet::new();
    let mut kept = Vec::with_capacity(items.len());
    for item in std::mem::take(items) {
        let Item::Const {
            name,
            ty,
            value,
            changes,
            span,
        } = item
        else {
            kept.push(item);
            continue;
        };
        if changes && !literal(&value) {
            return Err(error(
                span,
                format!("static `{name}` needs a literal value"),
            ));
        }
        if !names.insert(name.clone()) {
            return Err(error(span, format!("constant `{name}` is declared twice")));
        }
        let value = match ty {
            // The literal alone would be a double.
            Type::Float32 => Expr::new(
                ExprKind::Cast {
                    expr: Box::new(value),
                    ty,
                },
                span,
            ),
            _ => value,
        };
        found.push((name, value, span));
    }
    *items = kept;
    // In any order of declaration, as in Rust.
    let mut done = HashMap::new();
    while !found.is_empty() {
        let before = found.len();
        let waiting: HashSet<String> = found.iter().map(|f| f.0.clone()).collect();
        let mut later = Vec::new();
        for (name, mut value, span) in found {
            let mut free = false;
            mentions(&mut value, &mut |n| free |= waiting.contains(n));
            if free {
                later.push((name, value, span));
            } else {
                Scope(done.clone()).expr(&mut value);
                done.insert(name, value);
            }
        }
        if later.len() == before {
            return Err(error(
                later[0].2,
                format!("constant `{}` depends on itself", later[0].0),
            ));
        }
        found = later;
    }
    Ok(done)
}

fn literal(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Literal(Literal::Str(s)) => s.parts.iter().all(|p| matches!(p, StrPart::Lit(_))),
        ExprKind::Literal(_) => true,
        ExprKind::Unary { expr, .. } => literal(expr),
        _ => false,
    }
}

fn mentions(e: &mut Expr, found: &mut dyn FnMut(&str)) {
    if let ExprKind::Ident(name) = &e.kind {
        found(name);
    }
    children(e, &mut |node| match node {
        Node::Expr(e) => mentions(e, found),
        Node::Block(b) => {
            for s in &mut b.stmts {
                stmt_children(s, &mut |n| {
                    if let Node::Expr(e) = n {
                        mentions(e, found)
                    }
                });
            }
            if let Some(tail) = &mut b.tail {
                mentions(tail, found);
            }
        }
    });
}

// ------------------------------------------------------------------ walking

enum Node<'a> {
    Expr(&'a mut Expr),
    Block(&'a mut Block),
}

/// The direct children of an expression.
fn children(e: &mut Expr, f: &mut dyn FnMut(Node<'_>)) {
    match &mut e.kind {
        ExprKind::Literal(Literal::Str(s)) => {
            for part in &mut s.parts {
                if let StrPart::Expr(e) = part {
                    f(Node::Expr(e));
                }
            }
        }
        ExprKind::Literal(_) | ExprKind::Ident(_) | ExprKind::Path { .. } | ExprKind::Raw(_) => {}
        ExprKind::Call { callee, args, .. } => {
            f(Node::Expr(callee));
            args.iter_mut().for_each(|a| f(Node::Expr(a)));
        }
        ExprKind::Member { base: e, .. }
        | ExprKind::Cast { expr: e, .. }
        | ExprKind::Try { expr: e }
        | ExprKind::Unary { expr: e, .. }
        | ExprKind::Closure { body: e, .. } => f(Node::Expr(e)),
        ExprKind::Index { base: a, index: b }
        | ExprKind::Binary { lhs: a, rhs: b, .. }
        | ExprKind::NullCoalesce { lhs: a, rhs: b }
        | ExprKind::Assign {
            target: a,
            value: b,
            ..
        }
        | ExprKind::Range {
            start: a, end: b, ..
        } => {
            f(Node::Expr(a));
            f(Node::Expr(b));
        }
        ExprKind::Ternary { cond, then, els } => {
            f(Node::Expr(cond));
            f(Node::Expr(then));
            f(Node::Expr(els));
        }
        ExprKind::If { cond, then, els } => {
            f(Node::Expr(cond));
            f(Node::Expr(then));
            if let Some(els) = els {
                f(Node::Expr(els));
            }
        }
        ExprKind::Array(list) | ExprKind::Tuple(list) => {
            list.iter_mut().for_each(|e| f(Node::Expr(e)))
        }
        ExprKind::StructLit { fields, spread, .. } => {
            fields.iter_mut().for_each(|(_, e)| f(Node::Expr(e)));
            if let Some(spread) = spread {
                f(Node::Expr(spread));
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            f(Node::Expr(scrutinee));
            for arm in arms {
                if let Some(guard) = &mut arm.guard {
                    f(Node::Expr(guard));
                }
                f(Node::Expr(&mut arm.body));
            }
        }
        ExprKind::Block(b) => f(Node::Block(b)),
    }
}

/// The direct children of a statement; an `else` counts through its own children.
fn stmt_children(s: &mut Stmt, f: &mut dyn FnMut(Node<'_>)) {
    match s {
        Stmt::Let { value, .. } | Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
            if let Some(e) = value {
                f(Node::Expr(e));
            }
        }
        Stmt::IncDec { target: e, .. } | Stmt::Expr(e) => f(Node::Expr(e)),
        Stmt::If {
            cond, then, els, ..
        } => {
            f(Node::Expr(cond));
            f(Node::Block(then));
            if let Some(els) = els {
                stmt_children(els, f);
            }
        }
        Stmt::While { cond, body, .. } => {
            f(Node::Expr(cond));
            f(Node::Block(body));
        }
        Stmt::For { iter, body, .. } => {
            f(Node::Expr(iter));
            f(Node::Block(body));
        }
        Stmt::Guard { cond, els, .. } => {
            f(Node::Expr(cond));
            f(Node::Block(els));
        }
        Stmt::Loop { body, .. }
        | Stmt::Unsafe { body, .. }
        | Stmt::Defer { body, .. }
        | Stmt::BlockStmt(body) => f(Node::Block(body)),
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Contracts { .. } => {}
    }
}

fn bound(p: &Pattern, names: &mut Vec<String>) {
    match p {
        Pattern::Ident(name) => names.push(name.clone()),
        Pattern::Bind(name, p) => {
            names.push(name.clone());
            bound(p, names);
        }
        Pattern::TupleStruct { elems: list, .. } | Pattern::Tuple(list) | Pattern::Or(list) => {
            list.iter().for_each(|p| bound(p, names))
        }
        Pattern::Fields { fields, .. } => fields.iter().for_each(|(_, p)| bound(p, names)),
        Pattern::Wildcard | Pattern::Literal(_) | Pattern::Range { .. } => {}
    }
}

/// Names to replace, less the ones an inner declaration hides.
#[derive(Clone)]
struct Scope(HashMap<String, Expr>);
impl Scope {
    fn without(&self, names: &[String]) -> Self {
        let mut inner = self.clone();
        names.iter().for_each(|n| {
            inner.0.remove(n);
        });
        inner
    }
    /// A constant in a pattern is its value, not a new name.
    fn pattern(&self, p: &mut Pattern) {
        match p {
            Pattern::Ident(name) => {
                if let Some(ExprKind::Literal(l)) = self.0.get(name).map(|e| &e.kind) {
                    *p = Pattern::Literal(l.clone());
                } else if let Some(ExprKind::Unary { op, expr }) = self.0.get(name).map(|e| &e.kind)
                {
                    if let (crate::expr::UnOp::Neg, ExprKind::Literal(Literal::Int(n))) =
                        (op, &expr.kind)
                    {
                        *p = Pattern::Literal(Literal::Int(-n));
                    }
                }
            }
            Pattern::Bind(_, p) => self.pattern(p),
            Pattern::TupleStruct { elems: list, .. } | Pattern::Tuple(list) | Pattern::Or(list) => {
                list.iter_mut().for_each(|p| self.pattern(p))
            }
            Pattern::Fields { fields, .. } => fields.iter_mut().for_each(|(_, p)| self.pattern(p)),
            Pattern::Wildcard | Pattern::Literal(_) | Pattern::Range { .. } => {}
        }
    }
    fn under(&self, p: &mut Pattern) -> Self {
        self.pattern(p);
        let mut names = Vec::new();
        bound(p, &mut names);
        self.without(&names)
    }
    fn expr(&self, e: &mut Expr) {
        if self.0.is_empty() {
            return;
        }
        match &mut e.kind {
            ExprKind::Ident(name) => {
                if let Some(value) = self.0.get(name) {
                    let span = e.span;
                    *e = value.clone();
                    e.span = span;
                }
            }
            // The callee of a call is a function, never a constant.
            ExprKind::Call { callee, args, .. } if matches!(callee.kind, ExprKind::Ident(_)) => {
                args.iter_mut().for_each(|a| self.expr(a))
            }
            ExprKind::Closure { params, body } => self.without(params).expr(body),
            ExprKind::Match { scrutinee, arms } => {
                self.expr(scrutinee);
                for arm in arms {
                    let inner = self.under(&mut arm.pattern);
                    if let Some(guard) = &mut arm.guard {
                        inner.expr(guard);
                    }
                    inner.expr(&mut arm.body);
                }
            }
            _ => children(e, &mut |node| match node {
                Node::Expr(e) => self.expr(e),
                Node::Block(b) => self.block(b),
            }),
        }
    }
    fn block(&self, b: &mut Block) {
        let mut inner = self.clone();
        for s in &mut b.stmts {
            inner.stmt(s);
        }
        if let Some(tail) = &mut b.tail {
            inner.expr(tail);
        }
    }
    fn stmt(&mut self, s: &mut Stmt) {
        match s {
            Stmt::Let { name, value, .. } => {
                if let Some(e) = value {
                    self.expr(e);
                }
                self.0.remove(name);
            }
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                self.expr(cond);
                match let_pattern {
                    Some(p) => self.under(p).block(then),
                    None => self.block(then),
                }
                if let Some(els) = els {
                    self.clone().stmt(els);
                }
            }
            Stmt::While {
                cond,
                let_pattern,
                body,
                ..
            } => {
                self.expr(cond);
                match let_pattern {
                    Some(p) => self.under(p).block(body),
                    None => self.block(body),
                }
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                self.expr(iter);
                self.under(pattern).block(body);
            }
            Stmt::Guard {
                cond,
                let_pattern,
                els,
                ..
            } => {
                self.expr(cond);
                self.block(els);
                if let Some(p) = let_pattern {
                    *self = self.under(p);
                }
            }
            _ => stmt_children(s, &mut |node| match node {
                Node::Expr(e) => self.expr(e),
                Node::Block(b) => self.block(b),
            }),
        }
    }
    fn function(&self, params: &[crate::program::Param], body: &mut Block) {
        let names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
        self.without(&names).block(body);
    }
    fn item(&self, item: &mut Item) {
        match item {
            Item::Function { params, body, .. } | Item::GenericFunction { params, body, .. } => {
                self.function(params, body)
            }
            Item::Impl { items, .. } | Item::Trait { items, .. } => {
                items.iter_mut().for_each(|i| self.item(i))
            }
            Item::Class { members, .. } => {
                for m in members {
                    match m {
                        ClassMember::Method { params, body, .. }
                        | ClassMember::Constructor { params, body, .. } => {
                            self.function(params, body)
                        }
                        ClassMember::Field(_) => {}
                    }
                }
            }
            Item::Test { body, .. } => self.block(body),
            Item::Stmt(s) => self.clone().stmt(s),
            _ => {}
        }
    }
}

// ------------------------------------------------------------------ lowering

struct Lower {
    native: bool,
    /// Variants whose fields travel in a record of their own.
    packed: HashSet<String>,
    /// Enum, variant, and its field names in order.
    enums: HashMap<(String, String), Vec<String>>,
    /// The type `Self` means.
    owner: Option<String>,
    next: usize,
}

fn record_name(path: &str) -> String {
    format!("{}Fields", path.replace("::", ""))
}

/// The parts between top-level commas.
fn split_top(body: &str) -> Vec<&str> {
    let (mut depth, mut start, mut parts) = (0i32, 0, Vec::new());
    for (i, c) in body.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&body[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&body[start..]);
    parts
        .into_iter()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect()
}

/// `Rect { w: int, h: Vec<int> }` as its name and fields.
fn named_fields(variant: &str) -> Option<(String, Vec<(String, String)>)> {
    let (name, rest) = variant.split_once('{')?;
    if name.contains('(') {
        return None;
    }
    let body = rest.trim_end().strip_suffix('}')?;
    let mut fields = Vec::new();
    for part in split_top(body) {
        let (field, ty) = part.split_once(':')?;
        fields.push((field.trim().to_owned(), ty.trim().to_owned()));
    }
    Some((name.trim().to_owned(), fields))
}

impl Lower {
    fn variants(&mut self, items: &mut [Item]) -> Check<Vec<Item>> {
        let mut records = Vec::new();
        for item in items {
            let Item::Enum {
                name,
                variants,
                span,
            } = item
            else {
                continue;
            };
            for v in variants {
                let tuple = v.contains('(') && !v.contains('{');
                if !tuple && !v.contains('{') {
                    continue;
                }
                let (variant, fields) = if tuple {
                    let (variant, rest) = v.split_once('(').unwrap_or((v, ""));
                    let types = split_top(rest.trim_end().strip_suffix(')').unwrap_or(rest));
                    let named = types.iter().enumerate();
                    (
                        variant.trim().to_owned(),
                        named
                            .map(|(i, t)| (format!("f{i}"), (*t).to_owned()))
                            .collect(),
                    )
                } else {
                    named_fields(v)
                        .ok_or_else(|| error(*span, format!("cannot read the variant `{v}`")))?
                };
                let path = format!("{name}::{variant}");
                if !tuple {
                    self.enums.insert(
                        (name.clone(), variant.clone()),
                        fields.iter().map(|f| f.0.clone()).collect(),
                    );
                }
                let types: Vec<_> = fields.iter().map(|f| f.1.clone()).collect();
                if self.native && fields.len() > 1 {
                    let record = record_name(&path);
                    records.push(Item::Struct {
                        name: record.clone(),
                        generics: None,
                        fields: types
                            .iter()
                            .enumerate()
                            .map(|(i, ty)| Field {
                                name: format!("f{i}"),
                                ty: Some(type_from_source(ty)),
                                span: *span,
                            })
                            .collect(),
                        span: *span,
                    });
                    self.packed.insert(path);
                    *v = format!("{variant}({record})");
                } else if !tuple {
                    *v = if types.is_empty() {
                        variant
                    } else {
                        format!("{variant}({})", types.join(", "))
                    };
                }
            }
        }
        Ok(records)
    }

    fn full_path(&self, path: &str) -> String {
        match (path.strip_prefix("Self::"), &self.owner) {
            (Some(rest), Some(owner)) => format!("{owner}::{rest}"),
            _ => path.to_owned(),
        }
    }

    /// A pattern on a packed variant takes the record, and its names read from it.
    fn unpack(&mut self, p: &mut Pattern, span: Span) -> Check<Scope> {
        let mut names = HashMap::new();
        if let Pattern::TupleStruct { name, elems } = p {
            let path = self.full_path(name);
            if self.packed.contains(&path) {
                *name = path;
                let whole = self.temporary();
                for (i, elem) in elems.iter().enumerate() {
                    match elem {
                        Pattern::Wildcard => {}
                        Pattern::Ident(name) if is_name(name) => {
                            names.insert(
                                name.clone(),
                                Expr::new(
                                    ExprKind::Member {
                                        base: Box::new(Expr::new(
                                            ExprKind::Ident(whole.clone()),
                                            span,
                                        )),
                                        field: format!("f{i}"),
                                        optional: false,
                                    },
                                    span,
                                ),
                            );
                        }
                        _ => {
                            return Err(error(
                                span,
                                "AOT takes names and `_` for the fields of an enum variant",
                            ))
                        }
                    }
                }
                *elems = vec![if names.is_empty() {
                    Pattern::Wildcard
                } else {
                    Pattern::Ident(whole)
                }];
            }
        }
        Ok(Scope(names))
    }

    /// The enum name written out, and the fields of a variant that names them.
    fn variant(&self, path: &str) -> Option<(String, &Vec<String>)> {
        let (owner, variant) = path.rsplit_once("::")?;
        let owner = match owner {
            "Self" => self.owner.clone()?,
            _ => owner.to_owned(),
        };
        let fields = self.enums.get(&(owner.clone(), variant.to_owned()))?;
        Some((format!("{owner}::{variant}"), fields))
    }

    fn pattern(&self, p: &mut Pattern, span: Span) -> Check<()> {
        match p {
            Pattern::Fields { name, fields, rest } => {
                let Some((path, order)) = self.variant(name) else {
                    return Err(error(
                        span,
                        format!("`{name}` is not an enum variant with named fields"),
                    ));
                };
                let mut elems = vec![None; order.len()];
                for (field, p) in fields.iter_mut() {
                    self.pattern(p, span)?;
                    let at = order
                        .iter()
                        .position(|f| f == field)
                        .ok_or_else(|| error(span, format!("`{path}` has no field `{field}`")))?;
                    elems[at] = Some(p.clone());
                }
                if !*rest && elems.iter().any(Option::is_none) {
                    return Err(error(
                        span,
                        format!("the pattern `{path}` leaves fields out; add `..`"),
                    ));
                }
                *p = Pattern::TupleStruct {
                    name: path,
                    elems: elems
                        .into_iter()
                        .map(|p| p.unwrap_or(Pattern::Wildcard))
                        .collect(),
                };
            }
            Pattern::Bind(_, p) => self.pattern(p, span)?,
            Pattern::TupleStruct { elems: list, .. } | Pattern::Tuple(list) | Pattern::Or(list) => {
                for p in list {
                    self.pattern(p, span)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn function(&mut self, body: &mut Block, returns: bool) -> Check<()> {
        self.block(body, returns)
    }

    fn item(&mut self, item: &mut Item) -> Check<()> {
        let returns = |ty: &Option<Type>| !matches!(ty, None | Some(Type::Unit));
        match item {
            Item::Function {
                body, return_type, ..
            }
            | Item::GenericFunction {
                body, return_type, ..
            } => self.function(body, returns(return_type)),
            Item::Impl { items, target, .. } => {
                self.owner = Some(target.clone());
                let result = items.iter_mut().try_for_each(|i| self.item(i));
                self.owner = None;
                result
            }
            Item::Trait { items, .. } => items.iter_mut().try_for_each(|i| self.item(i)),
            Item::Class { name, members, .. } => {
                self.owner = Some(name.clone());
                let result = members.iter_mut().try_for_each(|m| match m {
                    ClassMember::Method {
                        body, return_type, ..
                    } => self.function(body, returns(return_type)),
                    ClassMember::Constructor { body, .. } => self.function(body, false),
                    ClassMember::Field(_) => Ok(()),
                });
                self.owner = None;
                result
            }
            Item::Test { body, .. } => self.function(body, false),
            _ => Ok(()),
        }
    }

    /// `returns`: the value of the block is the function's, so an arm may return it itself.
    fn block(&mut self, b: &mut Block, returns: bool) -> Check<()> {
        if self.native {
            early_exit(b, returns);
        }
        let mut out = Vec::with_capacity(b.stmts.len());
        for s in std::mem::take(&mut b.stmts) {
            self.stmt(s, &mut out, returns)?;
        }
        if let Some(mut tail) = b.tail.take() {
            match self.chain(&mut tail)? {
                Some(chain) if returns => out.extend(chain.statement(tail.span, true)),
                Some(chain) => {
                    let (lets, value) = chain.value(tail.span);
                    out.extend(lets);
                    b.tail = Some(Box::new(value));
                }
                None => {
                    self.expr(&mut tail)?;
                    b.tail = Some(tail);
                }
            }
        }
        b.stmts = out;
        Ok(())
    }

    fn stmt(&mut self, mut s: Stmt, out: &mut Vec<Stmt>, _returns: bool) -> Check<()> {
        let span = s.span();
        match &mut s {
            Stmt::Expr(e) => {
                if let Some(chain) = self.chain(e)? {
                    out.extend(chain.statement(span, false));
                    return Ok(());
                }
                self.expr(e)?;
            }
            Stmt::Return { value: Some(e), .. } => {
                if let Some(chain) = self.chain(e)? {
                    out.extend(chain.statement(span, true));
                    return Ok(());
                }
                self.expr(e)?;
            }
            Stmt::Let { value: Some(e), .. } => {
                if let Some(chain) = self.chain(e)? {
                    let (lets, value) = chain.value(span);
                    out.extend(lets);
                    *e = value;
                } else {
                    self.expr(e)?;
                }
            }
            _ => self.inside(&mut s)?,
        }
        out.push(s);
        Ok(())
    }

    /// What a control statement holds.
    fn inside(&mut self, s: &mut Stmt) -> Check<()> {
        let span = s.span();
        if let Stmt::If {
            let_pattern: Some(p),
            then: body,
            ..
        }
        | Stmt::While {
            let_pattern: Some(p),
            body,
            ..
        } = s
        {
            self.pattern(p, span)?;
            self.unpack(p, span)?.block(body);
        }
        if let Stmt::If {
            let_pattern: Some(p),
            ..
        }
        | Stmt::While {
            let_pattern: Some(p),
            ..
        }
        | Stmt::Guard {
            let_pattern: Some(p),
            ..
        }
        | Stmt::For { pattern: p, .. } = s
        {
            self.pattern(p, span)?;
        }
        if let Stmt::If { els: Some(els), .. } = s {
            // `stmt_children` goes through it, except for its patterns.
            if let Stmt::If {
                let_pattern: Some(p),
                ..
            } = &mut **els
            {
                self.pattern(p, span)?;
            }
        }
        let mut result = Ok(());
        stmt_children(s, &mut |node| {
            if result.is_ok() {
                result = match node {
                    Node::Expr(e) => self.expr(e),
                    Node::Block(b) => self.block(b, false),
                };
            }
        });
        result
    }

    fn expr(&mut self, e: &mut Expr) -> Check<()> {
        if let Some(chain) = self.chain(e)? {
            let span = e.span;
            let (stmts, tail) = chain.value(span);
            *e = Expr::new(
                ExprKind::Block(Block {
                    stmts,
                    tail: Some(Box::new(tail)),
                    span,
                }),
                span,
            );
            return Ok(());
        }
        if let ExprKind::StructLit {
            name,
            fields,
            spread: None,
        } = &mut e.kind
        {
            if let Some((path, order)) = self.variant(name) {
                let order = order.clone();
                let mut args = Vec::new();
                for wanted in &order {
                    let at = fields
                        .iter()
                        .position(|(f, _)| f == wanted)
                        .ok_or_else(|| error(e.span, format!("`{path}` needs `{wanted}`")))?;
                    if at != 0 && !fields.iter().all(|(_, v)| plain(v)) {
                        return Err(error(
                            e.span,
                            format!("write the fields of `{path}` in the order of its declaration"),
                        ));
                    }
                    args.push(fields.remove(at).1);
                }
                if let Some((extra, _)) = fields.first() {
                    return Err(error(e.span, format!("`{path}` has no field `{extra}`")));
                }
                let callee = Expr::new(
                    ExprKind::Path {
                        segments: path.split("::").map(str::to_owned).collect(),
                    },
                    e.span,
                );
                e.kind = if args.is_empty() {
                    callee.kind
                } else {
                    ExprKind::Call {
                        callee: Box::new(callee),
                        args,
                        turbofish: None,
                    }
                };
            }
        }
        if let ExprKind::Match { arms, .. } = &mut e.kind {
            for arm in arms {
                self.pattern(&mut arm.pattern, arm.span)?;
                let names = self.unpack(&mut arm.pattern, arm.span)?;
                if let Some(guard) = &mut arm.guard {
                    names.expr(guard);
                }
                names.expr(&mut arm.body);
            }
        }
        // `Shape::Box(3, 4)`: the record goes in as one value.
        if let ExprKind::Call { callee, args, .. } = &mut e.kind {
            if let ExprKind::Path { segments } = &callee.kind {
                let path = self.full_path(&segments.join("::"));
                if self.packed.contains(&path) && args.len() > 1 {
                    let fields = args.drain(..).enumerate();
                    let fields = fields.map(|(i, a)| (format!("f{i}"), a)).collect();
                    args.push(Expr::new(
                        ExprKind::StructLit {
                            name: record_name(&path),
                            fields,
                            spread: None,
                        },
                        e.span,
                    ));
                }
            }
        }
        let mut result = Ok(());
        children(e, &mut |node| {
            if result.is_ok() {
                result = match node {
                    Node::Expr(e) => self.expr(e),
                    Node::Block(b) => self.block(b, false),
                };
            }
        });
        result
    }

    fn temporary(&mut self) -> String {
        self.next += 1;
        format!("__match{}", self.next)
    }

    /// A `match` on plain values as a chain of conditions; None keeps it a `match`.
    fn chain(&mut self, e: &mut Expr) -> Check<Option<Chain>> {
        let ExprKind::Match { scrutinee, arms } = &mut e.kind else {
            return Ok(None);
        };
        let special = arms
            .iter()
            .any(|a| a.guard.is_some() || needs_chain(&a.pattern));
        let last = arms
            .iter()
            .position(|a| a.guard.is_none() && irrefutable(&a.pattern));
        if !special || last.is_none() || !arms.iter().all(|a| scalar(&a.pattern)) {
            return Ok(None);
        }
        let last = last.unwrap_or_default();
        let width = match &scrutinee.kind {
            ExprKind::Tuple(list) => Some(list.len()),
            _ => None,
        };
        let fits = |p: &Pattern| fits(p, width);
        if !arms.iter().all(|a| fits(&a.pattern)) {
            return Ok(None);
        }
        // Each value once, in order, before any arm.
        let values = match std::mem::replace(&mut scrutinee.kind, ExprKind::Raw(String::new())) {
            ExprKind::Tuple(list) => list,
            kind => vec![Expr::new(kind, scrutinee.span)],
        };
        let (mut lets, mut subjects) = (Vec::new(), Vec::new());
        for mut value in values {
            self.expr(&mut value)?;
            let (span, name) = (value.span, self.temporary());
            subjects.push(Expr::new(ExprKind::Ident(name.clone()), span));
            lets.push(Stmt::Let {
                name,
                mutable: false,
                ty: None,
                value: Some(value),
                span,
            });
        }
        let mut branches = Vec::new();
        for MatchArm {
            pattern,
            guard,
            mut body,
            span,
        } in arms.drain(..).take(last + 1)
        {
            let (mut test, mut names) = (None, HashMap::new());
            conditions(
                &pattern,
                &subjects,
                width.is_some(),
                span,
                &mut test,
                &mut names,
            );
            let names = Scope(names);
            if let Some(mut guard) = guard {
                names.expr(&mut guard);
                self.expr(&mut guard)?;
                test = Some(both(test, guard));
            }
            names.expr(&mut body);
            let mut block = match body.kind {
                ExprKind::Block(b) => b,
                _ => Block {
                    span: body.span,
                    stmts: Vec::new(),
                    tail: Some(Box::new(body)),
                },
            };
            self.block(&mut block, false)?;
            branches.push((test, block));
        }
        Ok(Some(Chain { lets, branches }))
    }
}

fn leaves(b: &Block) -> bool {
    b.tail.is_none()
        && matches!(
            b.stmts.last(),
            Some(Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. })
        )
}

/// `if let P = e { ..; return x }` and what follows it, as `guard let P = e else { what
/// follows }` and then the body. Only when what follows leaves too.
fn early_exit(b: &mut Block, returns: bool) {
    let Some(at) = b.stmts.iter().position(
        |s| matches!(s, Stmt::If { let_pattern: Some(_), then, els: None, .. } if leaves(then)),
    ) else {
        return;
    };
    let mut rest = Block {
        stmts: b.stmts.split_off(at + 1),
        tail: b.tail.take(),
        span: b.span,
    };
    if returns {
        if let Some(tail) = rest.tail.take() {
            rest.stmts.push(Stmt::Return {
                span: tail.span,
                value: Some(*tail),
            });
        }
    }
    let Some(Stmt::If {
        cond,
        let_pattern,
        then,
        els,
        span,
    }) = b.stmts.pop()
    else {
        return;
    };
    if !leaves(&rest) {
        // Back as it was.
        b.stmts.push(Stmt::If {
            cond,
            let_pattern,
            then,
            els,
            span,
        });
        b.stmts.extend(rest.stmts);
        b.tail = rest.tail;
        return;
    }
    b.stmts.push(Stmt::Guard {
        cond,
        let_pattern,
        els: rest,
        span,
    });
    b.stmts.extend(then.stmts);
}

struct Chain {
    lets: Vec<Stmt>,
    /// The last one has no condition.
    branches: Vec<(Option<Expr>, Block)>,
}
impl Chain {
    fn statement(self, span: Span, returns: bool) -> Vec<Stmt> {
        let mut next = None;
        for (test, mut block) in self.branches.into_iter().rev() {
            if let Some(tail) = block.tail.take() {
                block.stmts.push(if returns {
                    Stmt::Return {
                        span: tail.span,
                        value: Some(*tail),
                    }
                } else {
                    Stmt::Expr(*tail)
                });
            }
            next = Some(Box::new(match test {
                Some(cond) => Stmt::If {
                    cond,
                    let_pattern: None,
                    then: block,
                    els: next,
                    span,
                },
                None => Stmt::BlockStmt(block),
            }));
        }
        let mut out = self.lets;
        match next.map(|n| *n) {
            // Only an irrefutable arm.
            Some(Stmt::BlockStmt(b)) => out.extend(b.stmts),
            Some(s) => out.push(s),
            None => {}
        }
        out
    }
    fn value(self, span: Span) -> (Vec<Stmt>, Expr) {
        let mut next: Option<Expr> = None;
        for (test, block) in self.branches.into_iter().rev() {
            let then = Expr::new(ExprKind::Block(block), span);
            next = Some(match test {
                Some(cond) => Expr::new(
                    ExprKind::If {
                        cond: Box::new(cond),
                        then: Box::new(then),
                        els: next.map(Box::new),
                    },
                    span,
                ),
                None => then,
            });
        }
        (
            self.lets,
            next.unwrap_or_else(|| Expr::new(ExprKind::Raw(String::new()), span)),
        )
    }
}

/// Without a call or an assignment, so its place among others does not matter.
fn plain(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Literal(_) | ExprKind::Ident(_) | ExprKind::Path { .. } => true,
        ExprKind::Member { base, .. } => plain(base),
        ExprKind::Unary { expr, .. } => plain(expr),
        _ => false,
    }
}
fn is_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_lowercase() || c == '_')
}
fn needs_chain(p: &Pattern) -> bool {
    match p {
        Pattern::Range { .. } | Pattern::Tuple(_) | Pattern::Bind(..) => true,
        Pattern::Or(list) => list.iter().any(needs_chain),
        _ => false,
    }
}
fn irrefutable(p: &Pattern) -> bool {
    match p {
        Pattern::Wildcard => true,
        Pattern::Ident(name) => is_name(name),
        Pattern::Bind(_, p) => irrefutable(p),
        Pattern::Tuple(list) => list.iter().all(irrefutable),
        Pattern::Or(list) => list.iter().any(irrefutable),
        _ => false,
    }
}
fn scalar(p: &Pattern) -> bool {
    match p {
        Pattern::Wildcard | Pattern::Range { .. } => true,
        Pattern::Literal(Literal::Str(s)) => s.parts.iter().all(|p| matches!(p, StrPart::Lit(_))),
        Pattern::Literal(_) => true,
        Pattern::Ident(name) => is_name(name),
        Pattern::Bind(_, p) => scalar(p),
        Pattern::Tuple(list) => list.iter().all(scalar),
        Pattern::Or(list) => {
            let mut names = Vec::new();
            bound(p, &mut names);
            names.is_empty() && list.iter().all(scalar)
        }
        Pattern::TupleStruct { .. } | Pattern::Fields { .. } => false,
    }
}
/// A tuple pattern only stands for the whole of a tuple of the same size.
fn fits(p: &Pattern, width: Option<usize>) -> bool {
    match (p, width) {
        (Pattern::Tuple(list), Some(n)) => list.len() == n && list.iter().all(|p| fits(p, None)),
        (Pattern::Tuple(_), None) => false,
        (Pattern::Or(list), _) => list.iter().all(|p| fits(p, width)),
        (Pattern::Bind(_, p), None) => fits(p, None),
        (Pattern::Wildcard, _) => true,
        (_, None) => true,
        (_, Some(_)) => false,
    }
}
fn both(a: Option<Expr>, b: Expr) -> Expr {
    join(BinOp::And, a, b)
}
fn join(op: BinOp, a: Option<Expr>, b: Expr) -> Expr {
    match a {
        None => b,
        Some(a) => {
            let span = b.span;
            Expr::new(
                ExprKind::Binary {
                    op,
                    lhs: Box::new(a),
                    rhs: Box::new(b),
                },
                span,
            )
        }
    }
}
fn conditions(
    p: &Pattern,
    subjects: &[Expr],
    tuple: bool,
    span: Span,
    test: &mut Option<Expr>,
    names: &mut HashMap<String, Expr>,
) {
    let compare = |op, value: Literal| {
        Expr::new(
            ExprKind::Binary {
                op,
                lhs: Box::new(subjects[0].clone()),
                rhs: Box::new(Expr::new(ExprKind::Literal(value), span)),
            },
            span,
        )
    };
    match p {
        Pattern::Tuple(list) if tuple => {
            for (p, subject) in list.iter().zip(subjects) {
                conditions(p, std::slice::from_ref(subject), false, span, test, names);
            }
        }
        Pattern::Ident(name) => {
            names.insert(name.clone(), subjects[0].clone());
        }
        Pattern::Bind(name, p) => {
            names.insert(name.clone(), subjects[0].clone());
            conditions(p, subjects, tuple, span, test, names);
        }
        Pattern::Literal(l) => *test = Some(both(test.take(), compare(BinOp::Eq, l.clone()))),
        Pattern::Range { first, last } => {
            for (op, bound) in [(BinOp::Ge, first), (BinOp::Le, last)] {
                if let Some(n) = bound {
                    *test = Some(both(test.take(), compare(op, Literal::Int(*n))));
                }
            }
        }
        Pattern::Or(list) => {
            let mut any = None;
            for p in list {
                let mut one = None;
                conditions(p, subjects, tuple, span, &mut one, names);
                match one {
                    Some(one) => any = Some(join(BinOp::Or, any, one)),
                    // One of them always holds.
                    None => return,
                }
            }
            if let Some(any) = any {
                *test = Some(both(test.take(), any));
            }
        }
        Pattern::Wildcard | Pattern::Tuple(_) => {}
        Pattern::TupleStruct { .. } | Pattern::Fields { .. } => {}
    }
}
