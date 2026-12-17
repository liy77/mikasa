//! Result's checked source ABI is a private owned pair [discriminant, payload].
//! Keep the full i64 lane; no sentinels, truncation, or host-side error flag.
//! Lower `?` to a normal Return *before* either ownership pass inserts drops.
use super::{
    error, AssignOp, BinOp, Block, Check, Expr, ExprKind as E, Item, Literal, Pattern, Program,
    Span, Stmt, Type, UnOp,
};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Pair {
    ok_bool: bool,
    err_bool: bool,
}
fn pair(t: Option<&Type>, span: Span) -> Check<Option<Pair>> {
    let Some(Type::Named(n, _)) = t else {
        return Ok(None);
    };
    let n = n.replace(' ', "");
    let Some(args) = n.strip_prefix("Result<").and_then(|s| s.strip_suffix('>')) else {
        return Ok(None);
    };
    let fail = || error(span, "checked Result requires Result<int|bool, int|bool>");
    let (a, b) = args.split_once(',').ok_or_else(fail)?;
    let lane = |s| match s {
        "i64" | "int" => Ok(false),
        "bool" => Ok(true),
        _ => Err(fail()),
    };
    Ok(Some(Pair {
        ok_bool: lane(a)?,
        err_bool: lane(b)?,
    }))
}
fn vec_ty() -> Type {
    Type::Vec(Box::new(Type::Int))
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
    Expr::new(
        E::Index {
            base: Box::new(ident(s, at)),
            index: Box::new(int(i, at)),
        },
        at,
    )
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
fn payload(s: &str, b: bool, at: Span) -> Expr {
    let v = index(s, 1, at);
    if b {
        truth(v, at)
    } else {
        v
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

pub(super) fn lower(p: &mut Program) -> Check<bool> {
    let mut sigs = HashMap::new();
    for item in &p.items {
        if let Item::Function {
            name,
            return_type,
            span,
            ..
        } = item
        {
            if let Some(pair) = pair(return_type.as_ref(), *span)? {
                if name == "main" || sigs.insert(name.clone(), pair).is_some() {
                    return Err(error(
                        *span,
                        "duplicate Result function or Result-returning main",
                    ));
                }
            }
        }
    }
    if sigs.is_empty() {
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
    for item in &mut p.items {
        if let Item::Function {
            name,
            return_type,
            body,
            params,
            ..
        } = item
        {
            let result = sigs.get(name).copied();
            if result.is_some() {
                *name = hidden(name);
                *return_type = Some(vec_ty())
            }
            let mut l = Lower {
                sigs: &sigs,
                result,
                next: 0,
                scalars: params.iter().map(|p| p.name.clone()).collect(),
                results: HashSet::new(),
                locals: vec![],
            };
            l.block(body, true)?;
        }
    }
    Ok(true)
}
struct Lower<'a> {
    sigs: &'a HashMap<String, Pair>,
    result: Option<Pair>,
    next: usize,
    locals: Vec<HashMap<String, (String, Pair)>>,
    scalars: HashSet<String>,
    results: HashSet<String>,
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
                    *e = Expr::new(
                        E::Array(vec![index(s, 0, e.span), index(s, 1, e.span)]),
                        e.span,
                    );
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
                out.push(bind(&slot, vec_ty(), e, at));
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
        let b = if err { p.err_bool } else { p.ok_bool };
        let n = self.temp();
        let mut arg = args.pop().unwrap();
        self.try_binding(&mut arg, out)?;
        out.push(bind(&n, if b { Type::Bool } else { Type::Int }, arg, at));
        let v = if b {
            Expr::new(
                E::If {
                    cond: Box::new(ident(&n, at)),
                    then: Box::new(int(1, at)),
                    els: Some(Box::new(int(0, at))),
                },
                at,
            )
        } else {
            ident(&n, at)
        };
        let slot = self.temp();
        out.push(bind(
            &slot,
            vec_ty(),
            Expr::new(E::Array(vec![int(i64::from(err), at), v]), at),
            at,
        ));
        Ok(ident(&slot, at))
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
        if self.result.is_none_or(|r| r.err_bool != p.err_bool) {
            return Err(error(
                at,
                "? requires an enclosing Result with the same error type",
            ));
        }
        let n = self.temp();
        out.push(bind(&n, vec_ty(), *expr.clone(), at));
        out.push(Stmt::If {
            cond: truth(index(&n, 0, at), at),
            let_pattern: None,
            then: block(vec![ret(ident(&n, at), at)], at),
            els: None,
            span: at,
        });
        *e = payload(&n, p.ok_bool, at);
        Ok(())
    }
    fn block(&mut self, b: &mut Block, function: bool) -> Check<()> {
        self.locals.push(HashMap::new());
        let mut out = vec![];
        for s in std::mem::take(&mut b.stmts) {
            self.stmt(s, &mut out)?
        }
        if let Some(tail) = b.tail.take() {
            if function && (self.result.is_some() || matches!(tail.kind, E::Match { .. })) {
                self.stmt(ret(*tail, b.span), &mut out)?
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
                    out.push(bind(&n, vec_ty(), *scrutinee.clone(), at));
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
                        let b = if i == 1 { p.err_bool } else { p.ok_bool };
                        match &elems[0] {
                            Pattern::Wildcard => {}
                            Pattern::Ident(v) => body.push(bind(
                                v,
                                if b { Type::Bool } else { Type::Int },
                                payload(&n, b, at),
                                at,
                            )),
                            _ => return Err(error(at, "expected payload binding")),
                        };
                        body.push(if returns {
                            ret(a.body.clone(), at)
                        } else {
                            Stmt::Expr(a.body.clone())
                        });
                        let mut branch = block(body, at);
                        self.block(&mut branch, false)?;
                        branches[i] = Some(branch);
                    }
                    let [Some(ok), Some(err)] = branches else {
                        return Err(error(at, "non-exhaustive Result match"));
                    };
                    out.push(Stmt::If {
                        cond: truth(index(&n, 0, at), at),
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
                self.try_binding(e, out)?;
                let decl = pair(ty.as_ref(), at)?;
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
                    *ty = Some(vec_ty());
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
                    *ty = Some(vec_ty())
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
