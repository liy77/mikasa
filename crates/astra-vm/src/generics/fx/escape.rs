//! Defunctionalize escaping closures into checked, by-value environments.
//! Each signature gets a record, constructors and one dispatcher. The tag
//! selects generated code, never a user-supplied address or a global handle.
use super::*;
use mikasa_syntax::{expr::BinOp, program::Field};

struct Variant {
    target: Lifted,
    constructor: String,
    slots: Vec<usize>,
    at: Span,
}
pub(super) struct Family {
    name: String,
    dispatch: String,
    types: Vec<Type>, // [input, output] or [success, error, environment]
    slots: Vec<Type>,
    variants: Vec<Variant>,
    at: Span,
}
fn literal(v: i64, at: Span) -> Expr {
    Expr::new(E::Literal(Literal::Int(v)), at)
}
fn member(field: &str, at: Span) -> Expr {
    Expr::new(
        E::Member {
            base: Box::new(var("@saved", at)),
            field: field.into(),
            optional: false,
        },
        at,
    )
}
impl Family {
    fn ty(&self) -> Type {
        Type::Named(self.name.clone(), vec![])
    }
    fn plan(&self, name: &str) -> Option<Plan> {
        let [ok, err, env] = self.types.as_slice() else {
            return None;
        };
        Some(Plan {
            ok: ok.clone(),
            err: err.clone(),
            env: env.clone(),
            function: Lifted {
                name: self.dispatch.clone(),
                captures: vec![Capture {
                    name: name.into(),
                    ty: self.ty(),
                }],
            },
        })
    }
    fn emit(self, items: &mut Vec<Item>) -> Check<()> {
        let at = self.at;
        if self.variants.is_empty() {
            return Err(error(at, "missing constructor for escaping Fx value"));
        }
        let fields = std::iter::once(Field {
            name: "tag".into(),
            ty: Some(Type::Int),
            span: at,
        })
        .chain(self.slots.iter().enumerate().map(|(i, t)| Field {
            name: format!("slot{i}"),
            ty: Some(t.clone()),
            span: at,
        }))
        .collect();
        items.push(Item::Struct {
            name: self.name.clone(),
            generics: None,
            fields,
            span: at,
        });
        let mut cases = vec![];
        for (tag, v) in self.variants.iter().enumerate() {
            let at = v.at;
            let mut fields = vec![("tag".to_owned(), literal(tag as i64, at))];
            for (slot, ty) in self.slots.iter().enumerate() {
                let value = if let Some(i) = v.slots.iter().position(|n| *n == slot) {
                    var(&format!("@value{i}"), at)
                } else {
                    match ty{
                    Type::Int=>literal(0,at),
                    Type::Bool=>Expr::new(E::Literal(Literal::Bool(false)),at),
                    _=>return Err(error(at,"all escaping closures of this signature must capture the same record and text types")),
                }
                };
                fields.push((format!("slot{slot}"), value));
            }
            let record = Expr::new(
                E::StructLit {
                    name: self.name.clone(),
                    fields,
                    spread: None,
                },
                at,
            );
            let params = v
                .target
                .captures
                .iter()
                .enumerate()
                .map(|(i, c)| Param {
                    name: format!("@value{i}"),
                    ty: Some(c.ty.clone()),
                    span: at,
                })
                .collect();
            items.push(Item::Function {
                name: v.constructor.clone(),
                params,
                return_type: Some(self.ty()),
                body: Block {
                    stmts: vec![Stmt::Return {
                        value: Some(record),
                        span: at,
                    }],
                    tail: None,
                    span: at,
                },
                is_unsafe: false,
                span: at,
            });
            let args = std::iter::once(var("@input", at))
                .chain(v.slots.iter().map(|i| member(&format!("slot{i}"), at)))
                .collect();
            let result = Expr::new(
                E::Call {
                    callee: Box::new(var(&v.target.name, at)),
                    args,
                    turbofish: None,
                },
                at,
            );
            let ret = Stmt::Return {
                value: Some(result),
                span: at,
            };
            if tag + 1 == self.variants.len() {
                cases.push(ret)
            } else {
                let cond = Expr::new(
                    E::Binary {
                        op: BinOp::Eq,
                        lhs: Box::new(member("tag", at)),
                        rhs: Box::new(literal(tag as i64, at)),
                    },
                    at,
                );
                cases.push(Stmt::If {
                    cond,
                    let_pattern: None,
                    then: Block {
                        stmts: vec![ret],
                        tail: None,
                        span: at,
                    },
                    els: None,
                    span: at,
                });
            }
        }
        let (input, output) = match self.types.as_slice() {
            [a, b] => (a, b.clone()),
            [a, e, r] => (r, outcome(a, e, at)?),
            _ => unreachable!(),
        };
        let params = vec![
            Param {
                name: "@input".into(),
                ty: Some(input.clone()),
                span: at,
            },
            Param {
                name: "@saved".into(),
                ty: Some(self.ty()),
                span: at,
            },
        ];
        items.push(Item::Function {
            name: self.dispatch,
            params,
            return_type: Some(output),
            body: Block {
                stmts: cases,
                tail: None,
                span: at,
            },
            is_unsafe: false,
            span: at,
        });
        Ok(())
    }
}

impl Pass {
    fn family(&mut self, ts: Vec<Type>, at: Span) -> usize {
        if let Some(i) = self.families.iter().position(|f| f.types == ts) {
            return i;
        }
        let i = self.families.len();
        self.families.push(Family {
            name: format!("@FxEnv{i}"),
            dispatch: format!("@FxDispatch{i}"),
            types: ts,
            slots: vec![],
            variants: vec![],
            at,
        });
        i
    }
    pub(super) fn normalize(&mut self, ty: &mut Type, at: Span) -> Check<()> {
        if let Type::Named(name, _) = ty {
            let raw = name.replace(' ', "");
            for (prefix, count) in [("FxPlan", 3), ("FxFn", 2)] {
                if let Some(args) = raw.strip_prefix(prefix).filter(|s| s.starts_with('<')) {
                    let i = self.family(types(Some(args), count, at)?, at);
                    *ty = self.families[i].ty();
                    break;
                }
            }
        }
        Ok(())
    }
    pub(super) fn family_of(&self, ty: &Type) -> Option<usize> {
        self.families.iter().position(|f| f.ty() == *ty)
    }
    pub(super) fn local(&self, scope: &mut Scope, name: &str, ty: Type) {
        if let Some(i) = self.family_of(&ty) {
            if let Some(p) = self.families[i].plan(name) {
                scope.plans.insert(name.into(), p);
            }
        }
        scope.locals.insert(name.to_owned(), ty);
    }
    fn freeze(&mut self, i: usize, target: Lifted, at: Span) -> Check<Expr> {
        let constructor = self.fresh();
        let family = &mut self.families[i];
        if family.variants.len() >= 128 {
            return Err(error(at, "too many escaping closure variants"));
        }
        let mut slots = vec![];
        for c in &target.captures {
            if c.ty == family.ty() {
                return Err(error(at, "recursive Fx environment"));
            }
            let index = family
                .slots
                .iter()
                .enumerate()
                .find(|(i, t)| **t == c.ty && !slots.contains(i))
                .map(|(i, _)| i)
                .unwrap_or_else(|| {
                    family.slots.push(c.ty.clone());
                    family.slots.len() - 1
                });
            slots.push(index);
        }
        let value = invoke(
            &Lifted {
                name: constructor.clone(),
                captures: target.captures.clone(),
            },
            vec![],
            at,
        );
        self.signatures.insert(constructor.clone(), family.ty());
        family.variants.push(Variant {
            target,
            constructor,
            slots,
            at,
        });
        Ok(value)
    }
    // A fixpoint reuses the lifted function with exactly the same captured
    // arguments. No environment stores a by-value copy of itself.
    pub(super) fn recursive(
        &mut self,
        scope: &Scope,
        args: &[Expr],
        raw: Option<&str>,
        at: Span,
    ) -> Check<Expr> {
        check_args(args, 1, at)?;
        let ts = types(raw, 2, at)?;
        let mut lambda = args[0].clone();
        let E::Closure { params, .. } = &mut lambda.kind else {
            return Err(error(at, "recursive expects |again, value| ..."));
        };
        if params.len() != 2 || params[0] == params[1] {
            return Err(error(at, "recursive needs two distinct parameters"));
        }
        let again = params.remove(0);
        let mut inner = scope.clone();
        inner.locals.remove(&again);
        inner.plans.remove(&again);
        inner.closures.remove(&again);
        let target = self.lift(&inner, &lambda, &ts[..1], ts[1].clone())?;
        fn link(e: &mut Expr, recur: &str, target: &Lifted) -> Check<()> {
            if let E::Call {
                callee,
                args,
                turbofish: None,
            } = &mut e.kind
            {
                if matches!(&callee.kind,E::Member{base,field,optional:false} if ident(base)==Some(recur)&&field=="call")
                {
                    check_args(args, 1, e.span)?;
                    link(&mut args[0], recur, target)?;
                    *e = invoke(target, std::mem::take(args), e.span);
                    return Ok(());
                }
            }
            if ident(e) == Some(recur) {
                return Err(error(
                    e.span,
                    "use the recursion parameter only as again.call(value)",
                ));
            }
            walk_expr_mut(e, &mut |v| link(v, recur, target))
        }
        let Some(Item::Function { body, .. }) = self.helpers.last_mut() else {
            return Err(error(at, "missing recursive closure body"));
        };
        for s in &mut body.stmts {
            walk_stmt_mut(s, &mut |v| link(v, &again, &target))?;
        }
        let id = self.family(ts, at);
        self.freeze(id, target, at)
    }
    pub(super) fn closure(
        &mut self,
        scope: &Scope,
        args: &[Expr],
        raw: Option<&str>,
        at: Span,
    ) -> Check<Expr> {
        check_args(args, 1, at)?;
        let ts = types(raw, 2, at)?;
        let target = self.lift(scope, &args[0], &ts[..1], ts[1].clone())?;
        let i = self.family(ts, at);
        self.freeze(i, target, at)
    }
    pub(super) fn call(
        &mut self,
        scope: &Scope,
        base: &Expr,
        args: &mut [Expr],
        at: Span,
    ) -> Check<Option<Expr>> {
        let Some(ty) = self.infer(base, scope) else {
            return Ok(None);
        };
        let Some(i) = self.family_of(&ty) else {
            return Ok(None);
        };
        if self.families[i].types.len() != 2 {
            return Err(error(at, "call requires FxFn"));
        }
        check_args(args, 1, at)?;
        let mut base = base.clone();
        self.rewrite(&mut base, scope)?;
        self.rewrite(&mut args[0], scope)?;
        Ok(Some(Expr::new(
            E::Call {
                callee: Box::new(var(&self.families[i].dispatch, at)),
                args: vec![args[0].clone(), base],
                turbofish: None,
            },
            at,
        )))
    }
    pub(super) fn escape(
        &mut self,
        scope: &Scope,
        value: &mut Expr,
        out: &mut Vec<Stmt>,
    ) -> Check<()> {
        let Some(i) = scope.returning else {
            return self.rewrite(value, scope);
        };
        if self.infer(value, scope).as_ref() == Some(&self.families[i].ty())
            && ident(value).is_some()
        {
            return Ok(());
        }
        if let Some(p) = self.plan(scope, value, out)? {
            if self.families[i].types != [p.ok, p.err, p.env] {
                return Err(error(value.span, "returned FxPlan type mismatch"));
            }
            *value = self.freeze(i, p.function, value.span)?;
            return Ok(());
        }
        self.rewrite(value, scope)
    }
    pub(super) fn finish(&mut self, program: &mut Program) -> Check<()> {
        for f in self.families.drain(..) {
            f.emit(&mut program.items)?
        }
        Ok(())
    }
}
