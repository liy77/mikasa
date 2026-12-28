//! Specialize local Fx plans and lift their closures to checked Mikasa functions.
//! A plan binding is a static call graph. Only its captured values survive lowering.
//! The regular Result, ownership, effect and native checks run on generated code.
mod escape;
use super::{error, type_list, Check};
use crate::native_contract::source_forms::{walk_expr_mut, walk_stmt_mut};
use mikasa_syntax::{
    ast::Span,
    expr::{parse_stmts, type_from_source, Block, Expr, ExprKind as E, Literal, Stmt, Type},
    program::{Item, Param, Program},
};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone)]
struct Capture {
    name: String,
    ty: Type,
}
#[derive(Clone)]
struct Lifted {
    name: String,
    captures: Vec<Capture>,
}
#[derive(Clone)]
struct Plan {
    function: Lifted,
    ok: Type,
    err: Type,
    env: Type,
}
#[derive(Default, Clone)]
struct Scope {
    box_output: Option<Type>,
    boxes: HashMap<String, (usize, Type)>,
    // A reusable closure or loop cannot consume an outer box on every call.
    box_boundary: usize,
    returning: Option<usize>,
    locals: BTreeMap<String, Type>,
    closures: HashMap<String, Expr>,
    plans: HashMap<String, Plan>,
}
#[derive(Default)]
struct Pass {
    factories: HashMap<String, Type>,
    consumed: std::collections::HashSet<usize>,
    families: Vec<escape::Family>,
    helpers: Vec<Item>,
    signatures: HashMap<String, Type>,
    serial: usize,
    depth: usize,
    used_closures: std::collections::HashSet<usize>,
}
fn var(name: &str, span: Span) -> Expr {
    Expr::new(E::Ident(name.to_owned()), span)
}
fn invoke(f: &Lifted, mut args: Vec<Expr>, span: Span) -> Expr {
    args.extend(f.captures.iter().map(|c| var(&c.name, span)));
    Expr::new(
        E::Call {
            callee: Box::new(var(&f.name, span)),
            args,
            turbofish: None,
        },
        span,
    )
}
fn ty_name(t: &Type, at: Span) -> Check<&str> {
    match t {
        Type::Named(name, args) if args.is_empty() => Ok(name),
        Type::Int => Ok("int"),
        Type::Bool => Ok("bool"),
        Type::Str => Ok("str"),
        Type::Vec(inner) if **inner == Type::Int => Ok("Vec<int>"),
        _ => Err(error(at, "unsupported Fx result payload")),
    }
}
fn outcome(ok: &Type, err: &Type, at: Span) -> Check<Type> {
    Ok(Type::Named(
        format!("Result<{},{}>", ty_name(ok, at)?, ty_name(err, at)?),
        vec![],
    ))
}
fn types(raw: Option<&str>, arity: usize, at: Span) -> Check<Vec<Type>> {
    let args = match raw {
        Some(s) => type_list(s, at)?,
        None => vec![],
    };
    if args.len() != arity {
        return Err(error(
            at,
            format!("Fx expects {arity} explicit type argument(s)"),
        ));
    }
    args.into_iter()
        .map(|s| match s {
            "int" | "i64" | "int64" => Ok(Type::Int),
            "bool" => Ok(Type::Bool),
            "string" | "str" | "&str" | "String" => Ok(Type::Str),
            "Vec<int>" | "Vec<i64>" | "Vec<bool>" | "Vec<Vec<int>>" | "Vec<Vec<bool>>" => {
                Ok(type_from_source(s))
            }
            _ if s.starts_with("Result<") && s.ends_with('>') => {
                Ok(Type::Named(s.replace(' ', ""), vec![]))
            }
            _ if s.chars().next().is_some_and(char::is_uppercase)
                && s.chars().all(|c| c.is_alphanumeric() || c == '_') =>
            {
                Ok(Type::Named(s.to_owned(), vec![]))
            }
            _ => Err(error(at, format!("unsupported Fx type {s}"))),
        })
        .collect()
}
fn check_args(args: &[Expr], n: usize, at: Span) -> Check<()> {
    if args.len() != n {
        return Err(error(at, format!("Fx expects {n} argument(s)")));
    }
    Ok(())
}
fn ident(expr: &Expr) -> Option<&str> {
    if let E::Ident(name) = &expr.kind {
        Some(name)
    } else {
        None
    }
}
fn associated(expr: &Expr) -> Option<&str> {
    match &expr.kind {
        E::Path { segments } if segments.len() == 2 && segments[0] == "Fx" => Some(&segments[1]),
        _ => None,
    }
}
fn capture_names(
    e: &mut Expr,
    scope: &Scope,
    params: &[String],
    out: &mut BTreeMap<String, Type>,
) -> Check<()> {
    if let E::Ident(n) = &e.kind {
        if !params.contains(n) {
            if let Some(t) = scope.locals.get(n) {
                out.insert(n.clone(), t.clone());
            }
        }
    }
    walk_expr_mut(e, &mut |x| capture_names(x, scope, params, out))
}
fn collect_captures(fns: &[&Lifted]) -> Vec<Capture> {
    let mut captures = vec![];
    for f in fns {
        for c in &f.captures {
            if !captures.iter().any(|x: &Capture| x.name == c.name) {
                captures.push(c.clone())
            }
        }
    }
    captures
}
impl Pass {
    fn box_type(&mut self, raw: Option<&str>, at: Span) -> Check<Type> {
        let raw = raw.ok_or_else(|| error(at, "FxBox requires an explicit type"))?;
        let params = type_list(raw, at)?;
        let [ty] = params.as_slice() else {
            return Err(error(at, "expected one FxBox type"));
        };
        if ty.starts_with("FxFn<") || ty.starts_with("FxPlan<") {
            let mut payload = Type::Named(ty.to_string(), vec![]);
            self.normalize(&mut payload, at)?;
            return Ok(payload);
        }
        Ok(types(Some(raw), 1, at)?.remove(0))
    }
    fn box_storage(payload: &Type, at: Span) -> Check<Type> {
        // Vectors already own an allocation. Other types share Result's
        // inline record and nested tag layout, with only the Ok variant.
        if matches!(payload, Type::Vec(_)) {
            Ok(payload.clone())
        } else {
            outcome(payload, &Type::Bool, at)
        }
    }
    fn check_box_input(&self, scope: &Scope, arg: &Expr, expected: &Type) -> Check<()> {
        // The dynamic VM does not otherwise check the payload of Ok.
        if let (Type::Vec(inner), E::Array(items)) = (expected, &arg.kind) {
            for item in items {
                self.check_box_input(scope, item, inner)?;
            }
        } else if let Some(found) = self.infer(arg, scope) {
            let comparable = |t: &Type| {
                matches!(t, Type::Int | Type::Bool | Type::Str)
                    || matches!(t,Type::Named(name,_) if !name.contains('<'))
            };
            if comparable(expected) && comparable(&found) && &found != expected {
                return Err(error(arg.span, "FxBox payload type mismatch"));
            }
        }
        Ok(())
    }
    fn box_value(&mut self, scope: &Scope, expr: &mut Expr) -> Check<Type> {
        let at = expr.span;
        let E::Call {
            callee,
            args,
            turbofish,
        } = &mut expr.kind
        else {
            return Err(error(at, "expected a call to Fx::boxed"));
        };
        if associated(callee) != Some("boxed") {
            return Err(error(
                at,
                "return Fx::boxed::<T>(value) from an FxBox factory",
            ));
        }
        check_args(args, 1, at)?;
        let payload = self.box_type(turbofish.as_deref(), at)?;
        self.rewrite(&mut args[0], scope)?;
        self.check_box_input(scope, &args[0], &payload)?;
        if matches!(&payload, Type::Vec(_)) {
            *expr = args.remove(0);
        } else {
            **callee = var("Ok", at);
            *turbofish = None;
        }
        Ok(payload)
    }
    fn fresh(&mut self) -> String {
        self.serial += 1;
        format!("@fx{}", self.serial)
    }
    fn helper(
        &mut self,
        params: Vec<(String, Type)>,
        captures: Vec<Capture>,
        output: Type,
        mut body: Block,
        at: Span,
    ) -> Check<Lifted> {
        if self.helpers.len() >= 512 || captures.len() > 32 {
            return Err(error(
                at,
                "Fx specialization exceeds 512 helpers or 32 captures per plan",
            ));
        }
        if let Some(tail) = body.tail.take() {
            body.stmts.push(Stmt::Return {
                span: tail.span,
                value: Some(*tail),
            })
        }
        let params = params
            .into_iter()
            .chain(captures.iter().map(|c| (c.name.clone(), c.ty.clone())))
            .map(|(name, ty)| Param {
                name,
                ty: Some(ty),
                span: at,
            })
            .collect();
        let name = self.fresh();
        self.signatures.insert(name.clone(), output.clone());
        self.helpers.push(Item::Function {
            name: name.clone(),
            params,
            return_type: Some(output),
            body,
            is_unsafe: false,
            span: at,
        });
        Ok(Lifted { name, captures })
    }
    fn lift(&mut self, scope: &Scope, expr: &Expr, inputs: &[Type], output: Type) -> Check<Lifted> {
        if self.depth >= 24 {
            return Err(error(
                expr.span,
                "recursive or excessively nested Fx closure",
            ));
        }
        let expr = if let Some(cb) = ident(expr).and_then(|n| scope.closures.get(n)) {
            self.used_closures.insert(cb.span.start as usize);
            cb
        } else {
            expr
        };
        let at = expr.span;
        let E::Closure { params, body } = &expr.kind else {
            if let Some(name) = ident(expr) {
                if self.signatures.contains_key(name) {
                    return Ok(Lifted {
                        name: name.to_owned(),
                        captures: vec![],
                    });
                }
            }
            return Err(error(at, "expected a Mikasa closure or named function"));
        };
        if params.len() != inputs.len() {
            return Err(error(
                at,
                format!("expected a closure with {} parameter(s)", inputs.len()),
            ));
        }
        let expr = (**body).clone();
        let mut body = match expr.kind {
            E::Block(block) => block,
            _ => Block {
                stmts: vec![],
                tail: Some(Box::new(expr)),
                span: at,
            },
        };
        let args: Vec<_> = params.iter().cloned().zip(inputs.iter().cloned()).collect();
        let mut inner = scope.clone();
        inner.returning = None;
        inner.box_output = None;
        inner.box_boundary = self.serial;
        for (n, t) in &args {
            inner.boxes.remove(n);
            inner.locals.insert(n.clone(), t.clone());
            inner.plans.remove(n);
            inner.closures.remove(n);
        }
        self.depth += 1;
        self.block(&mut body, &mut inner)?;
        self.depth -= 1;
        // References to earlier plans are converted to calls during lowering.
        // Their scalar snapshots must also travel with the calling closure.
        let mut more = BTreeMap::new();
        for stmt in &mut body.stmts {
            walk_stmt_mut(stmt, &mut |x| capture_names(x, scope, params, &mut more))?;
        }
        if let Some(expr) = &mut body.tail {
            capture_names(expr, scope, params, &mut more)?
        }
        let all = more
            .into_iter()
            .map(|(name, ty)| Capture { name, ty })
            .collect();
        self.helper(args, all, output, body, at)
    }
    // Only fixed compiler templates are parsed. No user text is interpolated.
    fn wrap(
        &mut self,
        shape: (&Type, &Type, &Type),
        source: &str,
        fns: &[&Lifted],
        at: Span,
    ) -> Check<Plan> {
        let (ok, err, env) = shape;
        let function = self.wrapper(env, outcome(ok, err, at)?, source, fns, at)?;
        Ok(Plan {
            function,
            ok: ok.clone(),
            err: err.clone(),
            env: env.clone(),
        })
    }
    fn wrapper(
        &mut self,
        env: &Type,
        output: Type,
        source: &str,
        fns: &[&Lifted],
        at: Span,
    ) -> Check<Lifted> {
        let captures = collect_captures(fns);
        if captures.len() > 32 {
            return Err(error(at, "Fx plan exceeds 32 captures"));
        }
        let mut aliases = fns.iter().map(|f| (*f).clone()).collect::<Vec<_>>();
        for f in &mut aliases {
            for c in &mut f.captures {
                let n = captures.iter().position(|v| v.name == c.name).unwrap();
                c.name = format!("@cap{n}");
            }
        }
        let aliases = aliases.iter().collect::<Vec<_>>();
        let fns = aliases.as_slice();
        let (mut body, errors) = parse_stmts(source);
        if !errors.is_empty() {
            return Err(error(at, format!("invalid Fx template {errors:?}")));
        }
        fn wire(e: &mut Expr, fns: &[&Lifted], at: Span) -> Check<()> {
            e.span = at;
            if let E::Call { callee, args, .. } = &mut e.kind {
                if let Some(i) = ident(callee)
                    .and_then(|s| s.strip_prefix("_fn"))
                    .and_then(|i| i.parse::<usize>().ok())
                {
                    let f = fns
                        .get(i)
                        .ok_or_else(|| error(at, "invalid Fx callback index"))?;
                    **callee = var(&f.name, at);
                    args.extend(f.captures.iter().map(|c| var(&c.name, at)));
                }
            }
            walk_expr_mut(e, &mut |x| wire(x, fns, at))
        }
        body.span = at;
        for s in &mut body.stmts {
            walk_stmt_mut(s, &mut |e| wire(e, fns, at))?;
        }
        if let Some(e) = &mut body.tail {
            wire(e, fns, at)?
        }
        let params = std::iter::once(("_env".into(), env.clone()))
            .chain(
                captures
                    .iter()
                    .enumerate()
                    .map(|(i, c)| (format!("@cap{i}"), c.ty.clone())),
            )
            .collect();
        let mut function = self.helper(params, vec![], output, body, at)?;
        function.captures = captures;
        Ok(function)
    }
    fn plan(&mut self, scope: &Scope, expr: &Expr, before: &mut Vec<Stmt>) -> Check<Option<Plan>> {
        let at = expr.span;
        if let Some(n) = ident(expr) {
            return Ok(scope.plans.get(n).cloned());
        }
        let E::Call {
            callee,
            args,
            turbofish,
        } = &expr.kind
        else {
            return Ok(None);
        };
        let raw = turbofish.as_deref();
        if let Some(name) = associated(callee) {
            if !matches!(name, "succeed" | "fail" | "make" | "access") {
                return Ok(None);
            }
            let ts = types(raw, 3, at)?;
            let (ok, err, env) = (&ts[0], &ts[1], &ts[2]);
            check_args(args, 1, at)?;
            if name == "make" || name == "access" {
                let output = if name == "make" {
                    outcome(ok, err, at)?
                } else {
                    ok.clone()
                };
                let f = self.lift(scope, &args[0], std::slice::from_ref(env), output)?;
                let function = if name == "make" {
                    f
                } else {
                    self.wrap((ok, err, env), "return Ok(_fn0(_env))", &[&f], at)?
                        .function
                };
                return Ok(Some(Plan {
                    function,
                    ok: ok.clone(),
                    err: err.clone(),
                    env: env.clone(),
                }));
            }
            let ty = if name == "succeed" { ok } else { err };
            let id = self.fresh();
            let mut input = args[0].clone();
            self.rewrite(&mut input, scope)?;
            before.push(Stmt::Let {
                name: id.clone(),
                mutable: false,
                ty: Some(ty.clone()),
                value: Some(input),
                span: at,
            });
            let body = Block {
                stmts: vec![],
                span: at,
                tail: Some(Box::new(var(&id, at))),
            };
            let constant = self.helper(
                vec![],
                vec![Capture {
                    name: id,
                    ty: ty.clone(),
                }],
                ty.clone(),
                body,
                at,
            )?;
            let source = if name == "succeed" {
                "return Ok(_fn0())"
            } else {
                "return Err(_fn0())"
            };
            return self
                .wrap((ok, err, env), source, &[&constant], at)
                .map(Some);
        }
        let E::Member {
            base,
            field,
            optional: false,
        } = &callee.kind
        else {
            return Ok(None);
        };
        if !matches!(
            field.as_str(),
            "map"
                | "flat_map"
                | "map_error"
                | "catch_all"
                | "recover"
                | "tap"
                | "provide"
                | "zip_with"
                | "filter_or_fail"
                | "ensuring"
        ) {
            return Ok(None);
        }
        let Some(p) = self.plan(scope, base, before)? else {
            return Ok(None);
        };
        let (a, e, r) = (&p.ok, &p.err, &p.env);
        let f = &p.function;
        let name = field.as_str();
        check_args(
            args,
            if matches!(name, "zip_with" | "filter_or_fail") {
                2
            } else {
                1
            },
            at,
        )?;
        let next = match name {
            "map" | "flat_map" => {
                let b = &types(raw, 1, at)?[0];
                let callback = self.lift(
                    scope,
                    &args[0],
                    std::slice::from_ref(a),
                    if name == "map" {
                        b.clone()
                    } else {
                        outcome(b, e, at)?
                    },
                )?;
                let source = if name == "map" {
                    "return match _fn0(_env) { Ok(_x) => Ok(_fn1(_x)), Err(_e) => Err(_e) }"
                } else {
                    "return match _fn0(_env) { Ok(_x) => _fn1(_x), Err(_e) => Err(_e) }"
                };
                self.wrap((b, e, r), source, &[f, &callback], at)?
            }
            "map_error" | "recover" | "catch_all" => {
                let changed = types(raw, usize::from(name != "catch_all"), at)?;
                let b = changed.first().unwrap_or(e);
                let output = match name {
                    "map_error" => b.clone(),
                    "recover" => outcome(a, b, at)?,
                    _ => a.clone(),
                };
                let callback = self.lift(scope, &args[0], std::slice::from_ref(e), output)?;
                let source = match name {
                    "map_error" => {
                        "return match _fn0(_env) { Ok(_x) => Ok(_x), Err(_e) => Err(_fn1(_e)) }"
                    }
                    "recover" => {
                        "return match _fn0(_env) { Ok(_x) => Ok(_x), Err(_e) => _fn1(_e) }"
                    }
                    _ => "return match _fn0(_env) { Ok(_x) => Ok(_x), Err(_e) => Ok(_fn1(_e)) }",
                };
                self.wrap((a, b, r), source, &[f, &callback], at)?
            }
            "provide" => {
                let next = &types(raw, 1, at)?[0];
                let convert = self.lift(scope, &args[0], std::slice::from_ref(next), r.clone())?;
                self.wrap((a, e, next), "return _fn0(_fn1(_env))", &[f, &convert], at)?
            }
            "zip_with" => {
                let q = self
                    .plan(scope, &args[0], before)?
                    .ok_or_else(|| error(at, "zip_with needs a second Fx plan"))?;
                let ts = types(raw, 2, at)?;
                if q.ok != ts[0] || q.err != *e || q.env != *r {
                    return Err(error(
                        at,
                        "zip_with must agree on input, error and environment types",
                    ));
                }
                let cb = self.lift(scope, &args[1], &[a.clone(), q.ok.clone()], ts[1].clone())?;
                self.wrap(
                    (&ts[1], e, r),
                    "return match _fn0(_env) { Ok(_x) => { return match _fn1(_env) { Ok(_y) => Ok(_fn2(_x,_y)), Err(_e) => Err(_e) } }, Err(_e) => Err(_e) }",
                    &[f, &q.function, &cb],
                    at,
                )?
            }
            "filter_or_fail" => {
                types(raw, 0, at)?;
                let check = self.lift(scope, &args[0], std::slice::from_ref(a), Type::Bool)?;
                let reason = self.lift(scope, &args[1], std::slice::from_ref(a), e.clone())?;
                self.wrap(
                    (a, e, r),
                    "return match _fn0(_env) { Ok(_x) => { if _fn1(_x) { return Ok(_x) } return Err(_fn2(_x)) }, Err(_e) => Err(_e) }",
                    &[f, &check, &reason],
                    at,
                )?
            }
            "tap" | "ensuring" => {
                types(raw, 0, at)?;
                let callback = self.lift(
                    scope,
                    &args[0],
                    std::slice::from_ref(if name == "tap" { a } else { r }),
                    Type::Unit,
                )?;
                let source = if name == "tap" {
                    "return match _fn0(_env) { Ok(_x) => { _fn1(_x); return Ok(_x) }, Err(_e) => Err(_e) }"
                } else {
                    "_res = _fn0(_env); _fn1(_env); return _res"
                };
                self.wrap((a, e, r), source, &[f, &callback], at)?
            }
            _ => unreachable!(),
        };
        Ok(Some(next))
    }
    fn rewrite(&mut self, e: &mut Expr, scope: &Scope) -> Check<()> {
        let at = e.span;
        if let E::Call {
            callee,
            args,
            turbofish,
        } = &mut e.kind
        {
            if let E::Member {
                base,
                field,
                optional: false,
            } = &callee.kind
            {
                if field == "take" {
                    if let Some((id, payload)) = ident(base).and_then(|n| scope.boxes.get(n)) {
                        check_args(args, 0, at)?;
                        if *id <= scope.box_boundary {
                            return Err(error(
                                at,
                                "take the FxBox before entering a loop or closure",
                            ));
                        }
                        if !self.consumed.insert(*id) {
                            return Err(error(at, "FxBox already consumed"));
                        }
                        if matches!(payload, Type::Vec(_)) {
                            *e = (**base).clone();
                            return Ok(());
                        }
                        let receiver = base.clone();
                        // The VM stores an Ok enum, the checked lowering moves
                        // the private owner instead of copying its header.
                        **callee = Expr::new(
                            E::Member {
                                base: receiver,
                                field: "@fx_take".into(),
                                optional: false,
                            },
                            at,
                        );
                        return Ok(());
                    }
                }
                if field == "call" {
                    if let Some(value) = self.call(scope, base, args, at)? {
                        *e = value;
                        return Ok(());
                    }
                }
                let mut before = Vec::new();
                let plan = if matches!(field.as_str(), "run" | "fold") {
                    self.plan(scope, base, &mut before)?
                } else {
                    None
                };
                if let Some(p) = plan {
                    let f = match field.as_str() {
                        "run" => {
                            check_args(args, 1, at)?;
                            types(turbofish.as_deref(), 0, at)?;
                            p.function.clone()
                        }
                        "fold" => {
                            check_args(args, 3, at)?;
                            let b = &types(turbofish.as_deref(), 1, at)?[0];
                            let err = self.lift(
                                scope,
                                &args[1],
                                std::slice::from_ref(&p.err),
                                b.clone(),
                            )?;
                            let ok =
                                self.lift(scope, &args[2], std::slice::from_ref(&p.ok), b.clone())?;
                            let fns = [&p.function, &err, &ok];
                            self.wrapper(&p.env,b.clone(),"return match _fn0(_env) { Ok(_x) => _fn2(_x), Err(_e) => _fn1(_e) }",&fns,at)?
                        }
                        _ => {
                            return Err(error(
                                at,
                                "bind the transformed Fx plan to a local before running it",
                            ))
                        }
                    };
                    self.rewrite(&mut args[0], scope)?;
                    let result = invoke(&f, vec![args[0].clone()], at);
                    *e = if before.is_empty() {
                        result
                    } else {
                        Expr::new(
                            E::Block(Block {
                                stmts: before,
                                tail: Some(Box::new(result)),
                                span: at,
                            }),
                            at,
                        )
                    };
                    return Ok(());
                }
            }
            if let Some(kind @ ("scoped" | "region")) = associated(callee) {
                let region = kind == "region";
                let index = usize::from(region);
                check_args(args, index + 1, at)?;
                let output = types(turbofish.as_deref(), 1, at)?.remove(0);
                let heap = Type::Named("FxHeap".into(), vec![]);
                let body = self.lift(
                    scope,
                    &args[index],
                    std::slice::from_ref(&heap),
                    output.clone(),
                )?;
                let source = if region {
                    "_mark = _env.__fx_checkpoint(); _out = _fn0(_env); _env.__fx_finish(_mark); return _out"
                } else {
                    "_out = _fn0(_env); _env.close(); return _out"
                };
                let wrapper = self.wrapper(&heap, output, source, &[&body], at)?;
                let value = if region {
                    self.rewrite(&mut args[0], scope)?;
                    args[0].clone()
                } else {
                    Expr::new(
                        E::Call {
                            callee: Box::new(Expr::new(
                                E::Path {
                                    segments: vec!["FxHeap".into(), "open".into()],
                                },
                                at,
                            )),
                            args: vec![],
                            turbofish: None,
                        },
                        at,
                    )
                };
                *e = invoke(&wrapper, vec![value], at);
                return Ok(());
            }
            if associated(callee) == Some("boxed") {
                return Err(error(at, "bind Fx::boxed to a fresh immutable local"));
            }
            if associated(callee) == Some("recursive") {
                *e = self.recursive(scope, args, turbofish.as_deref(), at)?;
                return Ok(());
            }
            if associated(callee) == Some("closure") {
                *e = self.closure(scope, args, turbofish.as_deref(), at)?;
                return Ok(());
            }
            if let Some(name @ ("apply" | "combine" | "run")) = associated(callee) {
                let n = if name == "combine" { 2 } else { 1 };
                check_args(args, n + 1, at)?;
                let ts = types(
                    turbofish.as_deref(),
                    if name == "apply" { 2 } else { 3 },
                    at,
                )?;
                let (inputs, output) = if name == "run" {
                    (&ts[2..], outcome(&ts[0], &ts[1], at)?)
                } else {
                    (&ts[..n], ts[n].clone())
                };
                let fun = self.lift(scope, &args[n], inputs, output)?;
                for arg in &mut args[..n] {
                    self.rewrite(arg, scope)?;
                }
                *e = invoke(&fun, args[..n].to_vec(), at);
                return Ok(());
            }
        }
        if let E::Block(body) = &mut e.kind {
            return self.block(body, &mut scope.clone());
        }
        if let Some(n) = ident(e) {
            if scope.boxes.contains_key(n) {
                return Err(error(
                    at,
                    "consume the FxBox with take() before using its value",
                ));
            }
            if scope.plans.contains_key(n) && !scope.locals.contains_key(n) {
                return Err(error(
                    at,
                    "Fx plans must be consumed with run, fold or a combinator",
                ));
            }
        }
        walk_expr_mut(e, &mut |inner| self.rewrite(inner, scope))
    }
    fn infer(&self, expr: &Expr, scope: &Scope) -> Option<Type> {
        match &expr.kind {
            E::Literal(Literal::Int(_)) => Some(Type::Int),
            E::Literal(Literal::Bool(_)) => Some(Type::Bool),
            E::Literal(Literal::Str(_)) => Some(Type::Str),
            E::Ident(n) => scope.locals.get(n).cloned(),
            E::StructLit { name, .. } => Some(Type::Named(name.clone(), vec![])),
            E::Call { callee, .. } => match &callee.kind {
                E::Member { base, field, .. } if field == "@fx_take" => {
                    scope.boxes.get(ident(base)?).map(|(_, t)| t.clone())
                }
                E::Member { base, field, .. }
                    if matches!(field.as_str(), "alloc" | "child")
                        && matches!(self.infer(base,scope),Some(Type::Named(n,_)) if n=="FxHeap"||n=="FxObject") =>
                {
                    Some(Type::Named("FxObject".into(), vec![]))
                }
                E::Path { segments } if segments == &["FxHeap", "open"] => {
                    Some(Type::Named("FxHeap".into(), vec![]))
                }
                _ => self.signatures.get(ident(callee)?).cloned(),
            },
            E::Binary { op, lhs, .. } => {
                use mikasa_syntax::expr::BinOp::*;
                if matches!(op, Eq | Ne | Lt | Le | Gt | Ge | And | Or) {
                    Some(Type::Bool)
                } else {
                    self.infer(lhs, scope)
                }
            }
            _ => expr.ty.clone(),
        }
    }
    fn repeated_body(&mut self, body: &mut Block, scope: &Scope) -> Check<()> {
        let mut repeated = scope.clone();
        repeated.box_boundary = self.serial;
        self.block(body, &mut repeated)
    }
    fn block(&mut self, b: &mut Block, scope: &mut Scope) -> Check<()> {
        let mut out = vec![];
        for mut stmt in std::mem::take(&mut b.stmts) {
            match &mut stmt {
                Stmt::Let {
                    name,
                    value: Some(expr),
                    ty,
                    mutable,
                    span,
                } => {
                    if let E::Call { callee, args, .. } = &mut expr.kind {
                        let factory = ident(callee).and_then(|n| self.factories.get(n)).cloned();
                        if factory.is_some() || associated(callee) == Some("boxed") {
                            if *mutable
                                || ty.is_some()
                                || scope.locals.contains_key(name)
                                || scope.boxes.contains_key(name)
                            {
                                return Err(error(*span, "FxBox needs a fresh immutable binding"));
                            }
                            let payload = if let Some(t) = factory {
                                for arg in args {
                                    self.rewrite(arg, scope)?;
                                }
                                t
                            } else {
                                self.box_value(scope, expr)?
                            };
                            *ty = Some(Self::box_storage(&payload, *span)?);
                            self.serial += 1;
                            scope.boxes.insert(name.clone(), (self.serial, payload));
                            out.push(stmt);
                            continue;
                        }
                    }
                    if matches!(expr.kind, E::Closure { .. }) {
                        if *mutable {
                            return Err(error(*span, "local Fx closures must be immutable"));
                        }
                        scope.closures.insert(name.clone(), expr.clone());
                        out.push(stmt);
                        continue;
                    }
                    if let Some(t) = ty {
                        self.normalize(t, *span)?;
                    }
                    if let Some(plan) = self.plan(scope, expr, &mut out)? {
                        if *mutable || ty.is_some() {
                            return Err(error(
                                *span,
                                "use an immutable inferred binding for an Fx plan",
                            ));
                        }
                        scope.plans.insert(name.clone(), plan);
                        continue;
                    }
                    self.rewrite(expr, scope)?;
                    if let Some(t) = ty.clone().or_else(|| self.infer(expr, scope)) {
                        self.local(scope, name, t);
                    }
                }
                Stmt::Return {
                    value: Some(value), ..
                } if scope.box_output.is_some() => {
                    let actual = self.box_value(scope, value)?;
                    if Some(&actual) != scope.box_output.as_ref() {
                        return Err(error(value.span, "FxBox return type mismatch"));
                    }
                }
                Stmt::Return {
                    value: Some(value), ..
                } if scope.returning.is_some() => self.escape(scope, value, &mut out)?,
                Stmt::If {
                    cond, then, els, ..
                } => {
                    self.rewrite(cond, scope)?;
                    self.block(then, &mut scope.clone())?;
                    if let Some(els) = els {
                        self.nested(els, scope)?
                    }
                }
                Stmt::While { cond, body, .. } => {
                    let mut repeated = scope.clone();
                    repeated.box_boundary = self.serial;
                    self.rewrite(cond, &repeated)?;
                    self.block(body, &mut repeated)?;
                }
                Stmt::Loop { body, .. } => self.repeated_body(body, scope)?,
                Stmt::BlockStmt(body) | Stmt::Defer { body, .. } | Stmt::Unsafe { body, .. } => {
                    self.block(body, &mut scope.clone())?
                }
                Stmt::For { iter, body, .. } => {
                    self.rewrite(iter, scope)?;
                    self.repeated_body(body, scope)?;
                }
                _ => walk_stmt_mut(&mut stmt, &mut |e| self.rewrite(e, scope))?,
            }
            out.push(stmt)
        }

        if let Some(tail) = &mut b.tail {
            if scope.box_output.is_some() {
                let actual = self.box_value(scope, tail)?;
                if Some(&actual) != scope.box_output.as_ref() {
                    return Err(error(tail.span, "FxBox return type mismatch"));
                }
            } else if scope.returning.is_some() {
                self.escape(scope, tail, &mut out)?
            } else {
                self.rewrite(tail, scope)?
            }
        }
        out.retain(|s| !matches!(s,Stmt::Let{value:Some(v),..} if matches!(v.kind,E::Closure{..}) && self.used_closures.contains(&(v.span.start as usize))));
        b.stmts = out;
        Ok(())
    }
    fn nested(&mut self, s: &mut Stmt, scope: &Scope) -> Check<()> {
        let mut block = Block {
            stmts: vec![s.clone()],
            tail: None,
            span: s.span(),
        };
        self.block(&mut block, &mut scope.clone())?;
        *s = Stmt::BlockStmt(block);
        Ok(())
    }
}
pub(crate) const FX_MARKER: &str = "@effect::Fx";
fn is_marker(item: &Item) -> bool {
    matches!(item, Item::Class{name,..} if name==FX_MARKER)
}
pub(crate) fn has_fx(program: &Program) -> bool {
    program.items.iter().any(is_marker)
}
pub(super) fn lower(program: &mut Program) -> Check<()> {
    if !has_fx(program) {
        return Ok(());
    }
    program.items.retain(|i| !is_marker(i));
    let mut pass = Pass::default();
    for item in &mut program.items {
        if let Item::Function {
            name,
            return_type,
            params,
            span,
            ..
        } = item
        {
            if let Some(t) = return_type {
                if let Type::Named(n, _) = t {
                    if let Some(raw) = n.strip_prefix("FxBox").filter(|s| s.starts_with('<')) {
                        let payload = pass.box_type(Some(raw), *span)?;
                        *t = Pass::box_storage(&payload, *span)?;
                        pass.factories.insert(name.clone(), payload);
                    }
                }
                pass.normalize(t, *span)?;
            }
            for param in params {
                if let Some(t) = &mut param.ty {
                    pass.normalize(t, param.span)?;
                }
            }
            pass.signatures
                .insert(name.clone(), return_type.clone().unwrap_or(Type::Unit));
        }
    }
    for item in &mut program.items {
        if let Item::Function {
            body,
            name,
            params,
            return_type,
            ..
        } = item
        {
            fn contains_fx(expr: &mut Expr, found: &mut bool) -> Check<()> {
                if associated(expr).is_some() {
                    *found = true;
                    return Ok(());
                }
                walk_expr_mut(expr, &mut |x| contains_fx(x, found))
            }
            let mut found = false;
            for stmt in &mut body.stmts {
                walk_stmt_mut(stmt, &mut |e| contains_fx(e, &mut found))?;
            }
            if let Some(e) = &mut body.tail {
                contains_fx(e, &mut found)?
            }
            pass.used_closures.clear();
            if !found && pass.families.is_empty() && pass.factories.is_empty() {
                continue;
            }
            let mut scope = Scope {
                box_output: pass.factories.get(name).cloned(),
                returning: return_type.as_ref().and_then(|t| pass.family_of(t)),
                ..Scope::default()
            };
            for p in params {
                if let Some(t) = &p.ty {
                    pass.local(&mut scope, &p.name, t.clone());
                }
            }
            pass.block(body, &mut scope)?;
        }
    }
    pass.finish(program)?;
    program.items.extend(pass.helpers);
    Ok(())
}
