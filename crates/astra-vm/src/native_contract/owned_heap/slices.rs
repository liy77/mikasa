//! A read-only slice is an ordinary checked loan plus two scalar slots. No
//! storage is copied or owned by the view. Compiler-private slot names keep
//! unhandled source uses (including escape and writes) from exposing a handle.
use super::*;

#[derive(Clone)]
pub(super) struct View {
    owner: usize,
    loan: String,
    start: String,
    end: String,
}

pub(super) fn is_declaration(stmt: &Stmt) -> bool {
    matches!(stmt, Stmt::Let { value: Some(Expr { kind: ExprKind::Unary {expr, op: UnOp::Ref | UnOp::RefMut}, ..}), ..}
        if matches!(&expr.kind, ExprKind::Index {index, ..} if matches!(index.kind, ExprKind::Range {..})))
}

fn int(value: i64, at: Span) -> Expr {
    Expr::new(ExprKind::Literal(Literal::Int(value)), at)
}

fn bin(op: BinOp, lhs: Expr, rhs: Expr) -> Expr {
    let at = lhs.span;
    Expr::new(
        ExprKind::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        },
        at,
    )
}

impl View {
    fn handle(&self, at: Span) -> Expr {
        unary(UnOp::Deref, ident(&self.loan, at))
    }
    fn len(&self, at: Span) -> Expr {
        bin(BinOp::Sub, ident(&self.end, at), ident(&self.start, at))
    }
}

impl Lower<'_> {
    fn view(&self, e: &Expr) -> Option<&View> {
        let ExprKind::Ident(name) = &e.kind else {
            return None;
        };
        let Binding::Slice(id) = self.lookup(name)? else {
            return None;
        };
        self.slices.get(id)
    }

    pub(super) fn declare_slice(&mut self, stmt: Stmt, out: &mut Vec<Stmt>) -> Check<()> {
        let Stmt::Let {
            name,
            mutable: false,
            ty: None,
            value: Some(value),
            span: at,
        } = stmt
        else {
            return Err(error(
                stmt.span(),
                "use an immutable inferred slice binding",
            ));
        };
        let ExprKind::Unary {
            op: UnOp::Ref,
            expr,
        } = value.kind
        else {
            return Err(error(at, "mutable slices are not supported"));
        };
        let ExprKind::Index { base, index } = expr.kind else {
            unreachable!()
        };
        let ExprKind::Range {
            mut start,
            mut end,
            inclusive: false,
        } = index.kind
        else {
            return Err(error(at, "use a half-open slice range"));
        };
        if reserved(&name) || self.lookup(&name).is_some() {
            return Err(error(at, "slice requires a fresh local name"));
        }
        let owner = self
            .named_owner(&base)
            .ok_or_else(|| error(at, "slice requires a local Vec<int> or Vec<bool> owner"))?;
        if !self.owners[owner].kind.reference_kind() {
            return Err(error(at, "slice requires a scalar vector"));
        }
        self.available(owner, at)?;
        self.frozen.push(owner);
        self.expr(&mut start)?;
        self.expr(&mut end)?;
        self.frozen.pop();
        let view = View {
            owner,
            loan: self.temporary(),
            start: self.temporary(),
            end: self.temporary(),
        };
        out.push(binding(view.loan.clone(), false, unary(UnOp::Ref, *base)));
        out.push(binding(view.start.clone(), false, *start));
        out.push(binding(view.end.clone(), false, *end));
        let (lo, hi) = (ident(&view.start, at), ident(&view.end, at));
        let invalid = bin(
            BinOp::Or,
            bin(
                BinOp::Or,
                bin(BinOp::Lt, lo.clone(), int(0, at)),
                bin(BinOp::Lt, hi.clone(), lo),
            ),
            bin(BinOp::Gt, hi, operation(Op::Len, vec![view.handle(at)], at)),
        );
        // A failed range and a failed element access share the existing
        // checked bounds trap on each backend. Empty valid windows do no read.
        out.push(Stmt::If {
            cond: invalid,
            let_pattern: None,
            then: Block {
                stmts: vec![Stmt::Expr(operation(
                    Op::Get,
                    vec![view.handle(at), int(-1, at)],
                    at,
                ))],
                tail: None,
                span: at,
            },
            els: None,
            span: at,
        });
        self.bind(name, Binding::Slice(self.slices.len()));
        self.slices.push(view);
        Ok(())
    }

    pub(super) fn slice_read(&mut self, e: &mut Expr) -> Check<Option<Expr>> {
        if self.slices.is_empty() {
            return Ok(None);
        }
        let at = e.span;
        if self.view(e).is_some() {
            return Err(error(at, "a slice cannot escape or be rebound"));
        }
        match &mut e.kind {
            ExprKind::Assign { target, .. } if matches!(&target.kind, ExprKind::Index{base,..} if self.view(base).is_some()) => {
                Err(error(at, "cannot write through a read-only slice"))
            }
            ExprKind::Index { base, index } if self.view(base).is_some() => {
                let view = self.view(base).unwrap().clone();
                self.available(view.owner, at)?;
                self.frozen.push(view.owner);
                self.expr(index)?;
                self.frozen.pop();
                let tmp = self.temporary();
                let i = ident(&tmp, at);
                let ok = bin(
                    BinOp::And,
                    bin(BinOp::Ge, i.clone(), int(0, at)),
                    bin(BinOp::Lt, i.clone(), view.len(at)),
                );
                let absolute = Expr::new(
                    ExprKind::If {
                        cond: Box::new(ok),
                        then: Box::new(bin(BinOp::Add, ident(&view.start, at), i)),
                        els: Some(Box::new(int(-1, at))),
                    },
                    at,
                );
                let read = operation(Op::Get, vec![view.handle(at), absolute], at);
                Ok(Some(block(
                    vec![binding(
                        tmp,
                        false,
                        std::mem::replace(index.as_mut(), unit(at)),
                    )],
                    Some(read),
                    at,
                )))
            }
            ExprKind::Call {
                callee,
                args,
                turbofish: None,
            } => {
                let ExprKind::Member {
                    base,
                    field,
                    optional: false,
                } = &callee.kind
                else {
                    return Ok(None);
                };
                let Some(view) = self.view(base) else {
                    return Ok(None);
                };
                self.available(view.owner, at)?;
                let result = match (field.as_str(), args.is_empty()) {
                    ("len", true) => view.len(at),
                    ("is_empty", true) => bin(BinOp::Eq, view.len(at), int(0, at)),
                    _ => {
                        return Err(error(
                            at,
                            "read-only slices support len(), is_empty(), and indexing",
                        ))
                    }
                };
                // Preserve the loan's last use even for a metadata-only read.
                Ok(Some(block(
                    vec![Stmt::Expr(operation(Op::Len, vec![view.handle(at)], at))],
                    Some(result),
                    at,
                )))
            }
            _ => Ok(None),
        }
    }
}

impl Lower<'_> {
    fn projection_call(&self, stmt: &Stmt) -> Option<(&Boundary, (i64, i64))> {
        let Stmt::Let { value: Some(e), .. } = stmt else {
            return None;
        };
        let ExprKind::Call { callee, .. } = &e.kind else {
            return None;
        };
        let ExprKind::Ident(name) = &callee.kind else {
            return None;
        };
        let boundary = self.boundaries.get(name)?;
        Some((boundary, boundary.projection?))
    }

    pub(super) fn slice_declaration(&self, stmt: &Stmt) -> bool {
        is_declaration(stmt) || self.projection_call(stmt).is_some()
    }

    pub(super) fn inline_projection(&self, mut stmt: Stmt) -> Check<Stmt> {
        let Some((boundary, (lo, hi))) = self.projection_call(&stmt) else {
            return Ok(stmt);
        };
        let at = stmt.span();
        let Stmt::Let { value: Some(e), .. } = &mut stmt else {
            unreachable!()
        };
        let ExprKind::Call {
            args,
            turbofish: None,
            ..
        } = &mut e.kind
        else {
            return Err(error(at, "slice lifetimes are inferred"));
        };
        let [arg] = args.as_slice() else {
            return Err(error(
                at,
                "slice projection needs a single shared vector argument",
            ));
        };
        let ExprKind::Unary {
            op: UnOp::Ref,
            expr: base,
        } = &arg.kind
        else {
            return Err(error(at, "pass a shared borrow of a local vector"));
        };
        let owner = self
            .named_owner(base)
            .ok_or_else(|| error(at, "slice projection requires a local vector owner"))?;
        if !matches!(boundary.params.as_slice(),[Parameter::Shared(k)] if self.owners[owner].kind == *k)
        {
            return Err(error(at, "slice element type does not match the parameter"));
        }
        let index = Box::new(Expr::new(
            ExprKind::Range {
                start: Box::new(int(lo, at)),
                end: Box::new(int(hi, at)),
                inclusive: false,
            },
            at,
        ));
        *e = unary(
            UnOp::Ref,
            Expr::new(
                ExprKind::Index {
                    base: base.clone(),
                    index,
                },
                at,
            ),
        );
        Ok(stmt)
    }
}
