//! The last lowering tried for a program every other native path refused.
//!
//! It gives the builtin methods and value forms of the VM a static shape:
//! `Option`, `Result`, tuples and enums become records, vectors of anything
//! but `int` and `bool` become vectors of integer lanes, and `match`,
//! `if let`, `??`, `?` and closure adapters become ordinary statements.
//! Programs the established paths accept never reach this pass.
use super::ast_walk::{
    self, assign, bind, block, boolean, branch, call, field, ident, index, int, method, not, text,
};
use super::{Check, NATIVE_TEXT_PACK, NATIVE_TEXT_UNPACK};
use mikasa_syntax::{
    ast::Span,
    expr::{
        self, AssignOp, BinOp, Block, Expr, ExprKind as E, Literal, MatchArm, Pattern, Stmt,
        StrPart, Type, UnOp,
    },
    program::{Field, Item, Param, Program},
};
use std::collections::{HashMap, HashSet};

mod control;
mod methods;

/// A bundled export bound to a name of the program.
pub(crate) struct Import {
    pub name: &'static str,
    pub target: &'static str,
    pub texts: bool,
    pub takes_texts: Option<usize>,
}

fn error(at: Span, message: impl std::fmt::Display) -> String {
    format!("native values @ {}..{}: {message}", at.start, at.end)
}

#[derive(Clone, PartialEq, Debug)]
enum Ty {
    Int,
    Bool,
    Float,
    Str,
    Unit,
    Vec(Box<Ty>),
    Opt(Box<Ty>),
    Res(Box<Ty>, Box<Ty>),
    Tup(Vec<Ty>),
    Rec(String),
    Enum(String),
    /// Not decided yet: the payload of a bare `None`, the items of `[]`.
    Open,
    /// Something this pass does not follow.
    Opaque,
}

impl Ty {
    fn vec(t: Ty) -> Ty {
        Ty::Vec(Box::new(t))
    }
    fn opt(t: Ty) -> Ty {
        Ty::Opt(Box::new(t))
    }
    fn res(a: Ty, b: Ty) -> Ty {
        Ty::Res(Box::new(a), Box::new(b))
    }
    fn scalar(&self) -> bool {
        matches!(self, Ty::Int | Ty::Bool | Ty::Float | Ty::Str)
    }
    fn composite(&self) -> bool {
        matches!(
            self,
            Ty::Opt(_) | Ty::Res(..) | Ty::Tup(_) | Ty::Rec(_) | Ty::Enum(_)
        )
    }
    fn wrapped(&self) -> bool {
        matches!(self, Ty::Opt(_) | Ty::Res(..))
    }
    fn open(&self) -> bool {
        match self {
            Ty::Open => true,
            Ty::Vec(t) | Ty::Opt(t) => t.open(),
            Ty::Res(a, b) => a.open() || b.open(),
            Ty::Tup(ts) => ts.iter().any(Ty::open),
            _ => false,
        }
    }
    fn opaque(&self) -> bool {
        match self {
            Ty::Opaque => true,
            Ty::Vec(t) | Ty::Opt(t) => t.opaque(),
            Ty::Res(a, b) => a.opaque() || b.opaque(),
            Ty::Tup(ts) => ts.iter().any(Ty::opaque),
            _ => false,
        }
    }
    /// Fill the open parts of `self` from `other`.
    fn fill(&self, other: &Ty) -> Ty {
        match (self, other) {
            (Ty::Open, o) => o.clone(),
            (Ty::Vec(a), Ty::Vec(b)) => Ty::vec(a.fill(b)),
            (Ty::Opt(a), Ty::Opt(b)) => Ty::opt(a.fill(b)),
            (Ty::Res(a, b), Ty::Res(c, d)) => Ty::res(a.fill(c), b.fill(d)),
            (Ty::Tup(a), Ty::Tup(b)) if a.len() == b.len() => {
                Ty::Tup(a.iter().zip(b).map(|(a, b)| a.fill(b)).collect())
            }
            _ => self.clone(),
        }
    }
    /// Decide what nothing else decided.
    fn settle(&self) -> Ty {
        match self {
            Ty::Open => Ty::Int,
            Ty::Vec(t) => Ty::vec(t.settle()),
            Ty::Opt(t) => Ty::opt(t.settle()),
            Ty::Res(a, b) => Ty::res(
                a.settle(),
                if **b == Ty::Open { Ty::Str } else { b.settle() },
            ),
            Ty::Tup(ts) => Ty::Tup(ts.iter().map(Ty::settle).collect()),
            _ => self.clone(),
        }
    }
    fn inner(&self) -> Ty {
        match self {
            Ty::Vec(t) | Ty::Opt(t) | Ty::Res(t, _) => (**t).clone(),
            _ => Ty::Opaque,
        }
    }
    fn failure(&self) -> Ty {
        match self {
            Ty::Res(_, t) => (**t).clone(),
            _ => Ty::Opaque,
        }
    }
    fn key(&self) -> String {
        match self {
            Ty::Int => "i".into(),
            Ty::Bool => "b".into(),
            Ty::Float => "f".into(),
            Ty::Str => "s".into(),
            Ty::Unit => "u".into(),
            Ty::Vec(t) => format!("V{}", t.key()),
            Ty::Opt(t) => format!("O{}", t.key()),
            Ty::Res(a, b) => format!("R{}_{}", a.key(), b.key()),
            Ty::Tup(ts) => format!(
                "T{}_{}_",
                ts.len(),
                ts.iter().map(Ty::key).collect::<Vec<_>>().join("_")
            ),
            Ty::Rec(n) | Ty::Enum(n) => format!("N{}{n}", n.len()),
            Ty::Open | Ty::Opaque => "x".into(),
        }
    }
}

/// Split `a, (b, c), Vec<d>` at the commas of the outer level.
fn split_types(list: &str) -> Vec<&str> {
    let (mut parts, mut depth, mut start) = (Vec::new(), 0, 0);
    for (i, c) in list.char_indices() {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(list[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    let last = list[start..].trim();
    if !last.is_empty() {
        parts.push(last);
    }
    parts
}

/// Whether a declared type is a reference, and whether it is exclusive.
fn reference(ty: &Type) -> Option<(bool, Type)> {
    let Type::Named(name, args) = ty else {
        return None;
    };
    let rest = name.strip_prefix('&')?.trim_start();
    let (exclusive, rest) = match rest.strip_prefix("mut ") {
        Some(rest) => (true, rest.trim_start()),
        None => (false, rest),
    };
    if !args.is_empty() {
        return Some((exclusive, Type::Named(rest.into(), args.clone())));
    }
    Some((exclusive, expr::type_from_source(rest)))
}

fn bare(e: &Expr) -> Option<&str> {
    match &e.kind {
        E::Ident(n) => Some(n),
        _ => None,
    }
}

fn literal(e: &Expr) -> Option<String> {
    match &e.kind {
        E::Literal(Literal::Str(t)) => t
            .parts
            .iter()
            .map(|p| match p {
                StrPart::Lit(s) => Some(s.as_str()),
                StrPart::Expr(_) => None,
            })
            .collect(),
        _ => None,
    }
}

fn method_call(e: &Expr) -> Option<(&Expr, &str, &[Expr])> {
    match &e.kind {
        E::Call { callee, args, .. } => match &callee.kind {
            E::Member { base, field, .. } => Some((base, field, args)),
            _ => None,
        },
        _ => None,
    }
}

fn bin(op: BinOp, a: Expr, b: Expr) -> Expr {
    let at = a.span;
    ast_walk::binary(op, a, b, at)
}

fn borrow(e: Expr, exclusive: bool) -> Expr {
    let at = e.span;
    Expr::new(
        E::Unary {
            op: if exclusive { UnOp::RefMut } else { UnOp::Ref },
            expr: Box::new(e),
        },
        at,
    )
}

fn ret(value: Expr) -> Stmt {
    let span = value.span;
    Stmt::Return {
        value: Some(value),
        span,
    }
}

fn named(name: &str) -> Type {
    Type::Named(name.into(), vec![])
}

fn record(name: &str, fields: Vec<(String, Expr)>, at: Span) -> Expr {
    Expr::new(
        E::StructLit {
            name: name.into(),
            fields,
            spread: None,
        },
        at,
    )
}

fn float(v: f64, at: Span) -> Expr {
    Expr::new(E::Literal(Literal::Float(v)), at)
}

fn each(var: &str, count: Expr, body: Vec<Stmt>) -> Stmt {
    let span = count.span;
    Stmt::For {
        pattern: Pattern::Ident(var.into()),
        iter: Expr::new(
            E::Range {
                start: Box::new(int(0, span)),
                end: Box::new(count),
                inclusive: false,
            },
            span,
        ),
        body: block(body, span),
        span,
    }
}

fn length(v: Expr) -> Expr {
    let at = v.span;
    method(v, "len", vec![], at)
}

fn push(v: Expr, item: Expr) -> Stmt {
    let at = v.span;
    Stmt::Expr(method(v, "push", vec![item], at))
}

fn concat(parts: Vec<Expr>, at: Span) -> Expr {
    parts
        .into_iter()
        .filter(|p| literal(p).is_none_or(|s| !s.is_empty()))
        .reduce(|a, b| bin(BinOp::Add, a, b))
        .unwrap_or_else(|| text("", at))
}

fn all_of(tests: Vec<Expr>, at: Span) -> Expr {
    tests
        .into_iter()
        .reduce(|a, b| bin(BinOp::And, a, b))
        .unwrap_or_else(|| boolean(true, at))
}

fn function(name: &str, params: Vec<(&str, Type)>, result: Type, stmts: Vec<Stmt>) -> Item {
    let span = Span::default();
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
        body: block(stmts, span),
        span,
    }
}

/// Whether control never falls through the end of `stmts`.
fn leaves(stmts: &[Stmt]) -> bool {
    fn one(s: &Stmt) -> bool {
        match s {
            Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => true,
            Stmt::BlockStmt(b) => leaves(&b.stmts),
            Stmt::If {
                then,
                els: Some(els),
                ..
            } => leaves(&then.stmts) && one(els),
            _ => false,
        }
    }
    stmts.iter().any(one)
}

/// A lowered expression and the type of its value.
type Val = (Expr, Ty);

#[derive(Clone, Copy, PartialEq)]
enum Pass {
    Value,
    Shared,
    Exclusive,
}

#[derive(Clone)]
struct Sig {
    target: String,
    params: Vec<(Ty, Pass)>,
    result: Ty,
    /// The result was not declared and is learned from the body.
    guessed: bool,
}

#[derive(Clone)]
struct Local {
    name: String,
    ty: Ty,
    mutable: bool,
    /// Key under which a later use teaches the type of this binding.
    hint: String,
    closure: Option<(Vec<String>, Expr)>,
}

/// What one run of the pass learned for the next.
#[derive(Default, Clone)]
struct Learned {
    types: HashMap<String, Ty>,
    changed: bool,
}

impl Learned {
    fn teach(&mut self, key: &str, ty: &Ty) {
        if *ty == Ty::Open || ty.opaque() {
            return;
        }
        let next = match self.types.get(key) {
            Some(known) => known.fill(ty),
            None => ty.clone(),
        };
        if self.types.get(key) != Some(&next) {
            self.types.insert(key.into(), next);
            self.changed = true;
        }
    }
}

struct Lower {
    records: HashMap<String, Vec<(String, Ty)>>,
    enums: HashMap<String, Vec<(String, Vec<Ty>)>>,
    functions: HashMap<String, Sig>,
    library: HashMap<String, Sig>,
    /// Names of user methods turned into `{owner}_{method}`.
    methods: HashSet<(String, String)>,
    writebacks: HashSet<String>,
    /// Records in which the loader packed the values of a variant.
    packed: HashSet<String>,
    /// Statements a generated helper needs before its body.
    prelude: Vec<Stmt>,
    made: HashSet<String>,
    items: Vec<Item>,
    used: HashSet<String>,
    learned: Learned,
    last: bool,
    stop: &'static str,
    check: &'static str,
    scopes: Vec<HashMap<String, Local>>,
    taken: HashSet<String>,
    result: Ty,
    current: String,
    next: usize,
    /// Inside the body of an inlined closure.
    inlined: usize,
    /// Where `return` inside the current inlined closure goes.
    exit: Option<control::Dest>,
    /// Loops opened inside that closure.
    loops: usize,
    /// What `return` gave while the type of a closure was being found.
    seen: Option<Ty>,
}

/// Lower `program` and the bundled functions it reaches. Returns the names
/// of those functions.
pub(crate) fn lower(
    program: &mut Program,
    library: &mut Vec<Item>,
    imports: &[Import],
    hosted: bool,
) -> Check<Vec<String>> {
    if let Some(e) = program.errors.first() {
        return Err(error(e.span, &e.message));
    }
    if mikasa_syntax::derives::first_explicit(&program.source).is_some()
        || mikasa_syntax::repr::has_explicit(&program.source)
    {
        return Err("derived and repr types keep their own rules".into());
    }
    let mut writebacks = super::source_forms::lower_methods(program)?;
    if crate::generics::has_fx(program) {
        return Err("effect plans keep their own rules".into());
    }
    crate::generics::expand(program)?;
    for item in &program.items {
        match item {
            Item::Function {
                body,
                return_type,
                is_unsafe,
                span,
                ..
            } => {
                if *is_unsafe || matches!(body.stmts.first(), Some(Stmt::Contracts { .. })) {
                    return Err(error(*span, "contracts and unsafe code keep their rules"));
                }
                if matches!(return_type, Some(Type::Named(n, _)) if n.starts_with("Pure<") || n.starts_with("IO<"))
                {
                    return Err(error(*span, "effect types keep their own rules"));
                }
            }
            Item::Struct { generics: None, .. } | Item::Enum { .. } | Item::Test { .. } => {}
            Item::Stmt(s) => {
                let fixed = matches!(s, Stmt::Expr(e) if ast_walk::callee(e) == Some(mikasa_syntax::rust_forms::statics::STORE));
                if !fixed {
                    return Err(error(s.span(), "statements outside functions beside main"));
                }
            }
            _ => return Err("this program keeps the rules of its own lowering".into()),
        }
    }
    let mut learned = Learned::default();
    let mut round = 0;
    let (done, lib) = loop {
        let last = round >= 5;
        learned.changed = false;
        let mut pass = Lower::new(program, library, imports, hosted, learned.clone(), last)?;
        pass.writebacks = writebacks.clone();
        let mut out = program.clone();
        let mut lib = library.clone();
        let outcome = pass.run(&mut out, &mut lib, &writebacks);
        learned = pass.learned.clone();
        if learned.changed && !last {
            round += 1;
            continue;
        }
        if outcome.is_err() && !last {
            round = 5;
            continue;
        }
        outcome?;
        break (out, (lib, pass));
    };
    let (lib, mut pass) = lib;
    *program = done;
    *library = lib;
    // Mutating methods keep their writeback through the marker below.
    if !writebacks.is_empty() {
        let mut names: Vec<String> = writebacks.drain().collect();
        names.sort();
        program.items.push(Item::Import {
            kind: mikasa_syntax::program::ImportKind::Items(names),
            path: WRITEBACKS.into(),
            span: Span::default(),
        });
    }
    program.items.extend(std::mem::take(&mut pass.items));
    let mut used: Vec<String> = pass.used.into_iter().collect();
    used.sort();
    Ok(used)
}

/// Whether a `for` loop of `program` walks the variable `name`.
pub(crate) fn walks(program: &Program, name: &str) -> bool {
    let mut found = false;
    for item in &program.items {
        if let Item::Function { body, .. } = item {
            let _ = ast_walk::each_stmt_mut(&mut body.clone(), &mut |s| {
                found |= matches!(s, Stmt::For { iter, .. } if bare(iter) == Some(name));
                Ok(())
            });
        }
    }
    found
}

/// Whether a block used as an operand holds a `return`, `break` or `continue`.
pub(crate) fn leaves_operand(program: &Program) -> bool {
    fn leaves(b: &Block) -> bool {
        let mut found = false;
        let _ = ast_walk::each_stmt_mut(&mut b.clone(), &mut |s| {
            found |= matches!(
                s,
                Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. }
            );
            Ok(())
        });
        found
    }
    fn operand(e: &Expr) -> bool {
        match &e.kind {
            E::Block(b) => leaves(b),
            _ => visit(e),
        }
    }
    fn arm(e: &Expr) -> bool {
        match &e.kind {
            E::Block(b) => inside(b),
            _ => visit(e),
        }
    }
    fn visit(e: &Expr) -> bool {
        let mut found = false;
        match &e.kind {
            E::Match { scrutinee, arms } => {
                found = operand(scrutinee) || arms.iter().any(|a| arm(&a.body));
            }
            E::If { cond, then, els } => {
                found = operand(cond) || arm(then) || els.as_deref().is_some_and(arm);
            }
            E::Ternary { cond, then, els } => found = operand(cond) || arm(then) || arm(els),
            E::Closure { body, .. } => found = arm(body),
            E::Block(b) => found = inside(b),
            _ => ast_walk::children(e, &mut |c| found = found || operand(c)),
        }
        found
    }
    fn inside(b: &Block) -> bool {
        let mut found = b.tail.as_deref().is_some_and(arm);
        let mut copy = block(b.stmts.clone(), b.span);
        let _ = ast_walk::each_stmt_mut(&mut copy, &mut |s| {
            match s {
                Stmt::Let { value: Some(v), .. } | Stmt::Return { value: Some(v), .. } => {
                    found |= operand(v)
                }
                Stmt::Expr(v) => found |= visit(v),
                Stmt::If { cond, .. } | Stmt::While { cond, .. } => found |= operand(cond),
                _ => {}
            }
            Ok(())
        });
        found
    }
    program
        .items
        .iter()
        .any(|item| matches!(item, Item::Function { body, .. } if inside(body)))
}

/// The value a class field holds before its constructor runs.
pub(super) const BLANK: &str = "<native blank>";

/// Carries the mutating methods to [`super::source_forms::lower`].
pub(super) const WRITEBACKS: &str = "<native writebacks>";

impl Lower {
    fn new(
        program: &Program,
        library: &[Item],
        imports: &[Import],
        hosted: bool,
        learned: Learned,
        last: bool,
    ) -> Check<Self> {
        let mut pass = Lower {
            records: HashMap::new(),
            enums: HashMap::new(),
            functions: HashMap::new(),
            library: HashMap::new(),
            methods: HashSet::new(),
            writebacks: HashSet::new(),
            packed: HashSet::new(),
            prelude: vec![],
            made: HashSet::new(),
            items: vec![],
            used: HashSet::new(),
            learned,
            last,
            stop: if hosted { "__mk_fail" } else { "__mk_std_stop" },
            check: if hosted {
                "__mk_assert"
            } else {
                "__mk_std_assert"
            },
            scopes: vec![],
            taken: HashSet::new(),
            result: Ty::Unit,
            current: String::new(),
            next: 0,
            inlined: 0,
            exit: None,
            loops: 0,
            seen: None,
        };
        for item in &program.items {
            match item {
                Item::Struct { name, .. } => {
                    pass.records.insert(name.clone(), vec![]);
                }
                Item::Enum { name, variants, .. } => {
                    if variants.iter().any(|v| {
                        matches!(v.split('(').next(), Some("Some" | "None" | "Ok" | "Err"))
                    }) {
                        return Err(format!("enum `{name}` reuses a builtin variant"));
                    }
                    pass.enums.insert(name.clone(), vec![]);
                }
                _ => {}
            }
        }
        pass.records.insert(
            crate::native_cli::library::PAIR.into(),
            vec![("_0".into(), Ty::Str), ("_1".into(), Ty::Str)],
        );
        for item in &program.items {
            match item {
                Item::Struct { name, fields, .. } => {
                    let mut list = vec![];
                    for f in fields {
                        let ty = f.ty.as_ref().map_or(Ty::Opaque, |t| pass.ty(t));
                        if !pass.storable(&ty) {
                            return Err(error(f.span, "unsupported record field"));
                        }
                        list.push((f.name.clone(), ty));
                    }
                    if list.is_empty() {
                        return Err(format!("empty record `{name}`"));
                    }
                    pass.records.insert(name.clone(), list);
                }
                Item::Enum {
                    name,
                    variants,
                    span,
                } => {
                    let mut list = vec![];
                    for v in variants {
                        if v.contains('{') {
                            return Err(error(*span, "named variant fields"));
                        }
                        let (id, payload) = match v.split_once('(') {
                            Some((id, rest)) => (
                                id.trim(),
                                split_types(rest.trim_end().trim_end_matches(')'))
                                    .into_iter()
                                    .map(|t| pass.ty(&expr::type_from_source(t)))
                                    .collect(),
                            ),
                            None => (v.trim(), vec![]),
                        };
                        if payload.iter().any(|t| !pass.storable(t)) {
                            return Err(error(*span, "unsupported variant payload"));
                        }
                        list.push((id.to_owned(), payload));
                    }
                    if list.is_empty() {
                        return Err(error(*span, "empty enum"));
                    }
                    pass.enums.insert(name.clone(), list);
                }
                _ => {}
            }
        }
        for (name, list) in &mut pass.enums {
            for (v, payload) in list.iter_mut() {
                if let [Ty::Rec(r)] = payload.as_slice() {
                    let inner = &pass.records[r];
                    let packed = *r == format!("{name}{v}Fields")
                        && inner.len() > 1
                        && inner
                            .iter()
                            .enumerate()
                            .all(|(i, (f, _))| *f == format!("f{i}"));
                    if packed {
                        pass.packed.insert(r.clone());
                        *payload = inner.iter().map(|(_, t)| t.clone()).collect();
                    }
                }
            }
        }
        for name in pass.records.keys().chain(pass.enums.keys()) {
            let ty = if pass.records.contains_key(name) {
                Ty::Rec(name.clone())
            } else {
                Ty::Enum(name.clone())
            };
            if pass.width(&ty, 0) > 64 {
                return Err(format!("`{name}` is recursive or too large"));
            }
        }
        for (name, f, t) in [
            ("__mkv_Path", "path", Ty::Str),
            ("__mkv_Instant", "nanos", Ty::Int),
            ("__mkv_Duration", "nanos", Ty::Int),
        ] {
            pass.records.insert(name.into(), vec![(f.into(), t)]);
        }
        for item in library {
            if let Item::Function {
                name,
                params,
                return_type,
                ..
            } = item
            {
                let mut sig = pass.sig(name, params, return_type.as_ref());
                sig.guessed = false;
                pass.library.insert(name.clone(), sig);
            }
        }
        for item in &program.items {
            if let Item::Function {
                name,
                params,
                return_type,
                body,
                ..
            } = item
            {
                let mut sig = pass.sig(name, params, return_type.as_ref());
                if sig.result.opaque() || sig.params.iter().any(|(t, _)| t.opaque()) {
                    return Err(format!("the signature of `{name}` keeps its own rules"));
                }
                if name == "main" || !returns_value(body) {
                    sig.guessed = false;
                }
                if sig.guessed
                    && last
                    && pass.learned.types.get(&format!("{name}#")) == Some(&Ty::Unit)
                {
                    sig.guessed = false;
                }
                for (i, (ty, _)) in sig.params.iter_mut().enumerate() {
                    if *ty == Ty::Open {
                        if let Some(t) = pass.learned.types.get(&format!("{name}#{i}")) {
                            *ty = t.clone();
                        }
                    }
                }
                if sig.guessed {
                    if let Some(t) = pass.learned.types.get(&format!("{name}#")) {
                        sig.result = t.clone();
                    }
                }
                for owner in pass.records.keys().chain(pass.enums.keys()) {
                    if let Some(m) = name
                        .strip_prefix(owner.as_str())
                        .and_then(|r| r.strip_prefix('_'))
                    {
                        pass.methods.insert((owner.clone(), m.to_owned()));
                    }
                }
                pass.functions.insert(name.clone(), sig);
            }
        }
        for import in imports {
            let mut sig =
                pass.library.get(import.target).cloned().ok_or_else(|| {
                    format!("missing bundled native function `{}`", import.target)
                })?;
            if import.texts {
                sig.result = Ty::vec(Ty::Str);
            }
            if let Some(i) = import.takes_texts {
                sig.params[i].0 = Ty::vec(Ty::Str);
            }
            pass.functions.insert(import.name.into(), sig);
        }
        Ok(pass)
    }

    fn storable(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Int | Ty::Bool | Ty::Float | Ty::Str | Ty::Unit | Ty::Rec(_) | Ty::Enum(_) => true,
            Ty::Opt(t) => self.storable(t),
            Ty::Res(a, b) => self.storable(a) && self.storable(b),
            Ty::Tup(ts) => !ts.is_empty() && ts.iter().all(|t| self.storable(t)),
            Ty::Vec(t) => self.storable(t),
            _ => false,
        }
    }

    fn width(&self, ty: &Ty, depth: usize) -> usize {
        if depth > 24 {
            return 1000;
        }
        if !ty.composite() {
            return 1;
        }
        let mut total = 0;
        for (_, t) in self.fields(ty) {
            total += self.width(&t, depth + 1);
            if total > 1000 {
                break;
            }
        }
        total
    }

    fn sig(&self, name: &str, params: &[Param], result: Option<&Type>) -> Sig {
        let params = params
            .iter()
            .map(|p| match &p.ty {
                None | Some(Type::Unknown) => (Ty::Open, Pass::Value),
                Some(t) => match reference(t) {
                    Some((exclusive, inner)) => {
                        let ty = self.ty(&inner);
                        let how = match (&ty, exclusive) {
                            (Ty::Vec(_) | Ty::Rec(_) | Ty::Opaque, true) => Pass::Exclusive,
                            (Ty::Vec(_) | Ty::Opaque, false) => Pass::Shared,
                            (Ty::Int | Ty::Bool | Ty::Float, _) => {
                                return (Ty::Opaque, Pass::Value)
                            }
                            _ => Pass::Value,
                        };
                        (ty, how)
                    }
                    None => (self.ty(t), Pass::Value),
                },
            })
            .collect();
        let guessed = matches!(result, None | Some(Type::Unknown));
        Sig {
            target: name.into(),
            params,
            result: if guessed {
                Ty::Unit
            } else {
                self.ty(result.unwrap())
            },
            guessed,
        }
    }

    fn ty(&self, t: &Type) -> Ty {
        match t {
            Type::Int => Ty::Int,
            Type::Bool => Ty::Bool,
            Type::Float => Ty::Float,
            Type::Str => Ty::Str,
            Type::Unit => Ty::Unit,
            Type::Vec(t) => Ty::vec(self.ty(t)),
            Type::Option(t) => Ty::opt(self.ty(t)),
            Type::Named(name, args) => {
                let name = name.trim();
                let generic = |head: &str| -> Option<Vec<Ty>> {
                    if name == head && !args.is_empty() {
                        return Some(args.iter().map(|a| self.ty(a)).collect());
                    }
                    let rest = name.strip_prefix(head)?.trim_start();
                    let rest = rest.strip_prefix('<')?.strip_suffix('>')?;
                    Some(
                        split_types(rest)
                            .into_iter()
                            .map(|t| self.ty(&expr::type_from_source(t)))
                            .collect(),
                    )
                };
                if let Some(rest) = name.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
                    let parts: Vec<Ty> = split_types(rest)
                        .into_iter()
                        .map(|t| self.ty(&expr::type_from_source(t)))
                        .collect();
                    return if parts.is_empty() {
                        Ty::Unit
                    } else {
                        Ty::Tup(parts)
                    };
                }
                if let Some(mut a) = generic("Result") {
                    if a.len() == 2 {
                        let e = a.pop().unwrap();
                        return Ty::res(a.pop().unwrap(), e);
                    }
                }
                if let Some(mut a) = generic("Option") {
                    if a.len() == 1 {
                        return Ty::opt(a.pop().unwrap());
                    }
                }
                if let Some(mut a) = generic("Vec") {
                    if a.len() == 1 {
                        return Ty::vec(a.pop().unwrap());
                    }
                }
                if !args.is_empty() {
                    return Ty::Opaque;
                }
                match name {
                    "String" | "str" | "string" => Ty::Str,
                    "void" | "unit" => Ty::Unit,
                    n if n == crate::native_cli::library::PAIR => Ty::Tup(vec![Ty::Str, Ty::Str]),
                    n if self.records.contains_key(n) => Ty::Rec(n.into()),
                    n if self.enums.contains_key(n) => Ty::Enum(n.into()),
                    _ => Ty::Opaque,
                }
            }
            Type::Unknown => Ty::Open,
            _ => Ty::Opaque,
        }
    }

    // ------------------------------------------------------------ shapes

    /// The fields of the record that holds a composite value.
    fn fields(&self, ty: &Ty) -> Vec<(String, Ty)> {
        match ty {
            Ty::Opt(t) => vec![("tag".into(), Ty::Bool), ("v".into(), (**t).clone())],
            Ty::Res(a, b) => vec![
                ("tag".into(), Ty::Bool),
                ("v".into(), (**a).clone()),
                ("e".into(), (**b).clone()),
            ],
            Ty::Tup(ts) => ts
                .iter()
                .enumerate()
                .map(|(i, t)| (format!("_{i}"), t.clone()))
                .collect(),
            Ty::Rec(n) => self.records.get(n).cloned().unwrap_or_default(),
            Ty::Enum(n) => {
                let mut out = vec![("tag".to_owned(), Ty::Int)];
                for (i, (_, payload)) in self.enums[n].iter().enumerate() {
                    for (j, t) in payload.iter().enumerate() {
                        out.push((format!("p{i}_{j}"), t.clone()));
                    }
                }
                out
            }
            _ => vec![],
        }
    }

    fn shape(&mut self, ty: &Ty) -> String {
        let name = match ty {
            Ty::Rec(n) if !n.starts_with("__mkv_") => return n.clone(),
            Ty::Rec(n) => n.clone(),
            Ty::Enum(n) => n.clone(),
            _ => format!("__mkv_{}", ty.key()),
        };
        if self.made.insert(name.clone()) {
            let fields = self
                .fields(ty)
                .into_iter()
                .map(|(f, t)| Field {
                    name: f,
                    ty: Some(self.kept_type(&t)),
                    span: Span::default(),
                })
                .collect();
            self.items.push(Item::Struct {
                name: name.clone(),
                generics: None,
                fields,
                span: Span::default(),
            });
        }
        name
    }

    /// The declared type of a field or a stored value.
    fn lane_type(&mut self, ty: &Ty) -> Type {
        if *ty == Ty::Unit {
            Type::Bool
        } else {
            self.declare(ty)
        }
    }

    /// The declared type of a field: a vector is kept there as text.
    fn kept_type(&mut self, ty: &Ty) -> Type {
        if matches!(ty, Ty::Vec(_)) {
            Type::Str
        } else {
            self.lane_type(ty)
        }
    }

    /// The form in which a field keeps `v`.
    fn keep(&mut self, v: Expr, ty: &Ty) -> Expr {
        let Ty::Vec(item) = ty else { return v };
        let at = v.span;
        if matches!(&v.kind, E::Array(items) if items.is_empty()) {
            return text("", at);
        }
        let v = self.own(v, ty);
        let name = if **item == Ty::Bool {
            "__mk_keep_bools"
        } else {
            "__mk_keep"
        };
        self.lib(name, vec![v], at)
    }

    fn kept(&mut self, raw: Expr, ty: &Ty) -> Expr {
        let Ty::Vec(item) = ty else { return raw };
        let at = raw.span;
        let name = if **item == Ty::Bool {
            "__mk_kept_bools"
        } else {
            "__mk_kept"
        };
        self.lib(name, vec![raw], at)
    }

    /// Field `f` of the composite `v`.
    fn get(&mut self, v: Expr, f: &str, ty: &Ty) -> Expr {
        let at = v.span;
        self.kept(field(v, f, at), ty)
    }

    fn declare(&mut self, ty: &Ty) -> Type {
        match ty {
            Ty::Int => Type::Int,
            Ty::Bool => Type::Bool,
            Ty::Float => Type::Float,
            Ty::Str => Type::Str,
            Ty::Unit => Type::Unit,
            Ty::Vec(t) if **t == Ty::Bool => Type::Vec(Box::new(Type::Bool)),
            Ty::Vec(_) => Type::Vec(Box::new(Type::Int)),
            t if t.composite() => named(&self.shape(&t.settle())),
            _ => Type::Int,
        }
    }

    fn lanes(&self, ty: &Ty) -> i64 {
        self.width(ty, 0) as i64
    }

    fn zero(&mut self, ty: &Ty, at: Span) -> Expr {
        match ty {
            Ty::Bool | Ty::Unit => boolean(false, at),
            Ty::Float => float(0.0, at),
            Ty::Str => text("", at),
            Ty::Vec(_) => Expr::new(E::Array(vec![]), at),
            t if t.composite() => {
                let name = self.shape(t);
                let fields = self
                    .fields(t)
                    .into_iter()
                    .map(|(f, t)| {
                        let zero = self.zero(&t, at);
                        (f, self.keep(zero, &t))
                    })
                    .collect();
                record(&name, fields, at)
            }
            _ => int(0, at),
        }
    }

    /// Build a composite, filling the fields left out.
    fn build(&mut self, ty: &Ty, mut given: Vec<(String, Expr)>, at: Span) -> Expr {
        let name = self.shape(ty);
        let fields = self
            .fields(ty)
            .into_iter()
            .map(|(f, t)| {
                let value = match given.iter().position(|(g, _)| *g == f) {
                    Some(i) => given.swap_remove(i).1,
                    None => self.zero(&t, at),
                };
                (f, self.keep(value, &t))
            })
            .collect();
        record(&name, fields, at)
    }

    fn some(&mut self, ty: &Ty, v: Expr) -> Expr {
        let at = v.span;
        self.build(
            ty,
            vec![("tag".into(), boolean(true, at)), ("v".into(), v)],
            at,
        )
    }

    fn err(&mut self, ty: &Ty, v: Expr) -> Expr {
        let at = v.span;
        self.build(ty, vec![("e".into(), v)], at)
    }

    fn encode(&mut self, ty: &Ty, v: Expr, out: &mut Vec<Expr>) {
        let at = v.span;
        match ty {
            Ty::Int => out.push(v),
            Ty::Bool | Ty::Unit => out.push(self.lib("__mk_bool_lane", vec![v], at)),
            Ty::Str => out.push(call(NATIVE_TEXT_PACK, vec![v], at)),
            Ty::Float => out.push(call("native_math_to_bits64", vec![v], at)),
            Ty::Vec(_) => {
                let kept = self.keep(v, ty);
                out.push(call(NATIVE_TEXT_PACK, vec![kept], at));
            }
            _ => {
                for (f, t) in self.fields(ty) {
                    let t = if matches!(t, Ty::Vec(_)) { Ty::Str } else { t };
                    self.encode(&t, field(v.clone(), &f, at), out);
                }
            }
        }
    }

    fn decode(&mut self, ty: &Ty, v: &Expr, start: &Expr, lane: &mut i64) -> Expr {
        let at = v.span;
        if ty.composite() {
            let name = self.shape(ty);
            let fields = self
                .fields(ty)
                .into_iter()
                .map(|(f, t)| (f, self.decode(&t, v, start, lane)))
                .collect();
            return record(&name, fields, at);
        }
        let slot = match (&start.kind, *lane) {
            (_, 0) => start.clone(),
            (E::Literal(Literal::Int(n)), k) => int(n + k, at),
            _ => bin(BinOp::Add, start.clone(), int(*lane, at)),
        };
        *lane += 1;
        let raw = index(v.clone(), slot, at);
        match ty {
            Ty::Bool | Ty::Unit => bin(BinOp::Ne, raw, int(0, at)),
            Ty::Str | Ty::Vec(_) => call(NATIVE_TEXT_UNPACK, vec![raw], at),
            Ty::Float => call("native_math_from_bits64", vec![raw], at),
            _ => raw,
        }
    }

    /// Element `i` of the vector held by local `v`.
    fn element(
        &mut self,
        v: &Expr,
        item: &Ty,
        i: Expr,
        checked: bool,
        out: &mut Vec<Stmt>,
    ) -> Expr {
        let at = i.span;
        match item {
            Ty::Int | Ty::Bool => index(v.clone(), i, at),
            Ty::Vec(_) => {
                let raw = self.decode(item, v, &i, &mut 0);
                self.kept(raw, item)
            }
            _ => {
                let start = self.start(v, item, i, checked, out);
                self.decode(item, v, &start, &mut 0)
            }
        }
    }

    fn start(&mut self, v: &Expr, item: &Ty, i: Expr, checked: bool, out: &mut Vec<Stmt>) -> Expr {
        let at = i.span;
        let width = self.lanes(item);
        if width == 1 {
            return i;
        }
        let start = if checked {
            self.lib("__mk_lane", vec![length(v.clone()), i, int(width, at)], at)
        } else {
            bin(BinOp::Mul, i, int(width, at))
        };
        self.hold(start, &Ty::Int, out)
    }

    fn count(&self, v: Expr, item: &Ty) -> Expr {
        let width = self.lanes(item);
        if width == 1 {
            length(v)
        } else {
            let at = v.span;
            bin(BinOp::Div, length(v), int(width, at))
        }
    }

    fn append(&mut self, v: &Expr, item: &Ty, value: Expr, out: &mut Vec<Stmt>) {
        match item {
            Ty::Int | Ty::Bool => out.push(push(v.clone(), value)),
            _ => {
                let value = if item.composite() {
                    self.hold(value, item, out)
                } else {
                    value
                };
                let mut lanes = vec![];
                self.encode(item, value, &mut lanes);
                out.extend(lanes.into_iter().map(|l| push(v.clone(), l)));
            }
        }
    }

    // ------------------------------------------------------------ helpers

    fn lib(&mut self, name: &str, args: Vec<Expr>, at: Span) -> Expr {
        self.used.insert(name.into());
        call(name, args, at)
    }

    fn fail(&mut self, reason: Expr) -> Stmt {
        let at = reason.span;
        Stmt::Expr(self.lib(self.stop, vec![reason], at))
    }

    fn fresh(&mut self) -> String {
        self.next += 1;
        format!("__mkv{}", self.next)
    }

    /// A temporary of type `ty`.
    fn temp(&mut self, value: Expr, ty: &Ty, mutable: bool, out: &mut Vec<Stmt>) -> Expr {
        let at = value.span;
        let name = self.fresh();
        let declared = self.lane_type(ty);
        out.push(bind(&name, Some(declared), value, mutable, at));
        ident(&name, at)
    }

    /// Keep `value` in a local unless it already is one.
    fn hold(&mut self, value: Expr, ty: &Ty, out: &mut Vec<Stmt>) -> Expr {
        if bare(&value).is_some() || matches!(value.kind, E::Member { .. }) && rooted(&value) {
            return value;
        }
        if *ty == Ty::Opaque {
            return value;
        }
        self.temp(value, ty, matches!(ty, Ty::Vec(_)), out)
    }

    /// A copy that later statements cannot change.
    fn pin(&mut self, value: Expr, ty: &Ty, out: &mut Vec<Stmt>) -> Expr {
        if super::order::is_constant(&value)
            || bare(&value).is_some_and(|n| n.starts_with("__mkv"))
            || *ty == Ty::Opaque
            || matches!(
                value.kind,
                E::Unary {
                    op: UnOp::Ref | UnOp::RefMut,
                    ..
                }
            )
        {
            return value;
        }
        if let Ty::Vec(item) = ty {
            if bare(&value).is_some() {
                let copy = self.copy(value, item);
                return self.temp(copy, ty, true, out);
            }
        }
        self.temp(value, ty, matches!(ty, Ty::Vec(_)), out)
    }

    fn copy(&mut self, v: Expr, item: &Ty) -> Expr {
        let at = v.span;
        let name = if *item == Ty::Bool {
            "__mk_bools_copy"
        } else {
            "__mk_copy"
        };
        self.lib(name, vec![borrow(v, false)], at)
    }

    /// An owned value: a vector read from a local is copied.
    fn own(&mut self, value: Expr, ty: &Ty) -> Expr {
        match ty {
            Ty::Vec(item) if bare(&value).is_some() => self.copy(value, item),
            _ => value,
        }
    }

    /// Lower operands left to right.
    fn operands(&mut self, list: &[(&Expr, Option<Ty>)], out: &mut Vec<Stmt>) -> Check<Vec<Val>> {
        let mut done: Vec<(Val, Vec<Stmt>)> = vec![];
        for (e, want) in list {
            let mut moved = vec![];
            let v = self.expr(e, want.as_ref(), &mut moved)?;
            done.push((v, moved));
        }
        Ok(self.order(done, out))
    }

    fn order(&mut self, done: Vec<(Val, Vec<Stmt>)>, out: &mut Vec<Stmt>) -> Vec<Val> {
        let last = done.iter().rposition(|(_, m)| !m.is_empty());
        let mut values = vec![];
        for (i, ((mut v, ty), moved)) in done.into_iter().enumerate() {
            out.extend(moved);
            if last.is_some_and(|l| i < l) {
                v = self.pin(v, &ty, out);
            }
            values.push((v, ty));
        }
        values
    }

    fn helper_fn(
        &mut self,
        kind: &str,
        ty: &Ty,
        make: impl FnOnce(&mut Self, &str) -> Check<Item>,
    ) -> Check<String> {
        let name = format!("__mkv_{kind}_{}", ty.key());
        if self.made.insert(name.clone()) {
            let item = make(self, &name)?;
            self.items.push(item);
        }
        Ok(name)
    }

    fn vec_ref(item: &Ty, exclusive: bool) -> Type {
        let t = if *item == Ty::Bool { "bool" } else { "int" };
        named(&format!("&{}Vec<{t}>", if exclusive { "mut " } else { "" }))
    }

    /// The text the VM prints for `v`.
    fn show(&mut self, v: Expr, ty: &Ty, out: &mut Vec<Stmt>) -> Check<Expr> {
        let at = v.span;
        Ok(match ty {
            Ty::Str => v,
            Ty::Int => self.lib("__mk_int_text", vec![v], at),
            Ty::Bool => self.lib("__mk_bool_text", vec![v], at),
            Ty::Float => self.lib("__mk_float_text", vec![v], at),
            Ty::Unit => {
                if !super::order::is_constant(&v) && bare(&v).is_none() {
                    out.push(Stmt::Expr(v));
                }
                text("()", at)
            }
            Ty::Vec(item) => {
                let v = self.hold(v, ty, out);
                let name = match &**item {
                    Ty::Int => "__mk_vec_show".to_owned(),
                    Ty::Bool => "__mk_bools_show".to_owned(),
                    Ty::Str => "__mk_show".to_owned(),
                    Ty::Float => "__mk_floats_show".to_owned(),
                    _ => {
                        let joined = self.joiner(item)?;
                        let inner = call(&joined, vec![borrow(v, false), text(", ", at)], at);
                        return Ok(concat(vec![text("[", at), inner, text("]", at)], at));
                    }
                };
                self.lib(&name, vec![borrow(v, false)], at)
            }
            t if t.composite() => {
                let name = self.helper_fn("show", t, |me, name| {
                    let mut body = me.show_body(t)?;
                    body.splice(0..0, std::mem::take(&mut me.prelude));
                    let declared = me.declare(t);
                    Ok(function(name, vec![("x", declared)], Type::Str, body))
                })?;
                call(&name, vec![v], at)
            }
            _ => return Err(error(at, "cannot show this value")),
        })
    }

    fn joiner(&mut self, item: &Ty) -> Check<String> {
        let simple = match item {
            Ty::Int => Some("__mk_vec_join"),
            Ty::Bool => Some("__mk_bools_join"),
            Ty::Str => Some("__mk_join"),
            Ty::Float => Some("__mk_floats_join"),
            _ => None,
        };
        if let Some(name) = simple {
            self.used.insert(name.into());
            return Ok(name.into());
        }
        self.helper_fn("join", item, |me, name| {
            let at = Span::default();
            let (x, i, parts) = (ident("x", at), ident("i", at), ident("parts", at));
            let mut body = vec![];
            let value = me.element(&x, item, i, false, &mut body);
            let shown = me.show(value, item, &mut body)?;
            body.push(push(parts.clone(), call(NATIVE_TEXT_PACK, vec![shown], at)));
            let count = me.count(x, item);
            let joined = me.lib(
                "__mk_join",
                vec![borrow(parts, false), ident("sep", at)],
                at,
            );
            Ok(function(
                name,
                vec![("x", Self::vec_ref(item, false)), ("sep", Type::Str)],
                Type::Str,
                vec![
                    bind(
                        "parts",
                        Some(Type::Vec(Box::new(Type::Int))),
                        Expr::new(E::Array(vec![]), at),
                        true,
                        at,
                    ),
                    each("i", count, body),
                    ret(joined),
                ],
            ))
        })
    }

    fn show_list(&mut self, open: &str, parts: Vec<(String, Ty)>, close: &str) -> Check<Expr> {
        let at = Span::default();
        let mut all = vec![text(open, at)];
        for (i, (f, t)) in parts.into_iter().enumerate() {
            if i > 0 {
                all.push(text(", ", at));
            }
            let mut unused = vec![];
            let part = self.get(ident("x", at), &f, &t);
            all.push(self.show(part, &t, &mut unused)?);
            self.prelude.extend(unused);
        }
        all.push(text(close, at));
        Ok(concat(all, at))
    }

    fn show_body(&mut self, ty: &Ty) -> Check<Vec<Stmt>> {
        let at = Span::default();
        let tag = field(ident("x", at), "tag", at);
        let one = |f: &str, t: Ty| vec![(f.to_owned(), t)];
        Ok(match ty {
            Ty::Opt(t) => vec![
                branch(
                    tag,
                    block(
                        vec![ret(self.show_list(
                            "Some(",
                            one("v", (**t).clone()),
                            ")",
                        )?)],
                        at,
                    ),
                    None,
                    at,
                ),
                ret(text("None", at)),
            ],
            Ty::Res(a, b) => vec![
                branch(
                    tag,
                    block(
                        vec![ret(self.show_list("Ok(", one("v", (**a).clone()), ")")?)],
                        at,
                    ),
                    None,
                    at,
                ),
                ret(self.show_list("Err(", one("e", (**b).clone()), ")")?),
            ],
            Ty::Tup(_) => vec![ret(self.show_list("(", self.fields(ty), ")")?)],
            Ty::Rec(n) => {
                let mut all = vec![text(&format!("{n} {{ "), at)];
                for (i, (f, t)) in self.fields(ty).into_iter().enumerate() {
                    let lead = if i > 0 { ", " } else { "" };
                    all.push(text(&format!("{lead}{f}: "), at));
                    let mut unused = vec![];
                    let part = self.get(ident("x", at), &f, &t);
                    all.push(self.show(part, &t, &mut unused)?);
                    self.prelude.extend(unused);
                }
                all.push(text(" }", at));
                vec![ret(concat(all, at))]
            }
            Ty::Enum(n) => {
                let mut body = vec![];
                for (i, (v, payload)) in self.enums[n].clone().into_iter().enumerate() {
                    let shown = if payload.is_empty() {
                        text(&v, at)
                    } else {
                        let parts = payload
                            .into_iter()
                            .enumerate()
                            .map(|(j, t)| (format!("p{i}_{j}"), t))
                            .collect();
                        self.show_list(&format!("{v}("), parts, ")")?
                    };
                    body.push(branch(
                        bin(BinOp::Eq, tag.clone(), int(i as i64, at)),
                        block(vec![ret(shown)], at),
                        None,
                        at,
                    ));
                }
                body.push(ret(text("", at)));
                body
            }
            _ => return Err(error(at, "cannot show this value")),
        })
    }

    fn equal(&mut self, a: Expr, b: Expr, ty: &Ty, out: &mut Vec<Stmt>) -> Check<Expr> {
        let at = a.span;
        match ty {
            Ty::Unit => Ok(boolean(true, at)),
            t if t.scalar() => Ok(bin(BinOp::Eq, a, b)),
            Ty::Vec(item) => {
                let a = self.hold(a, ty, out);
                let b = self.hold(b, ty, out);
                let args = vec![borrow(a, false), borrow(b, false)];
                Ok(match &**item {
                    Ty::Int => self.lib("__mk_vec_same", args, at),
                    Ty::Bool => self.lib("__mk_bools_same", args, at),
                    Ty::Str => self.lib("__mk_same", args, at),
                    Ty::Float => self.lib("__mk_floats_same", args, at),
                    _ => {
                        let name = self.helper_fn("same", item, |me, name| {
                            let at = Span::default();
                            let (x, y, i) = (ident("x", at), ident("y", at), ident("i", at));
                            let mut body = vec![];
                            let l = me.element(&x, item, i.clone(), false, &mut body);
                            let r = me.element(&y, item, i, false, &mut body);
                            let same = me.equal(l, r, item, &mut body)?;
                            body.push(branch(
                                not(same, at),
                                block(vec![ret(boolean(false, at))], at),
                                None,
                                at,
                            ));
                            let count = me.count(x.clone(), item);
                            Ok(function(
                                name,
                                vec![
                                    ("x", Self::vec_ref(item, false)),
                                    ("y", Self::vec_ref(item, false)),
                                ],
                                Type::Bool,
                                vec![
                                    branch(
                                        bin(BinOp::Ne, length(x), length(y)),
                                        block(vec![ret(boolean(false, at))], at),
                                        None,
                                        at,
                                    ),
                                    each("i", count, body),
                                    ret(boolean(true, at)),
                                ],
                            ))
                        })?;
                        call(&name, args, at)
                    }
                })
            }
            t if t.composite() => {
                let name = self.helper_fn("eq", t, |me, name| {
                    let at = Span::default();
                    let (x, y) = (ident("x", at), ident("y", at));
                    let same = |me: &mut Self, fields: Vec<(String, Ty)>| -> Check<Expr> {
                        let mut tests = vec![];
                        for (f, t) in fields {
                            let mut unused = vec![];
                            let l = me.get(x.clone(), &f, &t);
                            let r = me.get(y.clone(), &f, &t);
                            tests.push(me.equal(l, r, &t, &mut unused)?);
                            me.prelude.extend(unused);
                        }
                        Ok(all_of(tests, at))
                    };
                    let tag = field(x.clone(), "tag", at);
                    let differ = branch(
                        bin(BinOp::Ne, tag.clone(), field(y.clone(), "tag", at)),
                        block(vec![ret(boolean(false, at))], at),
                        None,
                        at,
                    );
                    let one = |f: &str, t: &Ty| vec![(f.to_owned(), t.clone())];
                    let mut body = match t {
                        Ty::Opt(v) => vec![
                            differ,
                            branch(tag, block(vec![ret(same(me, one("v", v))?)], at), None, at),
                            ret(boolean(true, at)),
                        ],
                        Ty::Res(v, e) => vec![
                            differ,
                            branch(tag, block(vec![ret(same(me, one("v", v))?)], at), None, at),
                            ret(same(me, one("e", e))?),
                        ],
                        Ty::Enum(n) => {
                            let mut body = vec![differ];
                            for (i, (_, payload)) in me.enums[n].clone().into_iter().enumerate() {
                                if payload.is_empty() {
                                    continue;
                                }
                                let parts = payload
                                    .into_iter()
                                    .enumerate()
                                    .map(|(j, t)| (format!("p{i}_{j}"), t))
                                    .collect();
                                body.push(branch(
                                    bin(BinOp::Eq, tag.clone(), int(i as i64, at)),
                                    block(vec![ret(same(me, parts)?)], at),
                                    None,
                                    at,
                                ));
                            }
                            body.push(ret(boolean(true, at)));
                            body
                        }
                        _ => {
                            let fields = me.fields(t);
                            vec![ret(same(me, fields)?)]
                        }
                    };
                    body.splice(0..0, std::mem::take(&mut me.prelude));
                    let declared = me.declare(t);
                    Ok(function(
                        name,
                        vec![("x", declared.clone()), ("y", declared)],
                        Type::Bool,
                        body,
                    ))
                })?;
                Ok(call(&name, vec![a, b], at))
            }
            _ => Err(error(at, "cannot compare these values")),
        }
    }

    // ------------------------------------------------------------ program

    fn run(
        &mut self,
        program: &mut Program,
        library: &mut [Item],
        writebacks: &HashSet<String>,
    ) -> Check<()> {
        let mut failed = None;
        for item in &mut program.items {
            match item {
                Item::Struct { name, fields, .. } => {
                    let list = self.records[name].clone();
                    for (f, (_, t)) in fields.iter_mut().zip(list) {
                        f.ty = Some(self.kept_type(&t));
                    }
                }
                Item::Function { .. } => {
                    let Item::Function { name, .. } = &*item else {
                        unreachable!()
                    };
                    let sig = self.functions[name].clone();
                    let keep = writebacks.contains(name);
                    if let Err(e) = self.body(item, &sig, keep) {
                        // A later caller may teach what this body lacked.
                        if self.last {
                            return Err(e);
                        }
                        self.inlined = 0;
                        self.exit = None;
                        self.loops = 0;
                        failed.get_or_insert(e);
                    }
                }
                _ => {}
            }
        }
        if let Some(e) = failed {
            return Err(e);
        }
        let enums: Vec<String> = program
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Enum { name, .. } => Some(name.clone()),
                _ => None,
            })
            .collect();
        for name in enums {
            self.shape(&Ty::Enum(name));
        }
        program.items.retain(|i| match i {
            Item::Enum { .. } => false,
            Item::Struct { name, .. } => !self.packed.contains(name),
            _ => true,
        });
        // Bundled functions that speak in `Option` or `Result`, or that
        // call functions of the program.
        let mut done = HashSet::new();
        let mut more = true;
        while more {
            more = false;
            for item in library.iter_mut() {
                let Item::Function { name, body, .. } = &*item else {
                    continue;
                };
                if !self.used.contains(name) || !done.insert(name.clone()) {
                    continue;
                }
                more = true;
                let sig = self.library[name].clone();
                let mut outside = false;
                each_call(body, &mut |c| {
                    if self.library.contains_key(c) {
                        self.used.insert(c.to_owned());
                    } else {
                        outside |= self.functions.get(c).is_some_and(|f| f.target == c);
                    }
                });
                if sig.result.wrapped() || outside {
                    self.body(item, &sig, false)?;
                }
            }
        }
        Ok(())
    }

    fn body(&mut self, item: &mut Item, sig: &Sig, keep_self: bool) -> Check<()> {
        let Item::Function {
            name,
            params,
            return_type,
            body,
            ..
        } = item
        else {
            return Ok(());
        };
        self.current = name.clone();
        self.scopes = vec![HashMap::new()];
        self.taken.clear();
        self.result = sig.result.clone();
        if sig.guessed && self.result == Ty::Unit {
            self.result = Ty::Open;
        }
        if self.result.open() && self.last {
            self.result = self.result.settle();
        }
        for (p, (ty, how)) in params.iter_mut().zip(&sig.params) {
            self.taken.insert(p.name.clone());
            let local = Local {
                name: p.name.clone(),
                ty: if *ty == Ty::Open {
                    Ty::Opaque
                } else {
                    ty.clone()
                },
                mutable: keep_self && p.name == "self" || *how == Pass::Exclusive,
                hint: String::new(),
                closure: None,
            };
            self.scopes[0].insert(p.name.clone(), local);
            match (ty, how) {
                (Ty::Opaque | Ty::Open, _) => {}
                (Ty::Vec(t), Pass::Shared) => p.ty = Some(Self::vec_ref(t, false)),
                (Ty::Vec(t), Pass::Exclusive) => p.ty = Some(Self::vec_ref(t, true)),
                (_, Pass::Exclusive | Pass::Shared) => {}
                (t, Pass::Value) => p.ty = Some(self.lane_type(t)),
            }
        }
        let at = body.span;
        let source = std::mem::replace(body, block(vec![], at));
        let mut out = vec![];
        let valued = self.result != Ty::Unit;
        let dest = if valued {
            control::Dest::Return
        } else {
            control::Dest::Drop
        };
        self.block_into(source, &dest, &mut out)?;
        if sig.guessed {
            if self.result == Ty::Open {
                self.result = Ty::Unit;
                self.learned.teach(&format!("{name}#"), &Ty::Unit);
                if let Some(f) = self.functions.get_mut(name) {
                    f.guessed = false;
                }
            } else {
                let (key, ty) = (format!("{name}#"), self.result.clone());
                self.learned.teach(&key, &ty);
                if let Some(f) = self.functions.get_mut(name) {
                    f.result = ty;
                }
            }
        }
        if self.result != Ty::Unit && !self.result.opaque() {
            let ty = self.result.settle();
            if !leaves(&out) {
                let zero = self.zero(&ty, at);
                out.push(ret(zero));
            }
            *return_type = Some(self.declare(&ty));
        } else if self.result == Ty::Unit
            && (sig.guessed || self.learned.types.get(&format!("{name}#")) == Some(&Ty::Unit))
        {
            *return_type = Some(Type::Unit);
        }
        body.stmts = out;
        // A vector received by reference is passed on by its bare name.
        let lent: HashSet<&str> = params
            .iter()
            .zip(&sig.params)
            .filter(|(_, (t, how))| *how != Pass::Value && matches!(t, Ty::Vec(_)))
            .map(|(p, _)| p.name.as_str())
            .collect();
        if !lent.is_empty() {
            ast_walk::rewrite_block(body, &mut |e| {
                if let E::Unary {
                    op: UnOp::Ref | UnOp::RefMut,
                    expr,
                } = &e.kind
                {
                    if bare(expr).is_some_and(|n| lent.contains(n)) {
                        e.kind = expr.kind.clone();
                    }
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ scopes

    fn local(&self, name: &str) -> Option<&Local> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }

    fn bind_local(&mut self, source: &str, ty: &Ty, mutable: bool, hint: String) -> String {
        let mut name = source.to_owned();
        if source == "_" || source == "self" || !self.taken.insert(name.clone()) {
            name = self.fresh();
        }
        self.scopes.last_mut().unwrap().insert(
            source.into(),
            Local {
                name: name.clone(),
                ty: ty.clone(),
                mutable,
                hint,
                closure: None,
            },
        );
        name
    }

    /// Decide the open parts of a type about to be stored.
    fn fix(&mut self, ty: Ty, key: &str) -> Ty {
        if !ty.open() {
            return ty;
        }
        let ty = match self.learned.types.get(key) {
            Some(known) => ty.fill(known),
            None => ty,
        };
        if self.last || !key.is_empty() {
            ty.settle()
        } else {
            ty
        }
    }

    /// Note what a use of `e` says about an undecided binding.
    fn teach(&mut self, e: &Expr, ty: &Ty) {
        if let Some(local) = bare(e).and_then(|n| self.local(n)) {
            if !local.hint.is_empty() {
                let key = local.hint.clone();
                self.learned.teach(&key, ty);
            }
        }
    }

    // ------------------------------------------------------------ expressions

    /// Lower `e` where a value of type `want` is required.
    fn expect(&mut self, e: &Expr, want: &Ty, out: &mut Vec<Stmt>) -> Check<Expr> {
        self.teach(e, want);
        let (v, ty) = self.expr(e, Some(want), out)?;
        self.fit(v, &ty, want)
    }

    fn fit(&mut self, v: Expr, ty: &Ty, want: &Ty) -> Check<Expr> {
        if ty == want || ty.opaque() || want.opaque() || *want == Ty::Open {
            return Ok(v);
        }
        if ty.open() && ty.fill(want) == *want {
            return Ok(v);
        }
        Err(error(v.span, format!("expected {want:?}, found {ty:?}")))
    }

    fn test(&mut self, e: &Expr, out: &mut Vec<Stmt>) -> Check<Expr> {
        self.expect(e, &Ty::Bool, out)
    }

    /// The type `e` would have, without keeping any output.
    fn peek(&mut self, e: &Expr, want: Option<&Ty>) -> Ty {
        let saved = (
            self.scopes.clone(),
            self.taken.clone(),
            self.result.clone(),
            self.next,
        );
        let mut scratch = vec![];
        let ty = self
            .expr(e, want, &mut scratch)
            .map_or(Ty::Opaque, |(_, t)| t);
        (self.scopes, self.taken, self.result, self.next) = saved;
        ty
    }

    fn expr(&mut self, e: &Expr, want: Option<&Ty>, out: &mut Vec<Stmt>) -> Check<Val> {
        let at = e.span;
        let want = want.filter(|t| !matches!(t, Ty::Open | Ty::Opaque));
        match &e.kind {
            E::Literal(Literal::Int(_)) => Ok((e.clone(), Ty::Int)),
            E::Literal(Literal::Bool(_)) => Ok((e.clone(), Ty::Bool)),
            E::Literal(Literal::Float(_)) => Ok((e.clone(), Ty::Float)),
            E::Literal(Literal::Str(t)) => {
                if literal(e).is_some() {
                    return Ok((e.clone(), Ty::Str));
                }
                let list: Vec<(&Expr, Option<Ty>)> = t
                    .parts
                    .iter()
                    .filter_map(|p| match p {
                        StrPart::Expr(x) => Some((x.as_ref(), None)),
                        _ => None,
                    })
                    .collect();
                let mut values = self.operands(&list, out)?.into_iter();
                let mut parts = vec![];
                for p in &t.parts {
                    match p {
                        StrPart::Lit(s) => parts.push(text(s, at)),
                        StrPart::Expr(_) => {
                            let (v, ty) = values.next().unwrap();
                            parts.push(self.show(v, &ty.settle(), out)?);
                        }
                    }
                }
                Ok((concat(parts, at), Ty::Str))
            }
            E::Ident(n) => {
                if let Some(local) = self.local(n) {
                    if local.closure.is_some() {
                        return Err(error(at, "closures are only inlined at their calls"));
                    }
                    return Ok((ident(&local.name, at), local.ty.clone()));
                }
                if n == BLANK {
                    let ty = want.cloned().unwrap_or(Ty::Int).settle();
                    return Ok((self.zero(&ty, at), ty));
                }
                if n == "None" {
                    let ty = match want {
                        Some(t @ Ty::Opt(_)) => t.clone(),
                        _ => Ty::opt(Ty::Open),
                    };
                    return Ok((self.zero(&ty.settle(), at), ty));
                }
                Ok((e.clone(), Ty::Opaque))
            }
            E::Path { segments } => {
                if segments.join("::") == "std::time::UNIX_EPOCH" {
                    let ty = Ty::Rec("__mkv_Instant".into());
                    return Ok((self.zero(&ty, at), ty));
                }
                if let [owner, variant] = segments.as_slice() {
                    if let Some(v) = self.construct(owner, variant, &[], want, at, out)? {
                        return Ok(v);
                    }
                }
                Ok((e.clone(), Ty::Opaque))
            }
            E::Member {
                base,
                field: f,
                optional,
            } => {
                let (v, ty) = self.expr(base, None, out)?;
                if *optional {
                    if let Ty::Opt(inner) = &ty {
                        let inner = (**inner).clone();
                        let held = self.hold(v, &ty, out);
                        let mut moved = vec![];
                        let payload = self.get(held.clone(), "v", &inner);
                        let (got, got_ty) = self.member(payload, inner, f, at, &mut moved)?;
                        let (result, got) = if matches!(got_ty, Ty::Opt(_)) {
                            (got_ty.settle(), got)
                        } else {
                            let result = Ty::opt(got_ty.settle());
                            let got = self.some(&result, got);
                            (result, got)
                        };
                        let zero = self.zero(&result, at);
                        let slot = self.temp(zero, &result, true, out);
                        moved.push(assign(slot.clone(), got, at));
                        out.push(branch(field(held, "tag", at), block(moved, at), None, at));
                        return Ok((slot, result));
                    }
                }
                self.member(v, ty, f, at, out)
            }
            E::Index { base, index: i } => {
                let (v, ty) = self.expr(base, None, out)?;
                match &ty {
                    Ty::Vec(item) => {
                        let item = (**item).clone();
                        let v = self.hold(v, &ty, out);
                        if let E::Range {
                            start,
                            end,
                            inclusive,
                        } = &i.kind
                        {
                            let mut ends = self
                                .operands(&[(start, Some(Ty::Int)), (end, Some(Ty::Int))], out)?
                                .into_iter()
                                .map(|(v, _)| v);
                            let mut args = vec![
                                borrow(v, false),
                                ends.next().unwrap(),
                                ends.next().unwrap(),
                                boolean(*inclusive, at),
                            ];
                            if item == Ty::Bool {
                                return Ok((self.lib("__mk_bools_span", args, at), ty));
                            }
                            args.push(int(self.lanes(&item), at));
                            return Ok((self.lib("__mk_span", args, at), ty));
                        }
                        let i = self.expect(i, &Ty::Int, out)?;
                        Ok((self.element(&v, &item, i, true, out), item))
                    }
                    Ty::Tup(_) => match &i.kind {
                        E::Literal(Literal::Int(n)) => self.member(v, ty, &n.to_string(), at, out),
                        _ => Err(error(at, "a tuple index must be a literal")),
                    },
                    Ty::Opaque => {
                        let (i, _) = self.expr(i, None, out)?;
                        Ok((index(v, i, at), Ty::Opaque))
                    }
                    _ => Err(error(at, "cannot index this value")),
                }
            }
            E::Unary { op, expr: inner } => match op {
                UnOp::Neg => {
                    let (v, ty) = self.expr(inner, want, out)?;
                    Ok((
                        Expr::new(
                            E::Unary {
                                op: *op,
                                expr: Box::new(v),
                            },
                            at,
                        ),
                        ty,
                    ))
                }
                UnOp::Not => Ok((not(self.test(inner, out)?, at), Ty::Bool)),
                _ => {
                    let (v, ty) = self.expr(inner, want, out)?;
                    if ty == Ty::Opaque {
                        return Ok((
                            Expr::new(
                                E::Unary {
                                    op: *op,
                                    expr: Box::new(v),
                                },
                                at,
                            ),
                            ty,
                        ));
                    }
                    Ok((v, ty))
                }
            },
            E::Cast { expr: inner, ty } => {
                let (v, from) = self.expr(inner, None, out)?;
                let to = self.ty(ty);
                if to == from {
                    return Ok((v, to));
                }
                match (&from, &to) {
                    (Ty::Bool, Ty::Int) => Ok((self.lib("__mk_bool_lane", vec![v], at), to)),
                    (Ty::Int, Ty::Float)
                    | (Ty::Float, Ty::Int)
                    | (Ty::Opaque, _)
                    | (_, Ty::Opaque) => Ok((
                        Expr::new(
                            E::Cast {
                                expr: Box::new(v),
                                ty: ty.clone(),
                            },
                            at,
                        ),
                        to,
                    )),
                    _ => Err(error(at, "unsupported cast")),
                }
            }
            E::Binary { op, lhs, rhs } => self.binary(*op, lhs, rhs, want, at, out),
            E::NullCoalesce { lhs, rhs } => {
                let hint = want.map(|t| Ty::opt(t.clone()));
                let mut seen = self.peek(lhs, None);
                if seen.open() {
                    let other = self.peek(rhs, want);
                    seen = seen
                        .fill(&Ty::opt(other.clone()))
                        .fill(&Ty::res(other, Ty::Open));
                }
                let (v, ty) = self.expr(
                    lhs,
                    hint.as_ref()
                        .filter(|_| !matches!(seen, Ty::Res(..)))
                        .or(Some(&seen)),
                    out,
                )?;
                if !ty.wrapped() {
                    return Err(error(at, "`??` needs an Option or a Result"));
                }
                let ty = ty.settle();
                let inner = ty.inner();
                let held = self.hold(v, &ty, out);
                let zero = self.zero(&inner, at);
                let slot = self.temp(zero, &inner, true, out);
                let mut other = vec![];
                let fallback = self.expect(rhs, &inner, &mut other)?;
                self.store(slot.clone(), fallback, &inner, &mut other);
                let mut hit = vec![];
                let value = self.get(held.clone(), "v", &inner);
                self.store(slot.clone(), value, &inner, &mut hit);
                out.push(branch(
                    field(held, "tag", at),
                    block(hit, at),
                    Some(block(other, at)),
                    at,
                ));
                Ok((slot, inner))
            }
            E::Try { expr: inner } => self.attempt(inner, false, at, out),
            E::Ternary { cond, then, els } => self.choose(cond, then, Some(els), want, at, out),
            E::If { cond, then, els } => self.choose(cond, then, els.as_deref(), want, at, out),
            E::Match { scrutinee, arms } => self.matched(scrutinee, arms, want, at, out),
            E::Block(b) => {
                let ty = match want {
                    Some(t) if !t.open() => t.clone(),
                    _ => self.peek_block(b, want),
                };
                if matches!(ty, Ty::Unit) {
                    let done = self.scoped(b.clone())?;
                    out.push(Stmt::BlockStmt(done));
                    return Ok((boolean(false, at), Ty::Unit));
                }
                let ty = ty.settle();
                let zero = self.zero(&ty, at);
                let slot = self.temp(zero, &ty, true, out);
                let dest = control::Dest::Slot(slot.clone(), ty.clone());
                let done = self.scoped_into(b.clone(), &dest)?;
                out.push(Stmt::BlockStmt(done));
                Ok((slot, ty))
            }
            E::Array(items) => self.array(items, want, at, out),
            E::Tuple(items) => {
                if items.is_empty() {
                    return Ok((boolean(false, at), Ty::Unit));
                }
                let hints: Vec<Option<Ty>> = match want {
                    Some(Ty::Tup(ts)) if ts.len() == items.len() => {
                        ts.iter().cloned().map(Some).collect()
                    }
                    _ => vec![None; items.len()],
                };
                let list: Vec<_> = items.iter().zip(hints).collect();
                let values = self.operands(&list, out)?;
                let ty = Ty::Tup(values.iter().map(|(_, t)| t.settle()).collect());
                if !self.storable(&ty) {
                    return Err(error(at, "unsupported tuple element"));
                }
                let fields = values
                    .into_iter()
                    .enumerate()
                    .map(|(i, (v, _))| (format!("_{i}"), v))
                    .collect();
                Ok((self.build(&ty, fields, at), ty))
            }
            E::StructLit {
                name,
                fields,
                spread,
            } => {
                let name = if name == crate::native_cli::library::PAIR {
                    let list: Vec<_> = fields.iter().map(|(_, v)| (v, Some(Ty::Str))).collect();
                    let values = self.operands(&list, out)?;
                    let ty = Ty::Tup(vec![Ty::Str, Ty::Str]);
                    let given = fields
                        .iter()
                        .zip(values)
                        .map(|((f, _), (v, _))| (f.clone(), v))
                        .collect();
                    return Ok((self.build(&ty, given, at), ty));
                } else {
                    name
                };
                let Some(declared) = self.records.get(name).cloned() else {
                    return Err(error(at, format!("unknown record `{name}`")));
                };
                let mut list = vec![];
                for (f, v) in fields {
                    let t = declared
                        .iter()
                        .find(|(d, _)| d == f)
                        .map(|(_, t)| t.clone())
                        .ok_or_else(|| error(at, format!("`{name}` has no field `{f}`")))?;
                    self.teach(v, &t);
                    list.push((v, Some(t)));
                }
                let ty = Ty::Rec(name.clone());
                let base = match spread {
                    Some(s) => {
                        let v = self.expect(s, &ty, out)?;
                        Some(self.hold(v, &ty, out))
                    }
                    None => None,
                };
                let values = self.operands(&list, out)?;
                let in_order = fields
                    .iter()
                    .map(|(f, _)| f)
                    .eq(declared.iter().map(|(f, _)| f));
                let mut given = vec![];
                for ((f, _), (mut v, t)) in fields.iter().zip(values) {
                    let wanted = &declared.iter().find(|(d, _)| d == f).unwrap().1;
                    v = self.fit(v, &t, wanted)?;
                    if !in_order && !super::order::is_constant(&v) {
                        v = self.pin(v, wanted, out);
                    }
                    given.push((f.clone(), v));
                }
                for (f, t) in &declared {
                    if !given.iter().any(|(g, _)| g == f) {
                        let Some(base) = &base else {
                            return Err(error(at, format!("missing field `{f}` of `{name}`")));
                        };
                        given.push((f.clone(), self.get(base.clone(), f, t)));
                    }
                }
                Ok((self.build(&ty, given, at), ty))
            }
            E::Call {
                callee,
                args,
                turbofish,
            } => self.invoke(e, callee, args, turbofish.as_deref(), want, out),
            E::Assign { .. } => {
                self.statement(e.clone(), out)?;
                Ok((boolean(false, at), Ty::Unit))
            }
            _ => Err(error(at, "unsupported expression")),
        }
    }

    fn member(&mut self, v: Expr, ty: Ty, f: &str, at: Span, out: &mut Vec<Stmt>) -> Check<Val> {
        match &ty {
            Ty::Rec(n) => {
                let t = self.records[n]
                    .iter()
                    .find(|(d, _)| d == f)
                    .map(|(_, t)| t.clone())
                    .ok_or_else(|| error(at, format!("`{n}` has no field `{f}`")))?;
                let v = self.hold(v, &ty, out);
                Ok((self.get(v, f, &t), t))
            }
            Ty::Tup(_) => {
                // The loader reads the values of a packed variant as `f0`, `f1`.
                let f = match (bare(&v), f.strip_prefix('f')) {
                    (Some(n), Some(rest)) if n.starts_with("__match") => rest,
                    _ => f,
                };
                let (mut v, mut ty) = (self.hold(v, &ty, out), ty);
                for part in f.split('.') {
                    let found = part.parse::<usize>().ok().and_then(|i| match &ty {
                        Ty::Tup(ts) => ts.get(i).cloned().map(|t| (i, t)),
                        _ => None,
                    });
                    let Some((i, t)) = found else {
                        return Err(error(at, format!("no tuple element `.{part}`")));
                    };
                    v = self.get(v, &format!("_{i}"), &t);
                    ty = t;
                }
                Ok((v, ty))
            }
            Ty::Opaque => Ok((field(v, f, at), ty)),
            _ => Err(error(at, format!("no field `{f}` here"))),
        }
    }

    fn array(
        &mut self,
        items: &[Expr],
        want: Option<&Ty>,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let mut item = match want {
            Some(Ty::Vec(t)) => (**t).clone(),
            _ => Ty::Open,
        };
        if item.open() {
            for i in items {
                item = item.fill(&self.peek(i, None));
                if !item.open() {
                    break;
                }
            }
        }
        if items.is_empty() {
            return Ok((Expr::new(E::Array(vec![]), at), Ty::vec(item)));
        }
        let item = item.settle();
        if !self.storable(&item) {
            return Err(error(at, "unsupported vector element"));
        }
        let list: Vec<_> = items.iter().map(|i| (i, Some(item.clone()))).collect();
        let values = self.operands(&list, out)?;
        let mut lanes = vec![];
        for (v, t) in values {
            let mut v = self.fit(v, &t, &item)?;
            if item.composite() {
                v = self.hold(v, &item, out);
            }
            if item == Ty::Bool {
                lanes.push(v);
            } else {
                self.encode(&item, v, &mut lanes);
            }
        }
        Ok((Expr::new(E::Array(lanes), at), Ty::vec(item)))
    }

    fn binary(
        &mut self,
        op: BinOp,
        lhs: &Expr,
        rhs: &Expr,
        want: Option<&Ty>,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        if matches!(op, BinOp::And | BinOp::Or) {
            let l = self.test(lhs, out)?;
            let mut moved = vec![];
            let r = self.test(rhs, &mut moved)?;
            if moved.is_empty() {
                return Ok((bin(op, l, r), Ty::Bool));
            }
            let slot = self.fresh();
            return Ok((
                super::order::short_circuit(op, l, moved, r, &slot, out, at),
                Ty::Bool,
            ));
        }
        let compare = matches!(
            op,
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
        );
        let mut hint = if compare { None } else { want.cloned() };
        if compare && hint.is_none() && (open_form(lhs) || open_form(rhs)) {
            let a = self.peek(lhs, None);
            let b = self.peek(rhs, None);
            let both = a.fill(&b).settle();
            self.teach(lhs, &b);
            self.teach(rhs, &a);
            hint = Some(both);
        }
        let mut values = self
            .operands(&[(lhs, hint.clone()), (rhs, hint)], out)?
            .into_iter();
        let (l, lt) = values.next().unwrap();
        let (r, rt) = values.next().unwrap();
        if lt == Ty::Opaque || rt == Ty::Opaque {
            let ty = if compare {
                Ty::Bool
            } else if lt == Ty::Opaque {
                rt
            } else {
                lt
            };
            return Ok((bin(op, l, r), ty));
        }
        let ty = lt.fill(&rt).settle();
        let r = self.fit(r, &rt, &ty)?;
        if compare && ty == Ty::Unit {
            return Err(error(at, "cannot compare unit values"));
        }
        if matches!(op, BinOp::Eq | BinOp::Ne) {
            let same = self.equal(l, r, &ty, out)?;
            return Ok((if op == BinOp::Eq { same } else { not(same, at) }, Ty::Bool));
        }
        if !ty.scalar() {
            return Err(error(at, "unsupported operands"));
        }
        Ok((bin(op, l, r), if compare { Ty::Bool } else { ty }))
    }

    fn attempt(
        &mut self,
        inner: &Expr,
        propagate: bool,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let (v, ty) = self.expr(inner, None, out)?;
        if !ty.wrapped() {
            return Err(error(at, "`?` needs an Option or a Result"));
        }
        let ty = ty.settle();
        let held = self.hold(v, &ty, out);
        let exit = match (&ty, self.result.clone()) {
            (Ty::Res(_, e), Ty::Res(a, f)) if propagate && self.inlined == 0 => {
                if *e != f {
                    return Err(error(at, "`?` needs the same error type"));
                }
                let e = self.get(held.clone(), "e", &f);
                let target = Ty::res(*a, *f);
                ret(self.err(&target, e))
            }
            (Ty::Res(..), _) => self.fail(text("`?` em `Err`", at)),
            _ => self.fail(text("`?` em `None`", at)),
        };
        out.push(branch(
            not(field(held.clone(), "tag", at), at),
            block(vec![exit], at),
            None,
            at,
        ));
        let inner = ty.inner();
        Ok((self.get(held, "v", &inner), inner))
    }

    fn construct(
        &mut self,
        owner: &str,
        variant: &str,
        args: &[Expr],
        want: Option<&Ty>,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Option<Val>> {
        match (owner, variant, args) {
            ("Option", "None", []) => return self.expr(&ident("None", at), want, out).map(Some),
            ("Option", "Some", [_]) | ("Result", "Ok" | "Err", [_]) => {
                return self
                    .expr(&call(variant, args.to_vec(), at), want, out)
                    .map(Some)
            }
            _ => {}
        }
        let Some(variants) = self.enums.get(owner) else {
            return Ok(None);
        };
        let Some(i) = variants.iter().position(|(v, _)| v == variant) else {
            if self
                .methods
                .contains(&(owner.to_owned(), variant.to_owned()))
            {
                return Ok(None);
            }
            return Err(error(at, format!("`{owner}` has no variant `{variant}`")));
        };
        let payload = variants[i].1.clone();
        let unpacked: Vec<Expr>;
        let mut args = args;
        if let [Expr {
            kind: E::StructLit { name, fields, .. },
            ..
        }] = args
        {
            if self.packed.contains(name) {
                unpacked = fields.iter().map(|(_, v)| v.clone()).collect();
                args = &unpacked;
            }
        }
        if payload.len() != args.len() {
            return Err(error(at, format!("wrong number of values for `{variant}`")));
        }
        let list: Vec<_> = args.iter().zip(payload.iter().cloned().map(Some)).collect();
        let values = self.operands(&list, out)?;
        let mut given = vec![("tag".to_owned(), int(i as i64, at))];
        for (j, ((v, t), w)) in values.into_iter().zip(&payload).enumerate() {
            given.push((format!("p{i}_{j}"), self.fit(v, &t, w)?));
        }
        let ty = Ty::Enum(owner.into());
        Ok(Some((self.build(&ty, given, at), ty)))
    }
}

fn each_call(body: &Block, visit: &mut dyn FnMut(&str)) {
    fn walk(e: &Expr, visit: &mut dyn FnMut(&str)) {
        if let Some(c) = ast_walk::callee(e) {
            visit(c);
        }
        ast_walk::children(e, &mut |c| walk(c, visit));
    }
    ast_walk::block_children(body, &mut |e| walk(e, visit));
}

fn rooted(e: &Expr) -> bool {
    match &e.kind {
        E::Ident(_) => true,
        E::Member { base, .. } => rooted(base),
        _ => false,
    }
}

/// Whether the type of `e` depends on its surroundings.
fn open_form(e: &Expr) -> bool {
    bare(e) == Some("None")
        || matches!(&e.kind, E::Array(items) if items.is_empty())
        || matches!(ast_walk::callee(e), Some("Ok" | "Err"))
        || matches!(&e.kind, E::Call { callee, .. } if matches!(&callee.kind, E::Path { segments } if segments.as_slice() == ["Vec", "new"]))
}

fn returns_value(body: &Block) -> bool {
    if body.tail.is_some() {
        return true;
    }
    let mut found = false;
    let mut copy = body.clone();
    let _ = ast_walk::each_stmt_mut(&mut copy, &mut |s| {
        found |= matches!(s, Stmt::Return { value: Some(_), .. });
        Ok(())
    });
    found
        || matches!(
            body.stmts.last(),
            Some(
                Stmt::If { els: Some(_), .. }
                    | Stmt::Expr(Expr {
                        kind: E::Match { .. },
                        ..
                    })
            )
        )
}
