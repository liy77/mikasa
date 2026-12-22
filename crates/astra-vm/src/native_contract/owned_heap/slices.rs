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
    alternative: Option<(String, usize, String)>,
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
    fn operation(&self, op: Op, args: Vec<Expr>, at: Span) -> Expr {
        let apply = |loan: &str, mut args: Vec<Expr>| {
            args.insert(0, unary(UnOp::Deref, ident(loan, at)));
            operation(op, args, at)
        };
        if let Some((flag, _, loan)) = &self.alternative {
            choice(
                ident(flag, at),
                apply(&self.loan, args.clone()),
                apply(loan, args),
                at,
            )
        } else {
            apply(&self.loan, args)
        }
    }
    // These plain shared reads keep both potential origins live at every use,
    // even when only one branch inspects the actual data.
    fn keep_live(&self, at: Span) -> Vec<Stmt> {
        let len = |loan: &str| {
            Stmt::Expr(operation(
                Op::Len,
                vec![unary(UnOp::Deref, ident(loan, at))],
                at,
            ))
        };
        let mut stmts = vec![len(&self.loan)];
        if let Some((_, _, loan)) = &self.alternative {
            stmts.push(len(loan));
        }
        stmts
    }
    fn len(&self, at: Span) -> Expr {
        bin(BinOp::Sub, ident(&self.end, at), ident(&self.start, at))
    }
}

fn choice(cond: Expr, then: Expr, els: Expr, at: Span) -> Expr {
    Expr::new(
        ExprKind::If {
            cond: Box::new(cond),
            then: Box::new(then),
            els: Some(Box::new(els)),
        },
        at,
    )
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
        if reserved(&name) || self.lookup(&name).is_some() {
            return Err(error(at, "slice requires a fresh local name"));
        }
        if matches!(value.kind, ExprKind::Call { .. }) {
            let view = self.projection_view(value, out)?;
            return self.finish_view(name, view, at, out);
        }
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
            alternative: None,
        };
        out.push(binding(view.loan.clone(), false, unary(UnOp::Ref, *base)));
        out.push(binding(view.start.clone(), false, *start));
        out.push(binding(view.end.clone(), false, *end));
        self.finish_view(name, view, at, out)
    }

    fn finish_view(
        &mut self,
        name: String,
        view: View,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<()> {
        let (lo, hi) = (ident(&view.start, at), ident(&view.end, at));
        let invalid = bin(
            BinOp::Or,
            bin(
                BinOp::Or,
                bin(BinOp::Lt, lo.clone(), int(0, at)),
                bin(BinOp::Lt, hi.clone(), lo),
            ),
            bin(BinOp::Gt, hi, view.operation(Op::Len, vec![], at)),
        );
        // A failed range and a failed element access share the existing
        // checked bounds trap on each backend. Empty valid windows do no read.
        out.push(Stmt::If {
            cond: invalid,
            let_pattern: None,
            then: Block {
                stmts: vec![Stmt::Expr(view.operation(Op::Get, vec![int(-1, at)], at))],
                tail: None,
                span: at,
            },
            els: None,
            span: at,
        });
        if view.alternative.is_some() {
            out.extend(view.keep_live(at));
        }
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
                let frozen_at = self.frozen.len();
                self.frozen.push(view.owner);
                if let Some((_, other, _)) = &view.alternative {
                    self.available(*other, at)?;
                    self.frozen.push(*other);
                }
                self.expr(index)?;
                self.frozen.truncate(frozen_at);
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
                let read = view.operation(Op::Get, vec![absolute], at);
                let mut stmts = vec![binding(
                    tmp,
                    false,
                    std::mem::replace(index.as_mut(), unit(at)),
                )];
                if view.alternative.is_some() {
                    stmts.extend(view.keep_live(at));
                }
                Ok(Some(block(stmts, Some(read), at)))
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
                if let Some((_, other, _)) = &view.alternative {
                    self.available(*other, at)?;
                }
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
                Ok(Some(block(view.keep_live(at), Some(result), at)))
            }
            _ => Ok(None),
        }
    }
}

impl Lower<'_> {
    pub(super) fn slice_declaration(&self, stmt: &Stmt) -> bool {
        if is_declaration(stmt) {
            return true;
        }
        let Stmt::Let {
            value:
                Some(Expr {
                    kind: ExprKind::Call { callee, .. },
                    ..
                }),
            ..
        } = stmt
        else {
            return false;
        };
        matches!(&callee.kind, ExprKind::Ident(name) if self.boundaries.get(name).is_some_and(|b| b.projection.is_some()))
    }

    fn projection_view(&mut self, value: Expr, out: &mut Vec<Stmt>) -> Check<View> {
        use crate::lifetimes::Endpoint;
        let at = value.span;
        let ExprKind::Call {
            callee,
            args,
            turbofish: None,
        } = value.kind
        else {
            return Err(error(at, "slice lifetimes are inferred"));
        };
        let ExprKind::Ident(name) = callee.kind else {
            unreachable!()
        };
        let boundary = &self.boundaries[&name];
        let projection = boundary.projection.expect("validated projection signature");
        if args.len() != boundary.params.len() {
            return Err(error(
                at,
                format!(
                    "`{name}` expects {} arguments, got {}",
                    boundary.params.len(),
                    args.len()
                ),
            ));
        }

        // Materialize all actuals, including unused/repeated endpoints, once
        // in call order. At the vector position acquire the ordinary loan;
        // never evaluate a later argument against an unprotected owner.
        let mut slots = Vec::with_capacity(args.len());
        let mut owners = [None, None];
        let frozen_at = self.frozen.len();
        for (i, mut arg) in args.into_iter().enumerate() {
            let slot = self.temporary();
            let which = if i == projection.first.source {
                Some(0)
            } else if projection
                .alternative
                .is_some_and(|(_, alt)| i == alt.source)
            {
                Some(1)
            } else {
                None
            };
            if let Some(which) = which {
                if self.named_owner(&arg).is_some() {
                    arg = unary(UnOp::Ref, arg);
                }
                let ExprKind::Unary {
                    op: UnOp::Ref,
                    expr: base,
                } = &arg.kind
                else {
                    return Err(error(arg.span, "pass a shared borrow of a local vector"));
                };
                let id = self.named_owner(base).ok_or_else(|| {
                    error(arg.span, "slice projection requires a local vector owner")
                })?;
                self.available(id, arg.span)?;
                if !matches!(boundary.params[i], Parameter::Shared(k) if self.owners[id].kind == k)
                {
                    return Err(error(
                        arg.span,
                        "slice element type does not match the parameter",
                    ));
                }
                self.frozen.push(id);
                owners[which] = Some(id);
                out.push(binding(slot.clone(), false, arg));
            } else {
                self.expr(&mut arg)?;
                out.push(Stmt::Let {
                    name: slot.clone(),
                    mutable: false,
                    ty: Some(
                        if projection.alternative.is_some_and(|(flag, _)| i == flag) {
                            Type::Bool
                        } else {
                            Type::Int
                        },
                    ),
                    span: arg.span,
                    value: Some(arg),
                });
            }
            slots.push(slot);
        }
        self.frozen.truncate(frozen_at);
        let bound = |b| match b {
            Endpoint::Literal(n) => int(n, at),
            Endpoint::Argument(i) => ident(&slots[i], at),
        };
        let view = View {
            owner: owners[0].expect("validated shared input"),
            loan: slots[projection.first.source].clone(),
            start: self.temporary(),
            end: self.temporary(),
            alternative: projection.alternative.map(|(flag, alt)| {
                (
                    slots[flag].clone(),
                    owners[1].expect("validated alternate input"),
                    slots[alt.source].clone(),
                )
            }),
        };
        let select = |first, alternative: fn(crate::lifetimes::RangeProjection) -> Endpoint| {
            let first = bound(first);
            match projection.alternative {
                Some((flag, alt)) => {
                    choice(ident(&slots[flag], at), first, bound(alternative(alt)), at)
                }
                None => first,
            }
        };
        out.push(binding(
            view.start.clone(),
            false,
            select(projection.first.start, |alt| alt.start),
        ));
        out.push(binding(
            view.end.clone(),
            false,
            select(projection.first.end, |alt| alt.end),
        ));
        Ok(view)
    }
}
