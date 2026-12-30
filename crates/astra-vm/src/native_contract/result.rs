//! Scalars and records use a private [tag, payload...] with full i64 lanes.
//! When either branch owns a vector, the first nested vector holds the tag
//! and any scalar fields. A second child owns the active vector, if present.
//! Extraction on the matching path removes the only owner.
//! Lower `?` to a normal Return *before* either ownership pass inserts drops.
use super::{
    error, AssignOp, BinOp, Block, Check, Expr, ExprKind as E, Item, Literal, Pattern, Program,
    Span, Stmt, StrPart, Type, UnOp, NATIVE_TEXT_PACK, NATIVE_TEXT_UNPACK,
};
use std::collections::{HashMap, HashSet};
mod records;
use records::Records;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lane {
    Int,
    Float,
    Bool,
    IntVector,
    NativeText,
    LiteralText,
    JsonDocument,
    Record(usize),
    Nested(usize, bool),
}

impl Lane {
    fn ty(self) -> Type {
        match self {
            Self::Nested(..) | Self::Record(_) => unreachable!("record type needs its layout"),
            Self::Int => Type::Int,
            Self::Float => Type::Float,
            Self::Bool => Type::Bool,
            Self::IntVector => Type::Vec(Box::new(Type::Int)),
            Self::NativeText | Self::LiteralText => Type::Str,
            Self::JsonDocument => Type::Named("JsonDocument".into(), vec![]),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Pair {
    ok: Lane,
    err: Lane,
}

impl Pair {
    fn error_storage_lane(self) -> Lane {
        if self.err == Lane::LiteralText {
            Lane::Int
        } else {
            self.err
        }
    }

    fn owns_payload(self) -> bool {
        [self.ok, self.err]
            .iter()
            .any(|l| matches!(l, Lane::IntVector | Lane::Nested(_, true)))
    }

    fn storage_type(self) -> Type {
        if self.owns_payload() {
            Type::Vec(Box::new(Lane::IntVector.ty()))
        } else {
            Lane::IntVector.ty()
        }
    }
}

fn pair(
    records: &mut Records,
    t: Option<&Type>,
    span: Span,
    native_text: bool,
) -> Check<Option<Pair>> {
    let Some(Type::Named(n, _)) = t else {
        return Ok(None);
    };
    let n = n.replace(' ', "");
    let Some(args) = n.strip_prefix("Result<").and_then(|s| s.strip_suffix('>')) else {
        return Ok(None);
    };
    let fail = || {
        error(
            span,
            "checked Result requires a supported scalar, record or Vec<int> in each branch",
        )
    };
    // Only a comma outside an inner type application separates Ok and Err.
    let mut depth = 0usize;
    let mut split = None;
    for (i, byte) in args.bytes().enumerate() {
        match byte {
            b'<' => {
                depth += 1;
                if depth > 16 {
                    return Err(error(
                        span,
                        "checked Result nesting exceeds 16 inner levels",
                    ));
                }
            }
            b'>' => depth = depth.checked_sub(1).ok_or_else(fail)?,
            b',' if depth == 0 && split.is_some() => return Err(fail()),
            b',' if depth == 0 => split = Some(i),
            _ => {}
        }
    }
    if depth != 0 {
        return Err(fail());
    }
    let i = split.ok_or_else(fail)?;
    let (a, b) = (&args[..i], &args[i + 1..]);
    let mut scalar = |s: &str| match s {
        "i64" | "int" => Ok(Lane::Int),
        "bool" => Ok(Lane::Bool),
        "float" | "f64" => Ok(Lane::Float),
        "Vec<int>" | "Vec<i64>" => Ok(Lane::IntVector),
        _ if s.starts_with("Result<") => {
            let t = Type::Named(s.to_owned(), vec![]);
            let inner = pair(records, Some(&t), span, native_text)?.ok_or_else(fail)?;
            Ok(records.nested(inner))
        }
        _ if s.contains('<') => Err(fail()),
        _ => records.resolve(s, span, native_text),
    };
    let ok = match a {
        "Vec<int>" | "Vec<i64>" => Lane::IntVector,
        "str" | "String" if native_text => Lane::NativeText,
        "JsonDocument" if native_text => Lane::JsonDocument,
        _ => scalar(a)?,
    };
    Ok(Some(Pair {
        ok,
        err: if matches!(b, "str" | "String") {
            if native_text {
                Lane::NativeText
            } else {
                Lane::LiteralText
            }
        } else {
            scalar(b)?
        },
    }))
}
fn ident(s: &str, at: Span) -> Expr {
    Expr::new(E::Ident(s.into()), at)
}
fn int(i: i64, at: Span) -> Expr {
    Expr::new(E::Literal(Literal::Int(i)), at)
}
fn bind(s: &str, t: Type, v: Expr, at: Span) -> Stmt {
    Stmt::Let {
        name: s.into(),
        ty: Some(t),
        value: Some(v),
        mutable: false,
        span: at,
    }
}
fn index(s: &str, i: i64, at: Span) -> Expr {
    index_expr(ident(s, at), i, at)
}
fn index_expr(base: Expr, i: i64, at: Span) -> Expr {
    Expr::new(
        E::Index {
            base: Box::new(base),
            index: Box::new(int(i, at)),
        },
        at,
    )
}
fn method_field(owner: &str, field: &str, at: Span) -> Expr {
    Expr::new(
        E::Member {
            base: Box::new(ident(owner, at)),
            field: field.into(),
            optional: false,
        },
        at,
    )
}
fn method(base: Expr, name: &str, at: Span) -> Expr {
    let member = Expr::new(
        E::Member {
            base: Box::new(base),
            field: name.into(),
            optional: false,
        },
        at,
    );
    Expr::new(
        E::Call {
            callee: Box::new(member),
            args: Vec::new(),
            turbofish: None,
        },
        at,
    )
}
fn storage_bind(s: &str, pair: Pair, value: Expr, at: Span, take: bool) -> Stmt {
    Stmt::Let {
        name: s.into(),
        ty: Some(pair.storage_type()),
        value: Some(value),
        mutable: take && pair.owns_payload(),
        span: at,
    }
}
fn truth(x: Expr, at: Span) -> Expr {
    Expr::new(
        E::Binary {
            op: BinOp::Ne,
            lhs: Box::new(x),
            rhs: Box::new(int(0, at)),
        },
        at,
    )
}
fn tag(s: &str, pair: Pair, at: Span) -> Expr {
    let tag = index(s, 0, at);
    if pair.owns_payload() {
        index_expr(tag, 0, at)
    } else {
        tag
    }
}
const ERROR_TEXT: &str = "<Result literal error text>";

fn invoke(name: &str, args: Vec<Expr>, at: Span) -> Expr {
    Expr::new(
        E::Call {
            callee: Box::new(ident(name, at)),
            args,
            turbofish: None,
        },
        at,
    )
}

fn header_at(s: &str, p: Pair, i: i64, at: Span) -> Expr {
    if p.owns_payload() {
        index_expr(index(s, 0, at), i, at)
    } else {
        index(s, i, at)
    }
}
fn take_child(slot: &str, at: Span) -> Expr {
    method(method(ident(slot, at), "pop", at), "unwrap", at)
}
fn payload(records: &Records, s: &str, pair: Pair, lane: Lane, at: Span) -> Expr {
    if let Lane::Nested(i, owns) = lane {
        let width = records.nested[i].1;
        let inner = Expr::new(
            E::Array(
                (1..=width)
                    .map(|j| header_at(s, pair, j as i64, at))
                    .collect(),
            ),
            at,
        );
        return if owns {
            Expr::new(E::Array(vec![inner, take_child(s, at)]), at)
        } else {
            inner
        };
    }
    if matches!(lane, Lane::Record(_)) {
        return records.read(lane, s, pair.owns_payload(), &mut 1, at);
    }
    if lane == Lane::IntVector {
        // Only generated Ok branches can extract the child. Removing it
        // transfers ownership; recursive drop now sees just the header.
        return take_child(s, at);
    }
    let v = if pair.owns_payload() {
        index_expr(index(s, 0, at), 1, at)
    } else {
        index(s, 1, at)
    };
    match lane {
        Lane::Bool => truth(v, at),
        Lane::Float => invoke("native_math_from_bits64", vec![v], at),
        Lane::LiteralText => invoke(ERROR_TEXT, vec![v], at),
        Lane::NativeText => invoke(NATIVE_TEXT_UNPACK, vec![v], at),
        Lane::JsonDocument => Expr::new(
            E::StructLit {
                name: "JsonDocument".into(),
                fields: vec![("text".into(), invoke(NATIVE_TEXT_UNPACK, vec![v], at))],
                spread: None,
            },
            at,
        ),
        _ => v,
    }
}
fn block(stmts: Vec<Stmt>, at: Span) -> Block {
    Block {
        stmts,
        tail: None,
        span: at,
    }
}
fn ret(v: Expr, at: Span) -> Stmt {
    Stmt::Return {
        value: Some(v),
        span: at,
    }
}
fn hidden(n: &str) -> String {
    format!("<Result function {n}>")
}
fn callee(e: &Expr) -> Option<&str> {
    if let E::Call {
        callee,
        turbofish: None,
        ..
    } = &e.kind
    {
        if let E::Ident(n) = &callee.kind {
            return Some(n);
        }
    }
    None
}

// Typed locals also occur in programs with no Result-returning function.
// In particular, --owned receives an AST whose Fx imports are already expanded.
fn has_result_local(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Let {
            ty: Some(Type::Named(name, _)),
            ..
        } => name.starts_with("Result<"),
        Stmt::If { then, els, .. } => {
            then.stmts.iter().any(has_result_local) || els.as_deref().is_some_and(has_result_local)
        }
        Stmt::While { body, .. }
        | Stmt::Loop { body, .. }
        | Stmt::For { body, .. }
        | Stmt::BlockStmt(body)
        | Stmt::Defer { body, .. }
        | Stmt::Unsafe { body, .. } => body.stmts.iter().any(has_result_local),
        _ => false,
    }
}
pub(super) fn lower(p: &mut Program, native_text: bool) -> Check<bool> {
    let mut records = Records::new(p);
    let mut sigs = HashMap::new();
    for item in &p.items {
        if let Item::Function {
            name,
            return_type,
            span,
            ..
        } = item
        {
            if let Some(pair) = pair(&mut records, return_type.as_ref(), *span, native_text)? {
                if name == "main" || sigs.insert(name.clone(), pair).is_some() {
                    return Err(error(
                        *span,
                        "duplicate Result function or Result-returning main",
                    ));
                }
            }
        }
    }
    // Source parameters accept the copyable Results. Each call passes fresh
    // storage to a hidden name, so no unchecked call can forge one.
    let mut inputs: HashMap<String, Vec<Option<Pair>>> = HashMap::new();
    let mut returns = HashMap::new();
    for item in &p.items {
        if let Item::Function {
            name,
            params,
            return_type,
            ..
        } = item
        {
            if let Some(ty) = return_type {
                returns.insert(name.clone(), ty.clone());
            }
            if name.starts_with("@fx") {
                continue;
            }
            let mut row = Vec::with_capacity(params.len());
            for param in params {
                let input = pair(&mut records, param.ty.as_ref(), param.span, native_text)?;
                if input.is_some_and(Pair::owns_payload) {
                    return Err(error(
                        param.span,
                        "a Result parameter cannot own a vector; match it in the caller",
                    ));
                }
                row.push(input);
            }
            if row.iter().any(Option::is_some) {
                if name == "main" {
                    return Err(error(Span::default(), "main cannot take a Result"));
                }
                inputs.insert(name.clone(), row);
            }
        }
    }
    if sigs.is_empty() && inputs.is_empty() && !p.items.iter().any(|item|matches!(item,Item::Function{body,..} if body.stmts.iter().any(has_result_local))) {
        return Ok(false);
    }
    for item in &p.items {
        if matches!(item,Item::Function{name,..} if matches!(name.as_str(),"Ok"|"Err"))
            || matches!(item,Item::Enum{name,..} | Item::Struct{name,..} if name=="Result")
        {
            return Err(error(
                Span::default(),
                "checked Result constructors and type must not be shadowed",
            ));
        }
    }
    let mut texts = Vec::new();
    let mut scalar_calls = super::order::Scalars::of(&p.items);
    for name in inputs.keys() {
        if returns
            .get(name)
            .is_some_and(|ty| matches!(ty, Type::Int | Type::Bool | Type::Float | Type::Str))
        {
            scalar_calls.insert(hidden(name));
        }
    }
    for item in &mut p.items {
        if let Item::Function {
            name,
            return_type,
            body,
            params,
            ..
        } = item
        {
            let mut input_results = HashMap::new();
            // Only generated callbacks have a statically established inner
            // Result argument. Keep ordinary source parameters checked.
            if name.starts_with("@fx") {
                for p in params.iter_mut() {
                    if let Some(inner) = pair(&mut records, p.ty.as_ref(), p.span, native_text)? {
                        input_results.insert(p.name.clone(), (p.name.clone(), inner));
                        p.ty = Some(inner.storage_type());
                    }
                }
            }
            let mut param_results = HashSet::new();
            if let Some(row) = inputs.get(name.as_str()) {
                for (i, (p, inner)) in params.iter_mut().zip(row).enumerate() {
                    if let Some(inner) = *inner {
                        // Source cannot name the storage, so it cannot index it.
                        let slot = format!("<Result param {i}>");
                        param_results.insert(p.name.clone());
                        input_results.insert(p.name.clone(), (slot.clone(), inner));
                        p.name = slot;
                        p.ty = Some(inner.storage_type());
                    }
                }
            }
            param_results.extend(input_results.keys().cloned());
            let result = sigs.get(name).copied();
            if let Some(pair) = result {
                *name = hidden(name);
                *return_type = Some(pair.storage_type())
            } else if inputs.contains_key(name.as_str()) {
                *name = hidden(name);
            }
            let mut l = Lower {
                records: &mut records,
                sigs: &sigs,
                result,
                next: 0,
                scalars: params
                    .iter()
                    .map(|p| p.name.clone())
                    .filter(|p| !input_results.contains_key(p))
                    .collect(),
                results: param_results,
                inputs: &inputs,
                returns: &returns,
                lazy: false,
                scalar_calls: &scalar_calls,
                tries: false,
                locals: vec![input_results],
                texts: &mut texts,
                native_text,
            };
            l.block(body, true)?;
        }
    }
    if !texts.is_empty()
        || records
            .nested
            .iter()
            .any(|(p, _)| p.err == Lane::LiteralText)
        || sigs
            .values()
            .chain(inputs.values().flatten().flatten())
            .any(|pair| pair.err == Lane::LiteralText)
    {
        p.items.push(text_lookup(texts));
    }
    Ok(true)
}

fn text_lookup(texts: Vec<mikasa_syntax::expr::StrTemplate>) -> Item {
    let at = Span::default();
    let mut statements = Vec::new();
    for (id, text) in texts.into_iter().enumerate() {
        let is_match = Expr::new(
            E::Binary {
                op: BinOp::Eq,
                lhs: Box::new(ident("id", at)),
                rhs: Box::new(int(id as i64, at)),
            },
            at,
        );
        statements.push(Stmt::If {
            cond: is_match,
            let_pattern: None,
            then: block(
                vec![ret(Expr::new(E::Literal(Literal::Str(text)), at), at)],
                at,
            ),
            els: None,
            span: at,
        });
    }
    // The selector and IDs are emitted only by Result lowering, not the lexer.
    // An empty fallback also handles Result signatures with no constructible Err.
    statements.push(ret(
        Expr::new(
            E::Literal(Literal::Str(mikasa_syntax::expr::StrTemplate {
                parts: vec![StrPart::Lit(String::new())],
            })),
            at,
        ),
        at,
    ));
    Item::Function {
        name: ERROR_TEXT.into(),
        return_type: Some(Type::Str),
        is_unsafe: false,
        params: vec![mikasa_syntax::program::Param {
            name: "id".into(),
            ty: Some(Type::Int),
            span: at,
        }],
        body: block(statements, at),
        span: at,
    }
}
struct Lower<'a> {
    records: &'a mut Records,
    sigs: &'a HashMap<String, Pair>,
    result: Option<Pair>,
    next: usize,
    locals: Vec<HashMap<String, (String, Pair)>>,
    scalars: HashSet<String>,
    results: HashSet<String>,
    texts: &'a mut Vec<mikasa_syntax::expr::StrTemplate>,
    native_text: bool,
    inputs: &'a HashMap<String, Vec<Option<Pair>>>,
    returns: &'a HashMap<String, Type>,
    /// Inside an operand that may not run, or runs once per iteration.
    lazy: bool,
    scalar_calls: &'a super::order::Scalars,
    /// Inside a binding, where `?` in operands is lowered afterwards.
    tries: bool,
}

/// Whether `e` holds a `?` that [`Lower::try_binding`] would lower.
fn has_try(e: &Expr) -> bool {
    match &e.kind {
        E::Try { .. } => true,
        E::Binary { lhs, rhs, .. } => has_try(lhs) || has_try(rhs),
        E::Unary {
            op: UnOp::Neg | UnOp::Not,
            expr,
        } => has_try(expr),
        _ => false,
    }
}

/// The values a block can end with, through final `if` chains.
fn block_values<'e>(body: &'e Block, out: &mut Vec<&'e Expr>) {
    fn of<'e>(stmt: &'e Stmt, out: &mut Vec<&'e Expr>) {
        match stmt {
            Stmt::BlockStmt(body) => block_values(body, out),
            Stmt::If {
                then,
                els: Some(els),
                ..
            } => {
                block_values(then, out);
                of(els, out);
            }
            _ => {}
        }
    }
    match (&body.tail, body.stmts.last()) {
        (Some(tail), _) => out.push(tail),
        (None, Some(last)) => of(last, out),
        (None, None) => {}
    }
}

/// Store the value a block ends with in `slot`, on every path that ends.
fn store_value(body: &mut Block, slot: &str, at: Span) -> Check<()> {
    fn store(value: Expr, slot: &str, at: Span) -> Stmt {
        super::ast_walk::assign(ident(slot, at), value, at)
    }
    fn of(stmt: &mut Stmt, slot: &str, at: Span) -> Check<()> {
        match stmt {
            Stmt::Return { .. } | Stmt::Break { .. } | Stmt::Continue { .. } => Ok(()),
            Stmt::Loop { .. } => Ok(()),
            Stmt::BlockStmt(body) => store_value(body, slot, at),
            Stmt::If {
                then,
                els: Some(els),
                ..
            } => {
                store_value(then, slot, at)?;
                of(els, slot, at)
            }
            Stmt::Expr(value)
                if matches!(value.kind, E::Match { .. } | E::If { .. } | E::Block(_)) =>
            {
                *stmt = store(value.clone(), slot, at);
                Ok(())
            }
            other => Err(error(
                other.span(),
                "this Result match arm ends without a value",
            )),
        }
    }
    if let Some(tail) = body.tail.take() {
        body.stmts.push(store(*tail, slot, at));
        return Ok(());
    }
    match body.stmts.last_mut() {
        Some(last) => of(last, slot, at),
        None => Err(error(at, "this Result match arm ends without a value")),
    }
}
impl Lower<'_> {
    fn scalar(&mut self, name: &str, at: Span) -> Check<()> {
        if self.results.contains(name) {
            return Err(error(at, "cannot shadow or reassign a checked Result"));
        }
        self.scalars.insert(name.to_owned());
        Ok(())
    }
    fn temp(&mut self) -> String {
        self.next += 1;
        format!("<Result slot {}>", self.next)
    }
    fn value(&self, e: &mut Expr) -> Option<Pair> {
        if let E::Ident(n) = &e.kind {
            for scope in self.locals.iter().rev() {
                if let Some((s, p)) = scope.get(n) {
                    // Scalar Results are Copy, unlike their private storage.
                    // An owning Result must move the entire private owner.
                    *e = if p.owns_payload() {
                        ident(s, e.span)
                    } else {
                        Expr::new(
                            E::Array(
                                (0..=self.records.width(p.ok).max(self.records.width(p.err)))
                                    .map(|i| index(s, i as i64, e.span))
                                    .collect(),
                            ),
                            e.span,
                        )
                    };
                    return Some(*p);
                }
            }
        }
        let n = callee(e)?;
        let p = *self.sigs.get(n)?;
        let name = hidden(n);
        if let E::Call { callee, .. } = &mut e.kind {
            **callee = ident(&name, callee.span)
        }
        Some(p)
    }
    fn returning(&mut self, mut e: Expr, p: Pair, out: &mut Vec<Stmt>) -> Check<Expr> {
        let at = e.span;
        if let Some(q) = self.value(&mut e) {
            return if p == q {
                let slot = self.temp();
                out.push(storage_bind(&slot, p, e, at, false));
                Ok(ident(&slot, at))
            } else {
                Err(error(at, "Result type mismatch"))
            };
        }
        let err = match callee(&e) {
            Some("Ok") => false,
            Some("Err") => true,
            _ => {
                return Err(error(
                    at,
                    "expected Ok(payload), Err(payload), or matching Result",
                ))
            }
        };
        let E::Call { mut args, .. } = e.kind else {
            unreachable!()
        };
        if args.len() != 1 {
            return Err(error(at, "Result constructor requires one payload"));
        }
        let mut arg = args.pop().unwrap();
        self.try_binding(&mut arg, out)?;
        if let Lane::Nested(id, _) = if err { p.err } else { p.ok } {
            arg = self.returning(arg, self.records.nested[id].0, out)?;
        }
        if err && p.err == Lane::LiteralText {
            let E::Literal(Literal::Str(text)) = arg.kind else {
                return Err(error(
                    at,
                    "checked string Result Err requires a literal without interpolation",
                ));
            };
            if text
                .parts
                .iter()
                .any(|part| matches!(part, StrPart::Expr(_)))
            {
                return Err(error(
                    at,
                    "checked string Result Err requires a literal without interpolation",
                ));
            }
            let id = self
                .texts
                .iter()
                .position(|known| known == &text)
                .unwrap_or_else(|| {
                    let id = self.texts.len();
                    self.texts.push(text);
                    id
                });
            arg = int(id as i64, at);
        }
        Ok(self.pack(p, err, arg, out, at))
    }

    fn pack(&mut self, p: Pair, err: bool, arg: Expr, out: &mut Vec<Stmt>, at: Span) -> Expr {
        let lane = if err { p.error_storage_lane() } else { p.ok };
        let n = self.temp();
        let (stored, lane) = if let Lane::Nested(id, _) = lane {
            out.push(storage_bind(&n, self.records.nested[id].0, arg, at, true));
            (n, lane)
        } else if lane == Lane::JsonDocument {
            out.push(bind(
                &n,
                Type::Named("JsonDocument".into(), vec![]),
                arg,
                at,
            ));
            let text = self.temp();
            out.push(bind(&text, Type::Str, method_field(&n, "text", at), at));
            (text, Lane::NativeText)
        } else {
            out.push(bind(&n, self.records.ty(lane), arg, at));
            (n, lane)
        };
        let mut header = vec![int(i64::from(err), at)];
        // The first row holds all discriminants and inline fields. At
        // most one path can own a vector. Keep that child in the last row.
        let child = match lane {
            Lane::IntVector => Some(ident(&stored, at)),
            Lane::Nested(i, owns) => {
                let (inner, width) = self.records.nested[i];
                header.extend((0..width).map(|j| header_at(&stored, inner, j as i64, at)));
                owns.then(|| take_child(&stored, at))
            }
            _ => {
                self.records.pack(lane, ident(&stored, at), at, &mut header);
                None
            }
        };
        header.resize_with(
            1 + self.records.width(p.ok).max(self.records.width(p.err)),
            || int(0, at),
        );
        let members = if p.owns_payload() {
            vec![
                Expr::new(E::Array(header), at),
                child.unwrap_or_else(|| Expr::new(E::Array(vec![]), at)),
            ]
        } else {
            header
        };
        let slot = self.temp();
        out.push(storage_bind(
            &slot,
            p,
            Expr::new(E::Array(members), at),
            at,
            false,
        ));
        ident(&slot, at)
    }
    fn unwrap_literal_result(&mut self, e: &mut Expr, out: &mut Vec<Stmt>) -> Check<()> {
        let E::Call {
            callee,
            args,
            turbofish: None,
        } = &e.kind
        else {
            return Ok(());
        };
        let E::Member {
            base,
            field,
            optional: false,
        } = &callee.kind
        else {
            return Ok(());
        };
        if field == "@fx_take" {
            let E::Ident(name) = &base.kind else {
                return Err(error(e.span, "invalid FxBox receiver"));
            };
            let Some((owner, p)) = self.locals.iter().rev().find_map(|l| l.get(name)).cloned()
            else {
                return Err(error(e.span, "missing FxBox owner"));
            };
            let at = e.span;
            let slot = self.temp();
            out.push(storage_bind(&slot, p, ident(&owner, at), at, true));
            let result = self.temp();
            out.push(bind(
                &result,
                self.records.ty(p.ok),
                payload(self.records, &slot, p, p.ok, at),
                at,
            ));
            if let Lane::Nested(id, _) = p.ok {
                self.locals
                    .last_mut()
                    .unwrap()
                    .insert(result.clone(), (result.clone(), self.records.nested[id].0));
            }
            *e = ident(&result, at);
            return Ok(());
        }
        if matches!(field.as_str(), "is_ok" | "is_err") && args.is_empty() {
            let op = if field == "is_ok" {
                BinOp::Eq
            } else {
                BinOp::Ne
            };
            let at = e.span;
            let test = |tag| super::ast_walk::binary(op, tag, int(0, at), at);
            if let E::Ident(name) = &base.kind {
                if let Some((slot, p)) = self.locals.iter().rev().find_map(|l| l.get(name)) {
                    *e = test(tag(slot, *p, at));
                }
                return Ok(());
            }
            let mut value = *base.clone();
            let Some(p) = self.value(&mut value) else {
                return Ok(());
            };
            if self.lazy {
                return Err(error(
                    at,
                    "bind this Result before testing it in a conditional or loop operand",
                ));
            }
            let n = self.temp();
            out.push(storage_bind(&n, p, value, at, false));
            *e = test(tag(&n, p, at));
            return Ok(());
        }
        if field != "unwrap" || !args.is_empty() {
            return Ok(());
        }
        let mut value = *base.clone();
        let Some(p) = self.value(&mut value) else {
            return Ok(());
        };
        if !matches!(p.err, Lane::LiteralText | Lane::NativeText) {
            return Ok(());
        }
        let at = e.span;
        let n = self.temp();
        out.push(storage_bind(&n, p, value, at, true));
        // Print the library diagnostic, then use the checked native arithmetic
        // trap. Never read or synthesize a success payload on an Err.
        let trap = Expr::new(
            E::Binary {
                op: BinOp::Div,
                lhs: Box::new(int(1, at)),
                rhs: Box::new(int(0, at)),
            },
            at,
        );
        let failure = vec![
            Stmt::Expr(invoke(
                "eprintln",
                vec![payload(self.records, &n, p, p.err, at)],
                at,
            )),
            Stmt::Expr(trap),
        ];
        out.push(Stmt::If {
            cond: truth(tag(&n, p, at), at),
            let_pattern: None,
            then: block(failure, at),
            els: None,
            span: at,
        });
        let success = self.temp();
        out.push(bind(
            &success,
            self.records.ty(p.ok),
            payload(self.records, &n, p, p.ok, at),
            at,
        ));
        *e = ident(&success, at);
        Ok(())
    }

    fn try_binding(&mut self, e: &mut Expr, out: &mut Vec<Stmt>) -> Check<()> {
        let at = e.span;
        if let E::Binary { op, lhs, rhs } = &mut e.kind {
            let mut right = Vec::new();
            let before = out.len();
            self.try_binding(lhs, out)?;
            self.try_binding(rhs, &mut right)?;
            if matches!(op, BinOp::And | BinOp::Or) && (before != out.len() || !right.is_empty()) {
                // Keep the entire right operand (including its early returns)
                // inside its evaluation branch, never in the enclosing prelude.
                let slot = self.temp();
                let first = std::mem::replace(lhs.as_mut(), ident(&slot, at));
                out.push(Stmt::Let {
                    name: slot.clone(),
                    ty: Some(Type::Bool),
                    value: Some(first),
                    mutable: true,
                    span: at,
                });
                let cond = if *op == BinOp::And {
                    ident(&slot, at)
                } else {
                    Expr::new(
                        E::Unary {
                            op: UnOp::Not,
                            expr: Box::new(ident(&slot, at)),
                        },
                        at,
                    )
                };
                let second = std::mem::replace(rhs.as_mut(), ident(&slot, at));
                right.push(Stmt::Expr(Expr::new(
                    E::Assign {
                        target: Box::new(ident(&slot, at)),
                        op: AssignOp::Plain,
                        value: Box::new(second),
                    },
                    at,
                )));
                out.push(Stmt::If {
                    cond,
                    let_pattern: None,
                    then: block(right, at),
                    els: None,
                    span: at,
                });
                *e = ident(&slot, at);
                return Ok(());
            }
            if !right.is_empty() {
                // Evaluate the complete left operand before any right-hand call
                // or early return, even when only the right operand contains `?`.
                let slot = self.temp();
                let replacement = ident(&slot, lhs.span);
                let original = std::mem::replace(lhs.as_mut(), replacement);
                out.push(Stmt::Let {
                    name: slot,
                    ty: None,
                    value: Some(original),
                    mutable: false,
                    span: at,
                });
                out.append(&mut right);
            }
            return Ok(());
        }
        if let E::Unary {
            op: UnOp::Neg | UnOp::Not,
            expr,
        } = &mut e.kind
        {
            return self.try_binding(expr, out);
        }
        let E::Try { expr } = &mut e.kind else {
            return Ok(());
        };
        let p = self
            .value(expr)
            .ok_or_else(|| error(at, "? requires a typed Result"))?;
        let result = self.result.filter(|r| r.err == p.err).ok_or_else(|| {
            error(
                at,
                "? requires an enclosing Result with the same error type",
            )
        })?;
        let n = self.temp();
        out.push(storage_bind(&n, p, *expr.clone(), at, true));
        let mut failure = Vec::new();
        let error_value = if result == p {
            ident(&n, at)
        } else {
            self.pack(
                result,
                true,
                payload(self.records, &n, p, p.error_storage_lane(), at),
                &mut failure,
                at,
            )
        };
        failure.push(ret(error_value, at));
        out.push(Stmt::If {
            cond: truth(tag(&n, p, at), at),
            let_pattern: None,
            then: block(failure, at),
            els: None,
            span: at,
        });
        if let Lane::Nested(i, _) = p.ok {
            let slot = self.temp();
            let inner = self.records.nested[i].0;
            out.push(storage_bind(
                &slot,
                inner,
                payload(self.records, &n, p, p.ok, at),
                at,
                false,
            ));
            self.locals
                .last_mut()
                .unwrap()
                .insert(slot.clone(), (slot.clone(), inner));
            *e = ident(&slot, at);
        } else if p.owns_payload() || matches!(p.ok, Lane::Record(_)) {
            // A take must occur in a typed owner initializer, not as an
            // untyped inline expression. Later use moves this fresh owner.
            let value = self.temp();
            out.push(bind(
                &value,
                self.records.ty(p.ok),
                payload(self.records, &n, p, p.ok, at),
                at,
            ));
            *e = ident(&value, at);
        } else {
            *e = payload(self.records, &n, p, p.ok, at);
        }
        Ok(())
    }
    fn hoist_lazy(&mut self, e: &mut Expr, out: &mut Vec<Stmt>) -> Check<()> {
        let outer = std::mem::replace(&mut self.lazy, true);
        let done = self.hoist_unwraps(e, out);
        self.lazy = outer;
        done
    }

    /// The type of a value produced by both arms of a Result match.
    fn arm_type(&self, e: &Expr, bound: Option<(&str, Lane)>) -> Option<Type> {
        let ty = match &e.kind {
            E::Literal(Literal::Int(_)) => Type::Int,
            E::Literal(Literal::Bool(_)) => Type::Bool,
            E::Literal(Literal::Float(_)) => Type::Float,
            E::Literal(Literal::Str(_)) => Type::Str,
            E::Ident(name) => match bound {
                Some((bound, lane)) if bound == name => self.records.ty(lane),
                _ => return None,
            },
            E::Unary { op: UnOp::Not, .. } => Type::Bool,
            E::Unary {
                op: UnOp::Neg,
                expr,
            } => return self.arm_type(expr, bound),
            E::Binary { op, lhs, rhs } => match op {
                BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
                | BinOp::And
                | BinOp::Or => Type::Bool,
                _ => {
                    return self
                        .arm_type(lhs, bound)
                        .or_else(|| self.arm_type(rhs, bound))
                }
            },
            E::Call { callee, args, .. } => match &callee.kind {
                E::Ident(name) => self.returns.get(name)?.clone(),
                E::Member { field, .. } if field == "to_string" && args.is_empty() => Type::Str,
                E::Member { field, .. } if matches!(field.as_str(), "len" | "byte_len") => {
                    Type::Int
                }
                _ => return None,
            },
            E::Block(block) => {
                let mut values = Vec::new();
                block_values(block, &mut values);
                return values.into_iter().find_map(|v| self.arm_type(v, bound));
            }
            _ => return None,
        };
        super::ast_walk::placeholder(&ty, e.span).map(|_| ty)
    }

    /// `f(match r { Ok(v) => a, Err(e) => b })` stores the chosen arm in a
    /// slot before the statement. Each arm still runs only on its own path.
    fn hoist_match(&mut self, e: &mut Expr, out: &mut Vec<Stmt>) -> Check<()> {
        let E::Match { scrutinee, arms } = &e.kind else {
            return Ok(());
        };
        let Some(p) = self.value(&mut scrutinee.clone()) else {
            return Ok(());
        };
        let at = e.span;
        if self.lazy {
            return Err(error(
                at,
                "bind the value of this Result match before a conditional or loop operand",
            ));
        }
        let mut found: Option<Type> = None;
        for arm in arms {
            let bound = match &arm.pattern {
                Pattern::TupleStruct { name, elems } => match elems.as_slice() {
                    [Pattern::Ident(v)] => {
                        Some((v.as_str(), if name == "Err" { p.err } else { p.ok }))
                    }
                    _ => None,
                },
                _ => None,
            };
            if let Some(ty) = self.arm_type(&arm.body, bound) {
                if found.as_ref().is_some_and(|known| *known != ty) {
                    return Err(error(arm.span, "Result match arms have different types"));
                }
                found = Some(ty);
            }
        }
        let ty = found.ok_or_else(|| {
            error(
                at,
                "cannot infer the value of this Result match; return it from a typed function",
            )
        })?;
        let slot = self.temp();
        let initial = super::ast_walk::placeholder(&ty, at).expect("scalar arm type");
        out.push(Stmt::Let {
            name: slot.clone(),
            ty: Some(ty),
            value: Some(initial),
            mutable: true,
            span: at,
        });
        let mut lowered = std::mem::replace(e, ident(&slot, at));
        if let E::Match { arms, .. } = &mut lowered.kind {
            for arm in arms {
                let store = |v: Expr| super::ast_walk::assign(ident(&slot, at), v, at);
                match &mut arm.body.kind {
                    E::Block(body) => store_value(body, &slot, at)?,
                    _ => {
                        let value = std::mem::replace(&mut arm.body, int(0, at));
                        arm.body = Expr::new(E::Block(block(vec![store(value)], at)), at);
                    }
                }
            }
        }
        self.stmt(Stmt::Expr(lowered), out)
    }

    /// Check a Result argument against its parameter and pass storage.
    fn pass_result(&mut self, arg: &mut Expr, expected: Pair, out: &mut Vec<Stmt>) -> Check<()> {
        let at = arg.span;
        if let Some(actual) = self.value(arg) {
            if actual != expected {
                return Err(error(at, "Result type mismatch"));
            }
        } else if self.lazy {
            return Err(error(
                at,
                "bind this Result before passing it in a conditional or loop operand",
            ));
        } else {
            *arg = self.returning(arg.clone(), expected, out)?;
        }
        Ok(())
    }

    fn finish(
        &mut self,
        order: super::order::Sequence,
        operands: Vec<&mut Expr>,
        out: &mut Vec<Stmt>,
    ) {
        let next = &mut self.next;
        order.finish(
            operands,
            out,
            &mut || {
                *next += 1;
                format!("<Result slot {next}>")
            },
            self.scalar_calls,
        );
    }

    /// Lower operands left to right, keeping that order when one moves out.
    fn sequence(&mut self, mut operands: Vec<&mut Expr>, out: &mut Vec<Stmt>) -> Check<()> {
        let outer = std::mem::replace(&mut self.tries, false);
        let mut order = super::order::Sequence::default();
        let mut done = Ok(());
        for operand in operands.iter_mut() {
            let mut moved = Vec::new();
            done = self.hoist_unwraps(operand, &mut moved);
            if done.is_err() {
                break;
            }
            order.push(moved);
        }
        self.tries = outer;
        done?;
        self.finish(order, operands, out);
        Ok(())
    }

    fn hoist_unwraps(&mut self, e: &mut Expr, out: &mut Vec<Stmt>) -> Check<()> {
        let row = callee(e).and_then(|name| {
            let row = self.inputs.get(name)?.clone();
            let renamed = (!self.sigs.contains_key(name)).then(|| hidden(name));
            Some((row, renamed))
        });
        let tries = std::mem::replace(&mut self.tries, false);
        let done = self.hoist_parts(e, row, tries, out);
        self.tries = tries;
        done?;
        self.unwrap_literal_result(e, out)
    }

    fn hoist_parts(
        &mut self,
        e: &mut Expr,
        row: Option<(Vec<Option<Pair>>, Option<String>)>,
        tries: bool,
        out: &mut Vec<Stmt>,
    ) -> Check<()> {
        match &mut e.kind {
            E::Literal(Literal::Str(template)) => {
                let parts = template
                    .parts
                    .iter_mut()
                    .filter_map(|part| match part {
                        StrPart::Expr(inner) => Some(inner.as_mut()),
                        _ => None,
                    })
                    .collect();
                self.sequence(parts, out)?;
            }
            E::Unary {
                op: UnOp::Neg | UnOp::Not,
                expr: base,
            } => {
                self.tries = tries;
                self.hoist_unwraps(base, out)?;
            }
            E::Member { base, .. } | E::Unary { expr: base, .. } | E::Try { expr: base } => {
                self.hoist_unwraps(base, out)?;
            }
            E::Call { callee, args, .. } => {
                self.hoist_unwraps(callee, out)?;
                let (row, renamed) = row.unwrap_or_default();
                let mut order = super::order::Sequence::default();
                for (i, arg) in args.iter_mut().enumerate() {
                    let mut moved = Vec::new();
                    self.hoist_unwraps(arg, &mut moved)?;
                    self.hoist_match(arg, &mut moved)?;
                    if let Some(Some(expected)) = row.get(i) {
                        self.pass_result(arg, *expected, &mut moved)?;
                    }
                    order.push(moved);
                }
                self.finish(order, args.iter_mut().collect(), out);
                if let Some(renamed) = renamed {
                    callee.kind = E::Ident(renamed);
                }
            }
            E::Index { base, index } => {
                self.hoist_unwraps(base, out)?;
                self.hoist_unwraps(index, out)?;
            }
            E::Binary {
                op: BinOp::And | BinOp::Or,
                lhs,
                rhs,
            } => {
                self.tries = tries;
                self.hoist_unwraps(lhs, out)?;
                self.hoist_lazy(rhs, out)?;
            }
            E::NullCoalesce { lhs, rhs } => {
                self.hoist_unwraps(lhs, out)?;
                self.hoist_lazy(rhs, out)?;
            }
            E::Assign {
                target: lhs,
                value: rhs,
                ..
            } => {
                self.hoist_unwraps(lhs, out)?;
                self.hoist_unwraps(rhs, out)?;
            }
            E::Binary { lhs, rhs, .. } => {
                self.tries = tries;
                self.hoist_unwraps(lhs, out)?;
                let mut moved = Vec::new();
                self.hoist_unwraps(rhs, &mut moved)?;
                self.tries = false;
                if tries && !moved.is_empty() && has_try(lhs) {
                    self.try_binding(lhs, out)?;
                }
                let mut order = super::order::Sequence::default();
                order.push(Vec::new());
                order.push(moved);
                self.finish(order, vec![lhs, rhs], out);
            }
            E::Range {
                start: lhs,
                end: rhs,
                ..
            } => self.sequence(vec![lhs, rhs], out)?,
            E::Ternary { cond, then, els } => {
                self.hoist_unwraps(cond, out)?;
                self.hoist_lazy(then, out)?;
                self.hoist_lazy(els, out)?;
            }
            E::Array(items) | E::Tuple(items) => self.sequence(items.iter_mut().collect(), out)?,
            E::StructLit { fields, spread, .. } => {
                let mut operands: Vec<&mut Expr> = fields.iter_mut().map(|(_, v)| v).collect();
                if let Some(spread) = spread {
                    operands.push(spread);
                }
                self.sequence(operands, out)?;
            }
            E::If { cond, .. } => self.hoist_unwraps(cond, out)?,
            E::Match { scrutinee, .. } => self.hoist_unwraps(scrutinee, out)?,
            _ => {}
        }
        Ok(())
    }

    fn hoist_stmt(&mut self, stmt: &mut Stmt, out: &mut Vec<Stmt>) -> Check<()> {
        match stmt {
            Stmt::Let {
                value: Some(value), ..
            } => {
                self.tries = true;
                let done = self.hoist_unwraps(value, out);
                self.tries = false;
                done
            }
            Stmt::Return {
                value: Some(value), ..
            }
            | Stmt::Expr(value)
            | Stmt::Yield {
                value: Some(value), ..
            } => self.hoist_unwraps(value, out),
            Stmt::IncDec { target, .. } => self.hoist_unwraps(target, out),
            Stmt::If { cond, .. } => self.hoist_unwraps(cond, out),
            Stmt::While { cond, .. } => self.hoist_lazy(cond, out),
            Stmt::For { iter, .. } => self.hoist_unwraps(iter, out),
            _ => Ok(()),
        }
    }

    fn block(&mut self, b: &mut Block, function: bool) -> Check<()> {
        self.locals.push(HashMap::new());
        let mut out = vec![];
        for s in std::mem::take(&mut b.stmts) {
            self.stmt(s, &mut out)?
        }
        if let Some(tail) = &mut b.tail {
            self.hoist_unwraps(tail, &mut out)?;
        }
        if let Some(tail) = b.tail.take() {
            let result_match = matches!(&tail.kind, E::Match { scrutinee, .. } if self.value(&mut scrutinee.clone()).is_some());
            if function && (self.result.is_some() || matches!(tail.kind, E::Match { .. })) {
                self.stmt(ret(*tail, b.span), &mut out)?
            } else if result_match {
                // A nested arm block keeps a Result match as its tail. Lower it
                // here so named-enum lowering does not see Ok/Err arms.
                self.stmt(Stmt::Expr(*tail), &mut out)?
            } else {
                b.tail = Some(tail)
            }
        }
        b.stmts = out;
        self.locals.pop();
        Ok(())
    }
    fn stmt(&mut self, mut s: Stmt, out: &mut Vec<Stmt>) -> Check<()> {
        let at = s.span();
        self.hoist_stmt(&mut s, out)?;
        match &mut s {
            Stmt::Return { value: Some(e), .. } | Stmt::Expr(e)
                if matches!(&e.kind, E::Match { .. }) =>
            {
                let returns = matches!(s, Stmt::Return { .. });
                let e = match &mut s {
                    Stmt::Return { value: Some(e), .. } | Stmt::Expr(e) => e,
                    _ => unreachable!(),
                };
                let E::Match { scrutinee, arms } = &mut e.kind else {
                    unreachable!()
                };
                if let Some(p) = self.value(scrutinee) {
                    let n = self.temp();
                    out.push(storage_bind(&n, p, *scrutinee.clone(), at, true));
                    let mut branches = [None, None];
                    for a in arms {
                        let Pattern::TupleStruct { name, elems } = &a.pattern else {
                            return Err(error(a.span, "Result match requires Ok and Err arms"));
                        };
                        let i = match name.as_str() {
                            "Ok" => 0,
                            "Err" => 1,
                            _ => return Err(error(a.span, "unknown Result arm")),
                        };
                        if a.guard.is_some() || branches[i].is_some() || elems.len() != 1 {
                            return Err(error(
                                a.span,
                                "expected one unguarded arm per Result variant",
                            ));
                        }
                        let mut body = vec![];
                        let lane = if i == 1 { p.err } else { p.ok };
                        let mut bindings = HashMap::new();
                        if let (Pattern::Ident(name), Lane::Nested(id, _)) = (&elems[0], lane) {
                            bindings
                                .insert(name.clone(), (name.clone(), self.records.nested[id].0));
                        }
                        match &elems[0] {
                            Pattern::Wildcard => {}
                            Pattern::Ident(v) => body.push(bind(
                                v,
                                self.records.ty(lane),
                                payload(self.records, &n, p, lane, at),
                                at,
                            )),
                            _ => return Err(error(at, "expected payload binding")),
                        };
                        // An arm block can contain explicit returns and/or a
                        // tail value. Keep it a statement scope instead of
                        // trying to pack the entire block as a Result payload.
                        body.push(if returns {
                            if let E::Block(mut arm) = a.body.kind.clone() {
                                if let Some(tail) = arm.tail.take() {
                                    let span = tail.span;
                                    arm.stmts.push(ret(*tail, span));
                                }
                                Stmt::BlockStmt(arm)
                            } else {
                                ret(a.body.clone(), at)
                            }
                        } else if let E::Block(arm) = a.body.kind.clone() {
                            // Keep returns inside a statement arm as statements.
                            // A block expression would make ownership reject them.
                            Stmt::BlockStmt(arm)
                        } else {
                            Stmt::Expr(a.body.clone())
                        });
                        let mut branch = block(body, at);
                        self.locals.push(bindings);
                        self.block(&mut branch, false)?;
                        self.locals.pop();
                        branches[i] = Some(branch);
                    }
                    let [Some(ok), Some(err)] = branches else {
                        return Err(error(at, "non-exhaustive Result match"));
                    };
                    out.push(Stmt::If {
                        cond: truth(tag(&n, p, at), at),
                        let_pattern: None,
                        then: err,
                        els: Some(Box::new(Stmt::BlockStmt(ok))),
                        span: at,
                    });
                    return Ok(());
                }
            }
            Stmt::Let {
                name,
                value: Some(e),
                ty,
                mutable,
                ..
            } => {
                let original = name.clone();
                self.hoist_match(e, out)?;
                self.unwrap_literal_result(e, out)?;
                self.try_binding(e, out)?;
                let decl = pair(self.records, ty.as_ref(), at, self.native_text)?;
                if let Some(p) = self.value(e) {
                    if *mutable || ty.is_some() && decl != Some(p) {
                        return Err(error(
                            at,
                            "Result binding requires its matching immutable type",
                        ));
                    }
                    let n = self.temp();
                    self.locals
                        .last_mut()
                        .unwrap()
                        .insert(name.clone(), (n.clone(), p));
                    *name = n;
                    *ty = Some(p.storage_type());
                } else if let Some(p) = decl {
                    if *mutable {
                        return Err(error(at, "Result binding must be immutable"));
                    }
                    *e = self.returning(e.clone(), p, out)?;
                    let n = self.temp();
                    self.locals
                        .last_mut()
                        .unwrap()
                        .insert(name.clone(), (n.clone(), p));
                    *name = n;
                    *ty = Some(p.storage_type())
                }
                if original != *name {
                    if self.scalars.contains(&original) || !self.results.insert(original) {
                        return Err(error(at, "Result binding needs a fresh name"));
                    }
                } else {
                    self.scalar(name, at)?;
                }
            }
            Stmt::Return { value: Some(e), .. } => {
                if let Some(p) = self.result {
                    *e = self.returning(e.clone(), p, out)?
                } else if let E::Block(body) = &mut e.kind {
                    // A tail match in a non-Result function becomes a
                    // return of the selected arm. Its local Result bindings
                    // need lowering just like an ordinary block statement.
                    self.block(body, false)?;
                }
            }
            Stmt::If { then, els, .. } => {
                self.block(then, false)?;
                if let Some(s) = els {
                    let mut b = block(vec![*s.clone()], at);
                    self.block(&mut b, false)?;
                    **s = Stmt::BlockStmt(b)
                }
            }
            Stmt::Expr(Expr {
                kind: E::Block(body),
                ..
            }) => self.block(body, false)?,
            Stmt::Loop { body, .. }
            | Stmt::While { body, .. }
            | Stmt::Defer { body, .. }
            | Stmt::BlockStmt(body) => self.block(body, false)?,
            Stmt::For { pattern, body, .. } => {
                if let Pattern::Ident(n) = pattern {
                    self.scalar(n, at)?;
                }
                self.block(body, false)?;
            }
            Stmt::Let { name, .. } => self.scalar(name, at)?,
            _ => {}
        }
        out.push(s);
        Ok(())
    }
}
