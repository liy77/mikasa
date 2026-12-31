//! Statements, patterns and branches of the value lowering.
use super::*;

/// Where the value at the end of a block goes.
#[derive(Clone)]
pub(super) enum Dest {
    Drop,
    Return,
    Slot(Expr, Ty),
}

/// What is done to the local copy of a part of a value.
type Change<'a> = dyn FnMut(&mut Lower, Expr, &mut Vec<Stmt>) -> Check<()> + 'a;

/// The tests and bindings of one pattern.
#[derive(Default)]
struct Test {
    tests: Vec<Expr>,
    binds: Vec<(String, Expr, Ty)>,
}

pub(super) fn as_block(e: Expr) -> Block {
    let at = e.span;
    match e.kind {
        E::Block(b) => b,
        _ => Block {
            stmts: vec![],
            tail: Some(Box::new(e)),
            span: at,
        },
    }
}

fn stmt_block(s: Stmt) -> Block {
    let at = s.span();
    match s {
        Stmt::BlockStmt(b) => b,
        other => block(vec![other], at),
    }
}

fn closing(s: &Stmt) -> bool {
    matches!(
        s,
        Stmt::If { els: Some(_), .. }
            | Stmt::BlockStmt(_)
            | Stmt::Expr(Expr {
                kind: E::Match { .. },
                ..
            })
    )
}

fn compound(op: AssignOp) -> Option<BinOp> {
    Some(match op {
        AssignOp::Plain => return None,
        AssignOp::Add => BinOp::Add,
        AssignOp::Sub => BinOp::Sub,
        AssignOp::Mul => BinOp::Mul,
        AssignOp::Div => BinOp::Div,
        AssignOp::Rem => BinOp::Rem,
        AssignOp::BitAnd => BinOp::BitAnd,
        AssignOp::BitOr => BinOp::BitOr,
        AssignOp::BitXor => BinOp::BitXor,
        AssignOp::Shl => BinOp::Shl,
        AssignOp::Shr => BinOp::Shr,
    })
}

impl Lower {
    pub(super) fn scoped(&mut self, b: Block) -> Check<Block> {
        self.scoped_into(b, &Dest::Drop)
    }

    pub(super) fn scoped_into(&mut self, b: Block, dest: &Dest) -> Check<Block> {
        let at = b.span;
        let mut out = vec![];
        self.scopes.push(HashMap::new());
        let done = self.block_into(b, dest, &mut out);
        self.scopes.pop();
        done?;
        Ok(block(out, at))
    }

    pub(super) fn peek_block(&mut self, b: &Block, want: Option<&Ty>) -> Ty {
        let saved = (
            self.scopes.clone(),
            self.taken.clone(),
            self.result.clone(),
            self.next,
        );
        self.scopes.push(HashMap::new());
        let mut scratch = vec![];
        let mut stmts = b.stmts.iter().peekable();
        let mut ty = Ty::Unit;
        while let Some(s) = stmts.next() {
            if b.tail.is_none() && stmts.peek().is_none() && closing(s) {
                ty = self.peek_stmt(s, want);
                break;
            }
            if self.inlined > 0 && matches!(s, Stmt::Return { .. }) {
                if self.seen.is_some() {
                    let _ = self.stmt(s.clone(), &mut scratch);
                }
                break;
            }
            if self.stmt(s.clone(), &mut scratch).is_err() {
                ty = Ty::Opaque;
                break;
            }
        }
        if let (Some(t), Ty::Unit) = (&b.tail, &ty) {
            ty = self.peek(t, want);
        }
        (self.scopes, self.taken, self.result, self.next) = saved;
        ty
    }

    fn peek_stmt(&mut self, s: &Stmt, want: Option<&Ty>) -> Ty {
        match s {
            Stmt::BlockStmt(b) => self.peek_block(b, want),
            Stmt::Expr(e) => self.peek(e, want),
            Stmt::If {
                cond,
                let_pattern,
                then,
                els: Some(els),
                ..
            } => {
                self.scopes.push(HashMap::new());
                if let Some(p) = let_pattern {
                    let mut scratch = vec![];
                    if let Ok((v, ty)) = self.expr(cond, None, &mut scratch) {
                        let ty = ty.settle();
                        let v = self.hold(v, &ty, &mut scratch);
                        let mut test = Test::default();
                        if self.pattern(p, &v, &ty, &mut test, cond.span).is_ok() {
                            self.bindings(test.binds, cond.span, &mut scratch);
                        }
                    }
                }
                let a = self.peek_block(then, want);
                self.scopes.pop();
                if a != Ty::Unit && !a.open() {
                    return a;
                }
                let b = self.peek_stmt(els, want);
                if a == Ty::Unit {
                    b
                } else {
                    a.fill(&b)
                }
            }
            _ => Ty::Unit,
        }
    }

    pub(super) fn peek_arm(&mut self, e: &Expr, want: Option<&Ty>) -> Ty {
        match &e.kind {
            E::Block(b) => self.peek_block(b, want),
            _ => self.peek(e, want),
        }
    }

    pub(super) fn block_into(&mut self, b: Block, dest: &Dest, out: &mut Vec<Stmt>) -> Check<()> {
        let count = b.stmts.len();
        let valued = !matches!(dest, Dest::Drop);
        for (i, s) in b.stmts.into_iter().enumerate() {
            if valued && b.tail.is_none() && i + 1 == count && closing(&s) {
                match s {
                    Stmt::Expr(e) => self.deliver(e, dest, out)?,
                    Stmt::BlockStmt(inner) => {
                        out.push(Stmt::BlockStmt(self.scoped_into(inner, dest)?))
                    }
                    other => self.branch_into(other, dest, out)?,
                }
            } else {
                self.stmt(s, out)?;
            }
        }
        if let Some(t) = b.tail {
            self.deliver(*t, dest, out)?;
        }
        Ok(())
    }

    pub(super) fn deliver(&mut self, e: Expr, dest: &Dest, out: &mut Vec<Stmt>) -> Check<()> {
        let at = e.span;
        match dest {
            Dest::Drop => self.statement(e, out),
            Dest::Slot(slot, ty) => match e.kind {
                E::Block(b) => {
                    out.push(Stmt::BlockStmt(self.scoped_into(b, dest)?));
                    Ok(())
                }
                E::Match { scrutinee, arms } => self.match_into(&scrutinee, &arms, dest, at, out),
                E::If {
                    cond,
                    then,
                    els: Some(els),
                } => {
                    let c = self.test(&cond, out)?;
                    let a = self.scoped_into(as_block(*then), dest)?;
                    let b = self.scoped_into(as_block(*els), dest)?;
                    out.push(branch(c, a, Some(b), at));
                    Ok(())
                }
                E::Ternary { cond, then, els } => {
                    let c = self.test(&cond, out)?;
                    let a = self.scoped_into(as_block(*then), dest)?;
                    let b = self.scoped_into(as_block(*els), dest)?;
                    out.push(branch(c, a, Some(b), at));
                    Ok(())
                }
                _ => {
                    let (v, t) = self.expr(&e, Some(ty), out)?;
                    if t == Ty::Unit && *ty != Ty::Unit {
                        if matches!(v.kind, E::Call { .. }) {
                            out.push(Stmt::Expr(v));
                        }
                        return Ok(());
                    }
                    self.teach(&e, ty);
                    let v = self.fit(v, &t, ty)?;
                    self.store(slot.clone(), v, ty, out);
                    Ok(())
                }
            },
            Dest::Return => match e.kind {
                E::Block(b) => {
                    out.push(Stmt::BlockStmt(self.scoped_into(b, dest)?));
                    Ok(())
                }
                E::Match { scrutinee, arms } => self.match_into(&scrutinee, &arms, dest, at, out),
                E::If {
                    cond,
                    then,
                    els: Some(els),
                } => {
                    let c = self.test(&cond, out)?;
                    let a = self.scoped_into(as_block(*then), dest)?;
                    let b = self.scoped_into(as_block(*els), dest)?;
                    out.push(branch(c, a, Some(b), at));
                    Ok(())
                }
                _ => self.give(e, at, out),
            },
        }
    }

    fn give(&mut self, e: Expr, at: Span, out: &mut Vec<Stmt>) -> Check<()> {
        if self.inlined > 0 {
            return Err(error(at, "`return` inside an inlined closure"));
        }
        if self.result == Ty::Open {
            // `return work()` in a function without a declared result.
            let (v, t) = self.expr(&e, None, out)?;
            if t == Ty::Unit {
                if matches!(v.kind, E::Call { .. }) {
                    out.push(Stmt::Expr(v));
                }
                out.push(Stmt::Return {
                    value: None,
                    span: at,
                });
                return Ok(());
            }
            let key = format!("{}#", self.current);
            self.learned.teach(&key, &t);
            self.result = t;
            let want = self.result.settle();
            let v = self.own(v, &want);
            out.push(ret(v));
            return Ok(());
        }
        if self.result == Ty::Unit {
            self.statement(e, out)?;
            out.push(Stmt::Return {
                value: None,
                span: at,
            });
            return Ok(());
        }
        let want = self.result.clone();
        self.teach(&e, &want);
        let (v, t) = self.expr(&e, Some(&want), out)?;
        if want.open() {
            self.result = want.fill(&t);
            let key = format!("{}#", self.current);
            let now = self.result.clone();
            self.learned.teach(&key, &now);
        }
        let want = self.result.settle();
        let v = self.fit(v, &t, &want)?;
        let v = self.own(v, &want);
        out.push(ret(v));
        Ok(())
    }

    /// Assign a whole value to a local.
    pub(super) fn store(&mut self, target: Expr, v: Expr, ty: &Ty, out: &mut Vec<Stmt>) {
        let at = v.span;
        match ty {
            Ty::Vec(item) => {
                if bare(&target) == bare(&v) {
                    return;
                }
                let v = self.hold(v, ty, out);
                let name = if **item == Ty::Bool {
                    "__mk_bools_refill"
                } else {
                    "__mk_refill"
                };
                out.push(Stmt::Expr(self.lib(
                    name,
                    vec![borrow(target, true), borrow(v, false)],
                    at,
                )));
            }
            t if t.composite() => {
                let reads =
                    bare(&target).is_some_and(|n| ast_walk::any(&v, &|x| bare(x) == Some(n)));
                let v = if reads {
                    self.temp(v, ty, false, out)
                } else {
                    v
                };
                out.push(assign(target, v, at));
            }
            _ => out.push(assign(target, v, at)),
        }
    }

    fn branch_into(&mut self, s: Stmt, dest: &Dest, out: &mut Vec<Stmt>) -> Check<()> {
        let Stmt::If {
            cond,
            let_pattern,
            then,
            els,
            span,
        } = s
        else {
            return self.stmt(s, out);
        };
        let (test, body) = match let_pattern {
            Some(p) => {
                let (v, ty) = self.subject(&cond, out)?;
                let mut t = Test::default();
                self.pattern(&p, &v, &ty, &mut t, span)?;
                let mut body = vec![];
                self.scopes.push(HashMap::new());
                self.bindings(t.binds, span, &mut body);
                let done = self.block_into(then, dest, &mut body);
                self.scopes.pop();
                done?;
                (all_of(t.tests, span), block(body, span))
            }
            None => (self.test(&cond, out)?, self.scoped_into(then, dest)?),
        };
        let other = match els {
            Some(els) => Some(self.scoped_into(stmt_block(*els), dest)?),
            None => None,
        };
        out.push(branch(test, body, other, span));
        Ok(())
    }

    /// A value to match against, held in a local.
    fn subject(&mut self, e: &Expr, out: &mut Vec<Stmt>) -> Check<Val> {
        let (v, ty) = self.expr(e, None, out)?;
        if ty.opaque() {
            return Err(error(e.span, "cannot tell the type of this value"));
        }
        let ty = ty.settle();
        let v = if matches!(ty, Ty::Vec(_)) {
            self.hold(v, &ty, out)
        } else {
            self.pin(v, &ty, out)
        };
        Ok((v, ty))
    }

    fn stmt(&mut self, s: Stmt, out: &mut Vec<Stmt>) -> Check<()> {
        match s {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                span,
            } => {
                let Some(value) = value else {
                    return Err(error(span, "a binding needs a value"));
                };
                if matches!(
                    value.kind,
                    E::Unary {
                        op: UnOp::Ref | UnOp::RefMut,
                        ..
                    }
                ) {
                    return Err(error(span, "local loans keep their own rules"));
                }
                let existing = if mutable || ty.is_some() {
                    None
                } else {
                    self.local(&name).cloned()
                };
                if let Some(local) = existing {
                    return self.assign_local(local, &name, value, span, out);
                }
                if let E::Closure { params, body } = &value.kind {
                    let local = Local {
                        name: String::new(),
                        ty: Ty::Opaque,
                        mutable: false,
                        hint: String::new(),
                        closure: Some((params.clone(), (**body).clone())),
                    };
                    self.scopes.last_mut().unwrap().insert(name, local);
                    return Ok(());
                }
                let declared = ty.as_ref().map(|t| self.ty(t)).filter(|t| *t != Ty::Open);
                if declared.as_ref().is_some_and(Ty::opaque) {
                    return Err(error(span, "this type keeps its own rules"));
                }
                let key = format!("{}@{}:{}:{name}", self.current, span.start, span.end);
                let hint = match &declared {
                    Some(t) => Some(t.clone()),
                    None => self.learned.types.get(&key).cloned(),
                };
                let (v, t) = match (&value.kind, &declared) {
                    (E::Try { expr }, _) => self.attempt(expr, true, value.span, out)?,
                    (_, Some(d)) => (self.expect(&value, d, out)?, d.clone()),
                    _ => self.expr(&value, hint.as_ref(), out)?,
                };
                let open = t.open();
                let t = self.fix(t, &key);
                let v = self.own(v, &t);
                let annotation = if t.opaque() {
                    ty
                } else {
                    Some(self.lane_type(&t))
                };
                let mutable = mutable || matches!(t, Ty::Vec(_));
                let bound = self.bind_local(
                    &name,
                    &t,
                    mutable,
                    if open || hint.is_some() && declared.is_none() {
                        key
                    } else {
                        String::new()
                    },
                );
                out.push(bind(&bound, annotation, v, mutable, span));
                Ok(())
            }
            Stmt::Return { value, span } if self.inlined > 0 => {
                let Some(dest) = self.exit.clone() else {
                    return Err(error(span, "`return` inside an inlined closure"));
                };
                if let Some(seen) = self.seen.take() {
                    let found = match &value {
                        Some(v) => self.peek_arm(v, None),
                        None => Ty::Unit,
                    };
                    self.seen = Some(if found == Ty::Unit || found.opaque() {
                        seen
                    } else {
                        seen.fill(&found)
                    });
                    return Ok(());
                }
                if self.loops > 0 {
                    return Err(error(span, "`return` inside a loop of an inlined closure"));
                }
                if let Some(v) = value {
                    self.deliver(v, &dest, out)?;
                }
                out.push(Stmt::Break { span });
                Ok(())
            }
            Stmt::Return { value, span } => match value {
                Some(v) => self.deliver(v, &Dest::Return, out),
                None => {
                    if self.inlined > 0 {
                        return Err(error(span, "`return` inside an inlined closure"));
                    }
                    if self.result != Ty::Unit && self.result != Ty::Open {
                        return Err(error(span, "this function returns a value"));
                    }
                    out.push(Stmt::Return { value: None, span });
                    Ok(())
                }
            },
            Stmt::Break { .. } | Stmt::Continue { .. } => {
                if self.inlined > 0 && self.loops == 0 {
                    return Err(error(s.span(), "jump inside an inlined closure"));
                }
                out.push(s);
                Ok(())
            }
            Stmt::IncDec { target, inc, span } => {
                let op = if inc { AssignOp::Add } else { AssignOp::Sub };
                self.statement(
                    Expr::new(
                        E::Assign {
                            target: Box::new(target),
                            op,
                            value: Box::new(int(1, span)),
                        },
                        span,
                    ),
                    out,
                )
            }
            s @ Stmt::If { .. } => self.branch_into(s, &Dest::Drop, out),
            Stmt::While {
                cond,
                let_pattern,
                body,
                span,
            } => {
                let mut head = vec![];
                self.loops += 1;
                let (test, inner) = match let_pattern {
                    Some(p) => {
                        let (v, ty) = self.subject(&cond, &mut head)?;
                        let mut t = Test::default();
                        self.pattern(&p, &v, &ty, &mut t, span)?;
                        let mut inner = vec![];
                        self.scopes.push(HashMap::new());
                        self.bindings(t.binds, span, &mut inner);
                        let done = self.block_into(body, &Dest::Drop, &mut inner);
                        self.scopes.pop();
                        done?;
                        (all_of(t.tests, span), block(inner, span))
                    }
                    None => (self.test(&cond, &mut head)?, self.scoped(body)?),
                };
                self.loops -= 1;
                if head.is_empty() {
                    out.push(Stmt::While {
                        cond: test,
                        let_pattern: None,
                        body: inner,
                        span,
                    });
                } else {
                    out.push(super::super::order::retested_loop(head, test, inner, span));
                }
                Ok(())
            }
            Stmt::Loop { body, span } => {
                self.loops += 1;
                let body = self.scoped(body)?;
                self.loops -= 1;
                out.push(Stmt::Loop { body, span });
                Ok(())
            }
            Stmt::For {
                pattern,
                iter,
                body,
                span,
            } => {
                let counter = self.fresh();
                let mut inner = vec![];
                let range = if let E::Range {
                    start,
                    end,
                    inclusive,
                } = &iter.kind
                {
                    let mut ends = self
                        .operands(&[(start, Some(Ty::Int)), (end, Some(Ty::Int))], out)?
                        .into_iter();
                    let (a, _) = ends.next().unwrap();
                    let (b, _) = ends.next().unwrap();
                    let b = self.pin(b, &Ty::Int, out);
                    self.scopes.push(HashMap::new());
                    if let Pattern::Ident(n) = &pattern {
                        self.scopes.last_mut().unwrap().insert(
                            n.clone(),
                            Local {
                                name: counter.clone(),
                                ty: Ty::Int,
                                mutable: false,
                                hint: String::new(),
                                closure: None,
                            },
                        );
                    } else if pattern != Pattern::Wildcard {
                        self.scopes.pop();
                        return Err(error(span, "unsupported loop pattern"));
                    }
                    E::Range {
                        start: Box::new(a),
                        end: Box::new(b),
                        inclusive: *inclusive,
                    }
                } else {
                    let (v, ty) = self.expr(&iter, None, out)?;
                    let Ty::Vec(item) = ty.settle() else {
                        return Err(error(span, "`for` needs a vector or a range"));
                    };
                    let ty = Ty::vec((*item).clone());
                    let v = self.own(v, &ty);
                    let v = self.temp(v, &ty, true, out);
                    self.scopes.push(HashMap::new());
                    let mut t = Test::default();
                    let element = self.element(&v, &item, ident(&counter, span), false, &mut inner);
                    let element = if item.composite() {
                        self.hold(element, &item, &mut inner)
                    } else {
                        element
                    };
                    let tested = self.pattern(&pattern, &element, &item, &mut t, span);
                    if let Err(e) = tested {
                        self.scopes.pop();
                        return Err(e);
                    }
                    self.bindings(t.binds, span, &mut inner);
                    E::Range {
                        start: Box::new(int(0, span)),
                        end: Box::new(self.count(v, &item)),
                        inclusive: false,
                    }
                };
                self.loops += 1;
                let done = self.block_into(body, &Dest::Drop, &mut inner);
                self.loops -= 1;
                self.scopes.pop();
                done?;
                out.push(Stmt::For {
                    pattern: Pattern::Ident(counter),
                    iter: Expr::new(range, span),
                    body: block(inner, span),
                    span,
                });
                Ok(())
            }
            Stmt::Guard {
                cond,
                let_pattern,
                els,
                span,
            } => {
                match let_pattern {
                    Some(p) => {
                        let (v, ty) = self.subject(&cond, out)?;
                        let mut t = Test::default();
                        self.pattern(&p, &v, &ty, &mut t, span)?;
                        let els = self.scoped(els)?;
                        out.push(Stmt::Guard {
                            cond: all_of(t.tests, span),
                            let_pattern: None,
                            els,
                            span,
                        });
                        self.bindings(t.binds, span, out);
                    }
                    None => {
                        let c = self.test(&cond, out)?;
                        let els = self.scoped(els)?;
                        out.push(Stmt::Guard {
                            cond: c,
                            let_pattern: None,
                            els,
                            span,
                        });
                    }
                }
                Ok(())
            }
            Stmt::Defer { body, span } => {
                out.push(Stmt::Defer {
                    body: self.scoped(body)?,
                    span,
                });
                Ok(())
            }
            Stmt::BlockStmt(b) => {
                out.push(Stmt::BlockStmt(self.scoped(b)?));
                Ok(())
            }
            Stmt::Expr(e) => self.statement(e, out),
            other => Err(error(other.span(), "unsupported statement")),
        }
    }

    fn assign_local(
        &mut self,
        local: Local,
        name: &str,
        value: Expr,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<()> {
        if !local.mutable {
            return Err(error(at, format!("cannot assign to immutable `{name}`")));
        }
        let (v, t) = if local.hint.is_empty() {
            (self.expect(&value, &local.ty, out)?, local.ty.clone())
        } else {
            let (v, t) = self.expr(&value, None, out)?;
            self.learned.teach(&local.hint, &t);
            if t.fill(&local.ty) != local.ty && !self.last {
                return Ok(());
            }
            (self.fit(v, &t, &local.ty)?, local.ty.clone())
        };
        self.store(ident(&local.name, at), v, &t, out);
        Ok(())
    }

    pub(super) fn statement(&mut self, e: Expr, out: &mut Vec<Stmt>) -> Check<()> {
        let at = e.span;
        match e.kind {
            E::Assign { target, op, value } => {
                let value = match compound(op) {
                    Some(o) => bin(o, (*target).clone(), *value),
                    None => *value,
                };
                self.place(&target, value, at, out)
            }
            E::Match { scrutinee, arms } => {
                self.match_into(&scrutinee, &arms, &Dest::Drop, at, out)
            }
            E::Block(b) => {
                out.push(Stmt::BlockStmt(self.scoped(b)?));
                Ok(())
            }
            E::If { cond, then, els } => {
                let c = self.test(&cond, out)?;
                let a = self.scoped(as_block(*then))?;
                let b = match els {
                    Some(els) => Some(self.scoped(as_block(*els))?),
                    None => None,
                };
                out.push(branch(c, a, b, at));
                Ok(())
            }
            _ => {
                let (v, ty) = self.expr(&e, None, out)?;
                match (&v.kind, &ty) {
                    (E::Ident(_) | E::Literal(_) | E::Member { .. }, _) => {}
                    (E::Call { .. }, Ty::Unit | Ty::Opaque) => out.push(Stmt::Expr(v)),
                    (_, Ty::Opaque) => out.push(Stmt::Expr(v)),
                    _ => {
                        let ty = ty.settle();
                        self.temp(v, &ty, false, out);
                    }
                }
                Ok(())
            }
        }
    }

    fn place(&mut self, target: &Expr, value: Expr, at: Span, out: &mut Vec<Stmt>) -> Check<()> {
        match &target.kind {
            E::Ident(n) => {
                let local = self
                    .local(n)
                    .cloned()
                    .ok_or_else(|| error(at, format!("unknown variable `{n}`")))?;
                self.assign_local(local, n, value, at, out)
            }
            E::Unary {
                op: UnOp::Deref,
                expr,
            } => self.place(expr, value, at, out),
            E::Tuple(targets) => {
                let (v, ty) = self.subject(&value, out)?;
                self.destructure(targets, v, &ty, at, out)
            }
            E::Member { .. } => {
                let mut root = target;
                while let E::Member { base, .. } = &root.kind {
                    root = base;
                }
                let local = bare(root)
                    .and_then(|n| self.local(n))
                    .cloned()
                    .ok_or_else(|| error(at, "cannot assign to this field"))?;
                if !local.mutable {
                    return Err(error(at, "cannot assign to a field of an immutable value"));
                }
                let (slot, ty) = self.expr(target, None, out)?;
                let mut v = self.expect(&value, &ty, out)?;
                if matches!(ty, Ty::Vec(_)) {
                    let E::Call { mut args, .. } = slot.kind else {
                        return Err(error(at, "cannot assign to this field"));
                    };
                    let kept = self.keep(v, &ty);
                    out.push(assign(args.remove(0), kept, at));
                } else if ty.composite() {
                    v = self.temp(v, &ty, false, out);
                    self.store_fields(slot, v, &ty, out);
                } else {
                    out.push(assign(slot, v, at));
                }
                Ok(())
            }
            E::Index { base, index: i } if bare(base).is_none() => {
                let mut done = None;
                self.through(base, at, out, &mut |me, local, out| {
                    let inner = index(local, (**i).clone(), at);
                    me.place(&inner, value.clone(), at, out)?;
                    done = Some(());
                    Ok(())
                })?;
                done.ok_or_else(|| error(at, "cannot assign to this element"))
            }
            E::Index { base, index: i } => {
                let local = bare(base)
                    .and_then(|n| self.local(n))
                    .cloned()
                    .ok_or_else(|| error(at, "cannot assign to this element"))?;
                let Ty::Vec(item) = &local.ty else {
                    return Err(error(at, "cannot assign to this element"));
                };
                if !local.mutable {
                    return Err(error(at, "cannot change a shared vector"));
                }
                let v = ident(&local.name, at);
                let mut values = self
                    .operands(&[(i, Some(Ty::Int)), (&value, Some((**item).clone()))], out)?
                    .into_iter();
                let (i, _) = values.next().unwrap();
                let (x, t) = values.next().unwrap();
                let x = self.fit(x, &t, item)?;
                match &**item {
                    Ty::Int | Ty::Bool => out.push(assign(index(v, i, at), x, at)),
                    item => {
                        let x = self.pin(x, item, out);
                        let start = self.start(&v, item, i, true, out);
                        let mut lanes = vec![];
                        self.encode(item, x, &mut lanes);
                        for (k, lane) in lanes.into_iter().enumerate() {
                            let slot = if k == 0 {
                                start.clone()
                            } else {
                                bin(BinOp::Add, start.clone(), int(k as i64, at))
                            };
                            out.push(assign(index(v.clone(), slot, at), lane, at));
                        }
                    }
                }
                Ok(())
            }
            _ => Err(error(at, "unsupported assignment")),
        }
    }

    /// Call a mutating method on a record that is no mutable local. A
    /// record kept inside a mutable local is put back afterwards.
    pub(super) fn through_record(
        &mut self,
        base: &Expr,
        (v, ty): Val,
        at: Span,
        out: &mut Vec<Stmt>,
        change: &mut Change,
    ) -> Check<()> {
        let local = self.temp(v, &ty, true, out);
        change(self, local.clone(), out)?;
        let mut root = base;
        while let E::Member { base, .. } | E::Index { base, .. } = &root.kind {
            root = base;
        }
        if !bare(root)
            .and_then(|n| self.local(n))
            .is_some_and(|l| l.mutable)
        {
            return Ok(());
        }
        match &base.kind {
            E::Member { .. } => {
                let (slot, _) = self.expr(base, None, out)?;
                self.store_fields(slot, local, &ty, out);
            }
            E::Index { .. } => {
                let name = bare(&local).unwrap_or_default().to_owned();
                self.scopes.last_mut().unwrap().insert(
                    name.clone(),
                    Local {
                        name,
                        ty,
                        mutable: true,
                        hint: String::new(),
                        closure: None,
                    },
                );
                self.place(base, local, at, out)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Change a vector kept inside another value: work on a copy in a
    /// local and put it back.
    pub(super) fn through(
        &mut self,
        base: &Expr,
        at: Span,
        out: &mut Vec<Stmt>,
        change: &mut Change,
    ) -> Check<()> {
        let (v, ty) = self.expr(base, None, out)?;
        if !matches!(ty, Ty::Vec(_)) {
            return Err(error(at, "cannot change this value"));
        }
        let name = self.fresh();
        self.taken.insert(name.clone());
        self.scopes.last_mut().unwrap().insert(
            name.clone(),
            Local {
                name: name.clone(),
                ty: ty.clone(),
                mutable: true,
                hint: String::new(),
                closure: None,
            },
        );
        let declared = self.declare(&ty);
        out.push(bind(&name, Some(declared), v, true, at));
        change(self, ident(&name, at), out)?;
        self.place(base, ident(&name, at), at, out)
    }

    fn store_fields(&mut self, target: Expr, v: Expr, ty: &Ty, out: &mut Vec<Stmt>) {
        let at = v.span;
        if ty.composite() {
            for (f, t) in self.fields(ty) {
                self.store_fields(
                    field(target.clone(), &f, at),
                    field(v.clone(), &f, at),
                    &t,
                    out,
                );
            }
        } else {
            out.push(assign(target, v, at));
        }
    }

    fn destructure(
        &mut self,
        targets: &[Expr],
        v: Expr,
        ty: &Ty,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<()> {
        let Ty::Tup(ts) = ty else {
            return Err(error(at, "destructuring needs a tuple"));
        };
        if ts.len() != targets.len() {
            return Err(error(at, "wrong number of names for this tuple"));
        }
        for (i, (target, t)) in targets.iter().zip(ts).enumerate() {
            let part = self.get(v.clone(), &format!("_{i}"), t);
            let mut target = target;
            while let E::Unary { expr, .. } = &target.kind {
                target = expr;
            }
            match &target.kind {
                E::Ident(n) if n == "_" => {}
                E::Ident(n) => {
                    if let Some(local) = self.local(n).cloned() {
                        if !local.mutable {
                            return Err(error(at, format!("cannot assign to immutable `{n}`")));
                        }
                        let part = self.fit(part, t, &local.ty)?;
                        self.store(ident(&local.name, at), part, t, out);
                    } else {
                        let bound = self.bind_local(n, t, true, String::new());
                        let declared = self.lane_type(t);
                        out.push(bind(&bound, Some(declared), part, true, at));
                    }
                }
                E::Tuple(inner) => self.destructure(inner, part, t, at, out)?,
                _ => return Err(error(at, "unsupported destructuring target")),
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ patterns

    fn bindings(&mut self, binds: Vec<(String, Expr, Ty)>, at: Span, out: &mut Vec<Stmt>) {
        for (n, v, t) in binds {
            let v = self.own(v, &t);
            let vector = matches!(t, Ty::Vec(_));
            let bound = self.bind_local(&n, &t, vector, String::new());
            let declared = self.lane_type(&t);
            out.push(bind(&bound, Some(declared), v, vector, at));
        }
    }

    fn pattern(&mut self, p: &Pattern, v: &Expr, ty: &Ty, t: &mut Test, at: Span) -> Check<()> {
        let mismatch = || error(at, "this pattern does not fit the matched value");
        match p {
            Pattern::Wildcard => {}
            Pattern::Ident(n) if n == "_" => {}
            Pattern::Ident(n) => {
                let nullary = match ty {
                    Ty::Opt(_) => n == "None",
                    Ty::Enum(e) => self.enums[e].iter().any(|(x, a)| x == n && a.is_empty()),
                    _ => false,
                };
                if nullary {
                    let p = Pattern::TupleStruct {
                        name: n.clone(),
                        elems: vec![],
                    };
                    return self.pattern(&p, v, ty, t, at);
                }
                t.binds.push((n.clone(), v.clone(), ty.clone()));
            }
            Pattern::Bind(n, inner) => {
                self.pattern(inner, v, ty, t, at)?;
                t.binds.push((n.clone(), v.clone(), ty.clone()));
            }
            Pattern::Literal(l) => {
                let x = Expr::new(E::Literal(l.clone()), at);
                let fits = matches!(
                    (l, ty),
                    (Literal::Int(_), Ty::Int)
                        | (Literal::Bool(_), Ty::Bool)
                        | (Literal::Float(_), Ty::Float)
                        | (Literal::Str(_), Ty::Str)
                );
                if !fits {
                    return Err(mismatch());
                }
                t.tests.push(bin(BinOp::Eq, v.clone(), x));
            }
            Pattern::Range { first, last } => {
                if *ty != Ty::Int {
                    return Err(mismatch());
                }
                if let Some(a) = first {
                    t.tests.push(bin(BinOp::Ge, v.clone(), int(*a, at)));
                }
                if let Some(b) = last {
                    t.tests.push(bin(BinOp::Le, v.clone(), int(*b, at)));
                }
            }
            Pattern::Or(parts) => {
                let mut any: Option<Expr> = None;
                for part in parts {
                    let mut one = Test::default();
                    self.pattern(part, v, ty, &mut one, at)?;
                    if !one.binds.is_empty() {
                        return Err(error(at, "alternatives cannot bind names"));
                    }
                    let c = all_of(one.tests, at);
                    any = Some(match any {
                        Some(a) => bin(BinOp::Or, a, c),
                        None => c,
                    });
                }
                t.tests.extend(any);
            }
            Pattern::Tuple(parts) => {
                let Ty::Tup(ts) = ty else {
                    return Err(mismatch());
                };
                if ts.len() != parts.len() {
                    return Err(mismatch());
                }
                for (i, (p, inner)) in parts.iter().zip(ts).enumerate() {
                    let part = self.get(v.clone(), &format!("_{i}"), inner);
                    self.pattern(p, &part, inner, t, at)?;
                }
            }
            Pattern::TupleStruct { name, elems } => {
                let (owner, variant) = match name.rsplit_once("::") {
                    Some((o, x)) => (Some(o), x),
                    None => (None, name.as_str()),
                };
                let tag = field(v.clone(), "tag", at);
                let parts: Vec<(String, Ty)> = match (ty, owner, variant) {
                    (Ty::Opt(x), None | Some("Option"), "Some") => {
                        t.tests.push(tag);
                        vec![("v".into(), (**x).clone())]
                    }
                    (Ty::Opt(_), None | Some("Option"), "None") => {
                        t.tests.push(not(tag, at));
                        vec![]
                    }
                    (Ty::Res(x, _), None | Some("Result"), "Ok") => {
                        t.tests.push(tag);
                        vec![("v".into(), (**x).clone())]
                    }
                    (Ty::Res(_, x), None | Some("Result"), "Err") => {
                        t.tests.push(not(tag, at));
                        vec![("e".into(), (**x).clone())]
                    }
                    (Ty::Enum(e), o, x) if o.is_none_or(|o| o == e) => {
                        let variants = &self.enums[e];
                        let i = variants
                            .iter()
                            .position(|(n, _)| n == x)
                            .ok_or_else(mismatch)?;
                        t.tests.push(bin(BinOp::Eq, tag, int(i as i64, at)));
                        variants[i]
                            .1
                            .iter()
                            .enumerate()
                            .map(|(j, t)| (format!("p{i}_{j}"), t.clone()))
                            .collect()
                    }
                    _ => return Err(mismatch()),
                };
                if let (Ty::Enum(e), [one]) = (ty, elems.as_slice()) {
                    if parts.len() > 1 && self.packed.contains(&format!("{e}{variant}Fields")) {
                        // The loader bound all values of the variant at once.
                        match one {
                            Pattern::Wildcard => return Ok(()),
                            Pattern::Ident(n) => {
                                let whole = Ty::Tup(parts.iter().map(|(_, t)| t.clone()).collect());
                                let given = parts
                                    .iter()
                                    .enumerate()
                                    .map(|(j, (f, inner))| {
                                        (format!("_{j}"), self.get(v.clone(), f, inner))
                                    })
                                    .collect();
                                let made = self.build(&whole, given, at);
                                t.binds.push((n.clone(), made, whole));
                                return Ok(());
                            }
                            _ => return Err(mismatch()),
                        }
                    }
                }
                if parts.len() != elems.len() {
                    return Err(mismatch());
                }
                for (p, (f, inner)) in elems.iter().zip(parts) {
                    let part = self.get(v.clone(), &f, &inner);
                    self.pattern(p, &part, &inner, t, at)?;
                }
            }
            Pattern::Fields { .. } => return Err(mismatch()),
        }
        Ok(())
    }

    /// Whether `arms` cover every value of `ty`.
    fn exhaustive(&self, arms: &[MatchArm], ty: &Ty) -> bool {
        fn plain(p: &Pattern) -> bool {
            match p {
                Pattern::Wildcard | Pattern::Ident(_) => true,
                Pattern::Tuple(ps) => ps.iter().all(plain),
                Pattern::Bind(_, p) => plain(p),
                _ => false,
            }
        }
        let mut seen = HashSet::new();
        for arm in arms.iter().filter(|a| a.guard.is_none()) {
            let mut stack = vec![&arm.pattern];
            while let Some(p) = stack.pop() {
                match p {
                    Pattern::Or(ps) => stack.extend(ps),
                    Pattern::Bind(_, p) => stack.push(p),
                    Pattern::Wildcard => return true,
                    Pattern::Tuple(_) if plain(p) => return true,
                    Pattern::Literal(Literal::Bool(b)) => {
                        seen.insert(b.to_string());
                    }
                    Pattern::TupleStruct { name, elems } if elems.iter().all(plain) => {
                        seen.insert(name.rsplit("::").next().unwrap().to_owned());
                    }
                    Pattern::Ident(n) => {
                        let variant = match ty {
                            Ty::Opt(_) => n == "None",
                            Ty::Enum(e) => self.enums[e].iter().any(|(x, _)| x == n),
                            _ => false,
                        };
                        if !variant {
                            return true;
                        }
                        seen.insert(n.clone());
                    }
                    _ => {}
                }
            }
        }
        let has = |n: &str| seen.contains(n);
        match ty {
            Ty::Opt(_) => has("Some") && has("None"),
            Ty::Res(..) => has("Ok") && has("Err"),
            Ty::Bool => has("true") && has("false"),
            Ty::Enum(e) => self.enums[e].iter().all(|(n, _)| has(n)),
            _ => false,
        }
    }

    fn match_into(
        &mut self,
        scrutinee: &Expr,
        arms: &[MatchArm],
        dest: &Dest,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<()> {
        if arms.is_empty() {
            return Err(error(at, "empty match"));
        }
        let (v, ty) = self.subject(scrutinee, out)?;
        let covered = self.exhaustive(arms, &ty);
        let guarded = arms.iter().any(|a| a.guard.is_some());
        let mut lowered = vec![];
        for arm in arms {
            let mut t = Test::default();
            self.pattern(&arm.pattern, &v, &ty, &mut t, arm.span)?;
            let always = t.tests.is_empty();
            let mut body = vec![];
            self.scopes.push(HashMap::new());
            self.bindings(t.binds, arm.span, &mut body);
            let mut before = vec![];
            let done = (|| {
                let guard = match &arm.guard {
                    Some(g) => Some(self.test(g, &mut before)?),
                    None => None,
                };
                let mut inner = vec![];
                self.deliver(arm.body.clone(), dest, &mut inner)?;
                Ok::<_, String>((guard, inner))
            })();
            self.scopes.pop();
            let (guard, inner) = done?;
            let stop = always && guard.is_none();
            lowered.push((
                all_of(t.tests, arm.span),
                always,
                body,
                before,
                guard,
                inner,
            ));
            if stop {
                break;
            }
        }
        let missing = if covered {
            vec![]
        } else {
            vec![self.fail(text("no match arm matched", at))]
        };
        if guarded {
            let done = self.temp(boolean(false, at), &Ty::Bool, true, out);
            for (test, _, mut body, before, guard, mut inner) in lowered {
                inner.push(assign(done.clone(), boolean(true, at), at));
                body.extend(before);
                match guard {
                    Some(g) => body.push(branch(g, block(inner, at), None, at)),
                    None => body.extend(inner),
                }
                out.push(branch(
                    bin(BinOp::And, not(done.clone(), at), test),
                    block(body, at),
                    None,
                    at,
                ));
            }
            if !missing.is_empty() {
                out.push(branch(not(done, at), block(missing, at), None, at));
            }
            return Ok(());
        }
        let mut rest = missing;
        let count = lowered.len();
        for (i, (test, always, mut body, _, _, inner)) in lowered.into_iter().enumerate().rev() {
            body.extend(inner);
            if always || covered && i + 1 == count {
                rest = vec![Stmt::BlockStmt(block(body, at))];
                continue;
            }
            let other = (!rest.is_empty()).then(|| block(rest, at));
            rest = vec![branch(test, block(body, at), other, at)];
        }
        out.extend(rest);
        Ok(())
    }

    pub(super) fn matched(
        &mut self,
        scrutinee: &Expr,
        arms: &[MatchArm],
        want: Option<&Ty>,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let mut ty = want.cloned().unwrap_or(Ty::Open);
        if ty.open() {
            let mut scratch = vec![];
            let (v, subject) = self.subject(scrutinee, &mut scratch)?;
            let mut any = false;
            for arm in arms {
                let mut t = Test::default();
                self.pattern(&arm.pattern, &v, &subject, &mut t, arm.span)?;
                let taken = self.taken.clone();
                self.scopes.push(HashMap::new());
                self.bindings(t.binds, arm.span, &mut scratch);
                let found = self.peek_arm(&arm.body, None);
                self.scopes.pop();
                self.taken = taken;
                if found != Ty::Unit {
                    any = true;
                    ty = ty.fill(&found);
                    if !ty.open() {
                        break;
                    }
                }
            }
            if !any && want.is_none() {
                self.match_into(scrutinee, arms, &Dest::Drop, at, out)?;
                return Ok((boolean(false, at), Ty::Unit));
            }
        }
        let settled = ty.settle();
        let zero = self.zero(&settled, at);
        let slot = self.temp(zero, &settled, true, out);
        self.match_into(scrutinee, arms, &Dest::Slot(slot.clone(), settled), at, out)?;
        Ok((slot, ty))
    }

    pub(super) fn choose(
        &mut self,
        cond: &Expr,
        then: &Expr,
        els: Option<&Expr>,
        want: Option<&Ty>,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let Some(els) = els else {
            let c = self.test(cond, out)?;
            let a = self.scoped(as_block(then.clone()))?;
            out.push(branch(c, a, None, at));
            return Ok((boolean(false, at), Ty::Unit));
        };
        let mut ty = want.cloned().unwrap_or(Ty::Open);
        if ty.open() {
            let a = self.peek_arm(then, None);
            let b = self.peek_arm(els, None);
            ty = match (a, b) {
                (Ty::Unit, b) => b,
                (a, Ty::Unit) => a,
                (a, b) => ty.fill(&a).fill(&b),
            };
        }
        let c = self.test(cond, out)?;
        if ty == Ty::Unit {
            let a = self.scoped(as_block(then.clone()))?;
            let b = self.scoped(as_block(els.clone()))?;
            out.push(branch(c, a, Some(b), at));
            return Ok((boolean(false, at), Ty::Unit));
        }
        let settled = ty.settle();
        let zero = self.zero(&settled, at);
        let slot = self.temp(zero, &settled, true, out);
        let dest = Dest::Slot(slot.clone(), settled);
        let a = self.scoped_into(as_block(then.clone()), &dest)?;
        let b = self.scoped_into(as_block(els.clone()), &dest)?;
        out.push(branch(c, a, Some(b), at));
        Ok((slot, ty))
    }
}
