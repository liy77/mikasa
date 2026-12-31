//! Implicit async on native threads.
//!
//! Awaiting a call runs it in place. `spawn`, `join!`, `timeout` and
//! `select!` run each future on a native thread. A future that loses a race
//! or misses its deadline stops at its next await point.
use super::*;
use ast_walk::{assign, binary, bind, block, boolean, branch, int, not, placeholder};

const BUILTINS: [&str; 5] = ["sleep", "spawn", "timeout", "yield_now", "join"];

pub(super) fn wanted(t: &Tokens) -> bool {
    (0..t.len()).any(|i| {
        (t.at(i) == "async" && matches!(t.at(i + 1), "func" | "{" | "move"))
            || (t.at(i) == "await" && t.before(i) != "func")
    })
}

fn is_ident(s: &str) -> bool {
    s.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
        && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

pub(super) fn prepare(t: &Tokens, seen: &mut Seen) -> Result<String, String> {
    let mut edits = Vec::new();
    let mut found = false;
    let mut i = 0;
    while i < t.len() {
        let word = t.at(i);
        if word == "async" && !matches!(t.before(i), "." | "::") {
            match t.at(i + 1) {
                "func" => {
                    let mut j = i + 2;
                    let mut angle = 0;
                    while j < t.len() && !(t.at(j) == "(" && angle == 0) {
                        match t.at(j) {
                            "<" => angle += 1,
                            ">" => angle -= 1,
                            ">>" => angle -= 2,
                            _ => {}
                        }
                        j += 1;
                    }
                    if j >= t.len() || !is_ident(t.before(j)) {
                        return Err("cannot read this async function".into());
                    }
                    seen.asynchronous.push(t.before(j).to_owned());
                    found = true;
                    edits.push((t.range(i).start..t.range(i + 1).start, String::new()));
                }
                "{" => edits.push((t.range(i).start..t.range(i + 1).start, String::new())),
                "move" if t.at(i + 2) == "{" => {
                    edits.push((t.range(i).start..t.range(i + 2).start, String::new()))
                }
                _ => {}
            }
        } else if word == "select" && t.at(i + 1) == "!" && matches!(t.at(i + 2), "(" | "{") {
            let close = t.close(i + 2).ok_or("unclosed select!")?;
            let mut args = Vec::new();
            for (from, to) in t.split(i + 2, close) {
                if !is_ident(t.at(from)) || t.at(from + 1) != "=" {
                    return Err("native select! expects `name = future => value` branches".into());
                }
                let mut depth = 0;
                let width = |k: usize| match (t.at(k), t.at(k + 1)) {
                    ("=>", _) => 1,
                    ("=", ">") if t.range(k).end == t.range(k + 1).start => 2,
                    _ => 0,
                };
                let arrow = (from + 2..to)
                    .find(|&k| {
                        match t.at(k) {
                            "=" if depth == 0 && width(k) == 2 => return true,
                            "(" | "[" | "{" => depth += 1,
                            ")" | "]" | "}" => depth -= 1,
                            "=>" if depth == 0 => return true,
                            _ => {}
                        }
                        false
                    })
                    .ok_or("native select! expects `=>` in each branch")?;
                let value = arrow + width(arrow);
                if t.at(value) == "{" {
                    return Err("native select! branches must be single expressions".into());
                }
                args.push(format!("\"{}\"", t.at(from)));
                args.push(t.text(from + 2, arrow).to_owned());
                args.push(t.text(value, to).to_owned());
            }
            if args.is_empty() {
                return Err("select! needs a branch".into());
            }
            edits.push((
                t.range(i).start..t.range(close).end,
                format!("{PREFIX}select({})", args.join(", ")),
            ));
            i = close;
        } else if word == "("
            && i > 0
            && t.starts_line(i)
            && (is_ident(t.before(i)) || matches!(t.before(i), ")" | "]" | "}"))
        {
            edits.push((t.range(i).start..t.range(i).start, ";".into()));
        }
        i += 1;
    }
    if !found {
        return Err("native await outside @async needs an `async func`".into());
    }
    Ok(splice(t.source, edits))
}

#[derive(Clone, Debug, PartialEq)]
enum Local {
    Value(Option<Type>),
    /// A spawned task and its result.
    Handle(Type),
    Barrier,
    /// A `Task` or `Promise` of the hosted library.
    Hosted,
}

struct Lower {
    asynchronous: HashSet<String>,
    functions: Signatures,
    own: HashSet<String>,
    hosted: bool,
    made: Vec<Item>,
    next: usize,
    scopes: Vec<HashMap<String, Local>>,
    result: Type,
    /// Whether the current body may be cancelled.
    cancellable: bool,
}

pub(super) fn lower(
    program: &mut Program,
    asynchronous: &HashSet<String>,
    hosted: bool,
) -> Result<(), String> {
    let mut own = HashSet::new();
    for item in &mut program.items {
        match item {
            Item::Function { name, params, .. } => {
                own.insert(name.clone());
                for p in params {
                    if let Some(ty) = &p.ty {
                        let s = spelled(ty);
                        if s.trim_start_matches('&') == "tokio::sync::Barrier" {
                            p.ty = Some(Type::Named(format!("{PREFIX}Barrier"), vec![]));
                        }
                    }
                }
            }
            Item::Import {
                kind: ImportKind::Items(names),
                ..
            } => own.extend(names.iter().cloned()),
            _ => {}
        }
    }
    let mut lower = Lower {
        asynchronous: asynchronous.clone(),
        functions: signatures(&program.items),
        own,
        hosted,
        made: Vec::new(),
        next: 0,
        scopes: Vec::new(),
        result: Type::Unit,
        cancellable: false,
    };
    for item in &mut program.items {
        let Item::Function {
            name,
            params,
            return_type,
            body,
            span,
            ..
        } = item
        else {
            continue;
        };
        let is_async = asynchronous.contains(name.as_str());
        if name == "main"
            && asynchronous
                .iter()
                .any(|a| !lower.functions.contains_key(a))
        {
            return Err(error(
                *span,
                "native async functions must be top-level functions",
            ));
        }
        let result = match return_type {
            None | Some(Type::Unit) => Type::Unit,
            Some(ty) if is_async => scalar(ty).ok_or_else(|| {
                error(
                    *span,
                    "native async functions return int, bool, str or nothing",
                )
            })?,
            Some(ty) => ty.clone(),
        };
        let mut scope = HashMap::new();
        for p in params.iter_mut() {
            let local = match &p.ty {
                Some(Type::Named(n, _)) if n == &format!("{PREFIX}Barrier") => {
                    p.ty = Some(Type::Int);
                    Local::Barrier
                }
                Some(ty) if hosted && matches!(spelled(ty).as_str(), "Task" | "Promise") => {
                    Local::Hosted
                }
                other => Local::Value(other.clone()),
            };
            scope.insert(p.name.clone(), local);
        }
        lower.scopes = vec![scope];
        lower.result = result.clone();
        lower.cancellable = is_async && name != "main" && !hosted;
        lower.body(body, &result)?;
    }
    program.items.append(&mut lower.made);
    if hosted {
        program.items.extend(parse(HOSTED)?);
    }
    Ok(())
}

const HOSTED: &str = r#"
func Task __mika_x_hash(data: str) {
    bytes = Buffer::from(data)
    task = Task::hash(bytes)
    bytes.free()
    return task
}
func int __mika_x_later(target: int, ms: int, value: int, reject: int) {
    return native_service(976, target, ms, value, reject)
}
func int __mika_x_settled(job: int) {
    done = __mika_task_wait(job, 60000)
    if done.status != 1 { return done.status }
    _closed = native_service(966, job, 0, 0, 0)
    return done.value
}
"#;

fn result_of(ty: &Type) -> Type {
    Type::Named("Result".into(), vec![ty.clone(), Type::Str])
}

impl Lower {
    fn fresh(&mut self) -> String {
        self.next += 1;
        format!("{PREFIX}t{}", self.next)
    }
    fn local(&self, name: &str) -> Option<&Local> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }
    fn declare(&mut self, name: &str, local: Local) {
        self.scopes.last_mut().unwrap().insert(name.into(), local);
    }
    fn types(&self) -> HashMap<String, Type> {
        let mut out = HashMap::new();
        for scope in &self.scopes {
            for (n, l) in scope {
                match l {
                    Local::Value(Some(t)) => {
                        out.insert(n.clone(), t.clone());
                    }
                    _ => {
                        out.remove(n);
                    }
                }
            }
        }
        out
    }
    fn guess(&self, e: &Expr) -> Option<Type> {
        guess(e, &self.types(), &self.functions)
    }
    fn builtin<'e>(&self, e: &'e Expr) -> Option<(&'e str, &'e [Expr])> {
        direct(e).filter(|(n, _)| BUILTINS.contains(n) && !self.own.contains(*n))
    }

    fn body(&mut self, body: &mut Block, result: &Type) -> Result<(), String> {
        if let Some(tail) = body.tail.take() {
            let span = tail.span;
            if *result == Type::Unit || matches!(tail.kind, E::Assign { .. }) {
                body.stmts.push(Stmt::Expr(*tail));
            } else {
                body.stmts.push(ret(Some(*tail), span));
            }
        }
        self.block(body)
    }

    fn check(&self, at: Span, out: &mut Vec<Stmt>) {
        if !self.cancellable {
            return;
        }
        let value = placeholder(&self.result, at);
        out.push(branch(
            rt("cancelled", vec![], at),
            block(vec![ret(value, at)], at),
            None,
            at,
        ));
    }

    fn block(&mut self, body: &mut Block) -> Result<(), String> {
        flatten(body);
        let mut out = Vec::new();
        for stmt in std::mem::take(&mut body.stmts) {
            self.stmt(stmt, &mut out)?;
        }
        body.stmts = out;
        Ok(())
    }

    fn scoped(&mut self, body: &mut Block, names: Vec<(String, Local)>) -> Result<(), String> {
        self.scopes.push(names.into_iter().collect());
        let done = self.block(body);
        self.scopes.pop();
        done
    }

    fn stmt(&mut self, mut stmt: Stmt, out: &mut Vec<Stmt>) -> Result<(), String> {
        let at = stmt.span();
        // `(a, b) = join!(...)`
        if let Stmt::Expr(e) = &stmt {
            if let E::Assign { target, value, .. } = &e.kind {
                if let (E::Tuple(names), Some(("join", futures))) =
                    (&target.kind, self.builtin(value))
                {
                    if names.len() != futures.len() {
                        return Err(error(at, "join! has a different number of results"));
                    }
                    let mut started = Vec::new();
                    for f in futures {
                        started.push(self.start(f, true, out)?);
                    }
                    for (task, _) in &started {
                        out.push(Stmt::Expr(rt("wait", vec![var(task, at)], at)));
                    }
                    self.check(at, out);
                    for (name, (task, ty)) in names.iter().zip(started) {
                        let E::Ident(name) = &name.kind else {
                            return Err(error(at, "join! results bind to names"));
                        };
                        self.finish_into(name, &task, &ty, at, out);
                    }
                    return Ok(());
                }
            }
        }
        match &mut stmt {
            Stmt::Let {
                name,
                ty,
                value: Some(value),
                ..
            } => {
                if let Some(("spawn", args)) = self.builtin(value) {
                    let [future] = args else {
                        return Err(error(at, "spawn takes one future"));
                    };
                    let future = future.clone();
                    if self.hosted {
                        let job = self.later(&future)?;
                        out.push(bind(name, Some(Type::Int), job, false, at));
                    } else {
                        let (task, kind) = self.start(&future, false, out)?;
                        out.push(bind(name, Some(Type::Int), var(&task, at), false, at));
                        self.declare(name, Local::Handle(kind));
                        return Ok(());
                    }
                    self.declare(name, Local::Handle(Type::Int));
                    return Ok(());
                }
                if let Some((p, args)) = path(value) {
                    if p == "tokio::sync::Barrier::new" && !self.hosted {
                        let [parties] = args else {
                            return Err(error(at, "Barrier::new takes the number of parties"));
                        };
                        let mut parties = parties.clone();
                        self.expr(&mut parties, out)?;
                        out.push(bind(
                            name,
                            Some(Type::Int),
                            rt("barrier", vec![parties], at),
                            false,
                            at,
                        ));
                        self.declare(name, Local::Barrier);
                        return Ok(());
                    }
                }
                if ast_walk::callee(value) == Some("__mika_x_select") {
                    let E::Call { args, .. } = &value.kind else {
                        unreachable!()
                    };
                    let args = args.clone();
                    self.select(name, &args, at, out)?;
                    return Ok(());
                }
                let hosted = self.hosted && self.is_hosted(value);
                self.expr(value, out)?;
                let local = if hosted {
                    Local::Hosted
                } else {
                    Local::Value(ty.clone().or_else(|| self.guess(value)))
                };
                self.declare(name, local);
            }
            Stmt::Expr(e) => {
                if let Some(("join", futures)) = self.builtin(e) {
                    let futures = futures.to_vec();
                    let mut started = Vec::new();
                    for f in &futures {
                        started.push(self.start(f, true, out)?);
                    }
                    for (task, _) in &started {
                        out.push(Stmt::Expr(rt("wait", vec![var(task, at)], at)));
                    }
                    self.check(at, out);
                    for (task, ty) in started {
                        let name = self.fresh();
                        self.finish_into(&name, &task, &ty, at, out);
                    }
                    return Ok(());
                }
                let inner = match direct(e) {
                    Some(("await_task", [inner])) => inner.clone(),
                    _ => e.clone(),
                };
                if self.point(&inner, out)? {
                    return Ok(());
                }
                if let Some((base, "unwrap", [])) = method(e) {
                    if let Some(("await_task", [task])) = direct(base) {
                        if let Some(Local::Handle(Type::Unit)) =
                            bare(task).and_then(|n| self.local(n)).cloned()
                        {
                            let task = task.clone();
                            out.push(Stmt::Expr(rt("wait", vec![task.clone()], at)));
                            self.check(at, out);
                            out.push(Stmt::Expr(rt("take", vec![task], at)));
                            return Ok(());
                        }
                    }
                }
                if let Some((name, _)) = direct(&inner) {
                    if self.asynchronous.contains(name)
                        && matches!(self.functions[name].1, None | Some(Type::Unit))
                    {
                        *e = inner;
                        self.expr(e, out)?;
                        self.check(at, out);
                        return Ok(());
                    }
                }
                self.expr(e, out)?;
                if let E::Match { scrutinee, arms } = &mut e.kind {
                    let payload = match self.guess(scrutinee) {
                        Some(Type::Named(n, args)) if n == "Result" => args.first().cloned(),
                        _ => None,
                    };
                    for arm in arms {
                        let mut names = Vec::new();
                        bound(&arm.pattern, &mut names);
                        let ok = matches!(&arm.pattern, Pattern::TupleStruct { name, .. } if name == "Ok");
                        let kind = if ok { payload.clone() } else { Some(Type::Str) };
                        self.scopes.push(
                            names
                                .into_iter()
                                .map(|n| (n, Local::Value(kind.clone())))
                                .collect(),
                        );
                        match &mut arm.body.kind {
                            E::Block(b) => self.block(b)?,
                            _ => {
                                let mut before = Vec::new();
                                self.expr(&mut arm.body, &mut before)?;
                                if !before.is_empty() {
                                    let span = arm.body.span;
                                    before.push(Stmt::Expr(arm.body.clone()));
                                    arm.body = Expr::new(E::Block(block(before, span)), span);
                                }
                            }
                        }
                        self.scopes.pop();
                    }
                }
            }
            Stmt::Return { value: Some(e), .. } => self.expr(e, out)?,
            Stmt::If {
                cond,
                let_pattern,
                then,
                els,
                ..
            } => {
                self.expr(cond, out)?;
                let mut names = Vec::new();
                if let Some(p) = let_pattern {
                    bound(p, &mut names);
                }
                self.scoped(
                    then,
                    names.into_iter().map(|n| (n, Local::Value(None))).collect(),
                )?;
                if let Some(els) = els {
                    let mut after = Vec::new();
                    self.stmt((**els).clone(), &mut after)?;
                    **els = if after.len() == 1 {
                        after.pop().unwrap()
                    } else {
                        Stmt::BlockStmt(block(after, at))
                    };
                }
            }
            Stmt::While { cond, body, .. } => {
                let mut before = Vec::new();
                self.expr(cond, &mut before)?;
                if !before.is_empty() {
                    return Err(error(at, "move this await out of the loop condition"));
                }
                self.scoped(body, vec![])?;
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                self.expr(iter, out)?;
                let kind = match &iter.kind {
                    E::Range { .. } => Some(Type::Int),
                    _ => match self.guess(iter) {
                        Some(Type::Vec(t)) => Some(*t),
                        _ => None,
                    },
                };
                let mut names = Vec::new();
                bound(pattern, &mut names);
                self.scoped(
                    body,
                    names
                        .into_iter()
                        .map(|n| (n, Local::Value(kind.clone())))
                        .collect(),
                )?;
            }
            Stmt::Guard { cond, els, .. } => {
                self.expr(cond, out)?;
                self.scoped(els, vec![])?;
            }
            Stmt::Loop { body, .. } | Stmt::BlockStmt(body) | Stmt::Defer { body, .. } => {
                self.scoped(body, vec![])?
            }
            _ => {}
        }
        out.push(stmt);
        Ok(())
    }

    fn finish_into(&mut self, name: &str, task: &str, ty: &Type, at: Span, out: &mut Vec<Stmt>) {
        if *ty == Type::Unit {
            out.push(Stmt::Expr(rt("take", vec![var(task, at)], at)));
            return;
        }
        out.push(bind(
            name,
            Some(ty.clone()),
            take(var(task, at), ty, at),
            false,
            at,
        ));
        self.declare(name, Local::Value(Some(ty.clone())));
    }

    fn is_hosted(&self, e: &Expr) -> bool {
        if let Some((p, _)) = path(e) {
            return matches!(
                p.as_str(),
                "Task::sleep" | "Task::sum" | "Task::hash" | "Promise::pending"
            );
        }
        if let Some((base, "task", [])) = method(e) {
            return self.is_hosted(base);
        }
        if let Some(n) = bare(e) {
            return self.local(n) == Some(&Local::Hosted);
        }
        matches!(self.guess(e), Some(t) if matches!(spelled(&t).as_str(), "Task" | "Promise"))
    }

    /// A statement that only waits.
    fn point(&mut self, e: &Expr, out: &mut Vec<Stmt>) -> Result<bool, String> {
        let at = e.span;
        if let Some((name, args)) = self.builtin(e) {
            match (name, args) {
                ("sleep", [ms]) => {
                    let mut ms = ms.clone();
                    self.expr(&mut ms, out)?;
                    let wait = if self.hosted {
                        call(TimeOp::SleepMs.private(), vec![ms], at)
                    } else {
                        rt("sleep", vec![ms], at)
                    };
                    out.push(Stmt::Expr(wait));
                }
                ("yield_now", []) => {
                    let wait = if self.hosted {
                        call(TimeOp::SleepMs.private(), vec![int(0, at)], at)
                    } else {
                        rt("yield", vec![], at)
                    };
                    out.push(Stmt::Expr(wait));
                }
                ("sleep" | "yield_now", _) => {
                    return Err(error(at, format!("wrong number of arguments for {name}")))
                }
                _ => return Ok(false),
            }
            self.check(at, out);
            return Ok(true);
        }
        if let Some((base, "wait", [])) = method(e) {
            if bare(base).and_then(|n| self.local(n)) == Some(&Local::Barrier) {
                out.push(Stmt::Expr(rt("barrier_wait", vec![base.clone()], at)));
                self.check(at, out);
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn expr(&mut self, e: &mut Expr, out: &mut Vec<Stmt>) -> Result<(), String> {
        let at = e.span;
        if ast_walk::callee(e) == Some("__mika_x_select") {
            let E::Call { args, .. } = &e.kind else {
                unreachable!()
            };
            let args = args.clone();
            let name = self.fresh();
            self.select(&name, &args, at, out)?;
            *e = var(&name, at);
            return Ok(());
        }
        if let Some((base, "unwrap", [])) = method(e) {
            if let Some(("await_task", [task])) = direct(base) {
                if let Some(Local::Handle(ty)) = bare(task).and_then(|n| self.local(n)).cloned() {
                    if ty == Type::Unit {
                        return Err(error(at, "this task returns no value"));
                    }
                    let task = task.clone();
                    let name = self.fresh();
                    let value = if self.hosted {
                        rt("settled", vec![task], at)
                    } else {
                        out.push(Stmt::Expr(rt("wait", vec![task.clone()], at)));
                        self.check(at, out);
                        take(task, &ty, at)
                    };
                    out.push(bind(&name, Some(ty.clone()), value, false, at));
                    self.declare(&name, Local::Value(Some(ty)));
                    *e = var(&name, at);
                    return Ok(());
                }
            }
        }
        if let Some(("await_task", [inner])) = direct(e) {
            let mut inner = inner.clone();
            if self.hosted {
                if let Some((base, "wait_async", [ms])) = method(&inner) {
                    if self.is_hosted(base) {
                        let (mut base, mut ms) = (base.clone(), ms.clone());
                        self.expr(&mut ms, out)?;
                        if bare(&base).is_none() {
                            self.expr(&mut base, out)?;
                            let held = self.fresh();
                            out.push(bind(&held, None, base, false, at));
                            base = var(&held, at);
                        }
                        *e = ast_walk::method(base, "wait", vec![ms], at);
                        return Ok(());
                    }
                }
                if self.is_hosted(&inner) {
                    self.expr(&mut inner, out)?;
                    if bare(&inner).is_none() {
                        let held = self.fresh();
                        out.push(bind(&held, None, inner, false, at));
                        inner = var(&held, at);
                    }
                    *e = call("await_task", vec![inner], at);
                    return Ok(());
                }
            }
            if direct(&inner).is_some_and(|(n, _)| self.asynchronous.contains(n)) {
                self.expr(&mut inner, out)?;
                *e = inner;
                return Ok(());
            }
            return Err(error(
                at,
                "native await expects a call of an async function or an unwrapped task",
            ));
        }
        if let Some((name, args)) = self.builtin(e) {
            match (name, args) {
                ("timeout", [ms, future]) if !self.hosted => {
                    let (mut ms, future) = (ms.clone(), future.clone());
                    self.expr(&mut ms, out)?;
                    let limit = self.fresh();
                    out.push(bind(
                        &limit,
                        Some(Type::Int),
                        rt("checked", vec![ms], at),
                        false,
                        at,
                    ));
                    let (task, ty) = self.start(&future, true, out)?;
                    let helper = match ty {
                        Type::Int => "timeout",
                        Type::Bool => "timeout_bool",
                        Type::Str => "timeout_text",
                        _ => {
                            return Err(error(
                                at,
                                "native timeout needs a future that returns a value",
                            ))
                        }
                    };
                    let name = self.fresh();
                    out.push(bind(
                        &name,
                        None,
                        rt(helper, vec![var(&task, at), var(&limit, at)], at),
                        false,
                        at,
                    ));
                    self.check(at, out);
                    self.declare(&name, Local::Value(Some(result_of(&ty))));
                    *e = var(&name, at);
                    return Ok(());
                }
                _ => {
                    return Err(error(
                        at,
                        format!("`{name}` is not supported here in native async"),
                    ))
                }
            }
        }
        if let Some((name, _)) = direct(e) {
            if self.asynchronous.contains(name) {
                let name = name.to_owned();
                let E::Call { args, .. } = &mut e.kind else {
                    unreachable!()
                };
                self.args(&name, args, out)?;
                if self.cancellable {
                    if let Some(ty) = self.functions[&name].1.as_ref().and_then(scalar) {
                        let held = self.fresh();
                        out.push(bind(&held, Some(ty.clone()), e.clone(), false, at));
                        self.check(at, out);
                        self.declare(&held, Local::Value(Some(ty)));
                        *e = var(&held, at);
                    }
                }
                return Ok(());
            }
        }
        if self.hosted {
            if let Some((p, [data])) = path(e) {
                if p == "Task::hash"
                    && self.guess(data).as_ref().and_then(scalar) == Some(Type::Str)
                {
                    *e = rt("hash", vec![data.clone()], at);
                    return Ok(());
                }
            }
        }
        if let Some(n) = bare(e) {
            if matches!(self.local(n), Some(Local::Handle(_) | Local::Barrier)) {
                return Err(error(at, format!("`{n}` cannot be used as a plain value")));
            }
        }
        match &mut e.kind {
            E::Binary {
                op: BinOp::And | BinOp::Or,
                lhs,
                rhs,
            }
            | E::NullCoalesce { lhs, rhs } => {
                self.expr(lhs, out)?;
                self.lazy(rhs)
            }
            E::Ternary { cond, then, els } => {
                self.expr(cond, out)?;
                self.lazy(then)?;
                self.lazy(els)
            }
            E::If { cond, then, els } => {
                self.expr(cond, out)?;
                self.lazy(then)?;
                if let Some(els) = els {
                    self.lazy(els)?;
                }
                Ok(())
            }
            E::Match { scrutinee, .. } => self.expr(scrutinee, out),
            E::Closure { .. } | E::Block(_) => self.lazy_children(e),
            E::Call { callee, args, .. } => {
                self.expr(callee, out)?;
                self.operands(args.iter_mut(), out)
            }
            E::Binary { lhs, rhs, .. } => self.operands([&mut **lhs, &mut **rhs], out),
            E::Array(items) | E::Tuple(items) => self.operands(items.iter_mut(), out),
            E::Literal(Literal::Str(t)) => self.operands(
                t.parts.iter_mut().filter_map(|p| match p {
                    StrPart::Expr(inner) => Some(&mut **inner),
                    StrPart::Lit(_) => None,
                }),
                out,
            ),
            _ => ast_walk::children_mut(e, &mut |c| self.expr(c, out)),
        }
    }

    fn operands<'e>(
        &mut self,
        operands: impl IntoIterator<Item = &'e mut Expr>,
        out: &mut Vec<Stmt>,
    ) -> Result<(), String> {
        let this = std::cell::RefCell::new(self);
        in_order(
            operands,
            out,
            |e, before| this.borrow_mut().expr(e, before),
            |e| {
                if movable(e) {
                    return Ok(None);
                }
                let mut this = this.borrow_mut();
                if bare(e).is_some() && this.guess(e).as_ref().and_then(scalar).is_none() {
                    return Ok(None);
                }
                let ty = this.guess(e).ok_or_else(|| {
                    error(
                        e.span,
                        "bind this value before the awaited operand after it",
                    )
                })?;
                let name = this.fresh();
                this.declare(&name, Local::Value(Some(ty)));
                Ok(Some(name))
            },
        )
    }

    fn lazy_children(&mut self, e: &mut Expr) -> Result<(), String> {
        ast_walk::children_mut(e, &mut |c| self.lazy(c))
    }

    fn lazy(&mut self, e: &mut Expr) -> Result<(), String> {
        let mut before = Vec::new();
        self.expr(e, &mut before)?;
        if before.is_empty() {
            Ok(())
        } else {
            Err(error(
                e.span,
                "bind this awaited value before using it in a conditional operand",
            ))
        }
    }

    fn args(&mut self, name: &str, args: &mut [Expr], out: &mut Vec<Stmt>) -> Result<(), String> {
        let params = self.functions[name].0.clone();
        if params.len() != args.len() {
            return Err(format!("`{name}` takes {} arguments", params.len()));
        }
        for (arg, param) in args.iter_mut().zip(params) {
            if matches!(&param, Some(Type::Named(n, _)) if n == &format!("{PREFIX}Barrier")) {
                let inner = match &arg.kind {
                    E::Unary {
                        op: UnOp::Ref,
                        expr,
                    } => (**expr).clone(),
                    _ => arg.clone(),
                };
                if bare(&inner).and_then(|n| self.local(n)) != Some(&Local::Barrier) {
                    return Err(error(arg.span, "expected a Barrier"));
                }
                *arg = inner;
            } else {
                self.expr(arg, out)?;
            }
        }
        Ok(())
    }

    /// Starts a future on its own thread.
    fn start(
        &mut self,
        future: &Expr,
        child: bool,
        out: &mut Vec<Stmt>,
    ) -> Result<(String, Type), String> {
        let at = future.span;
        if self.hosted {
            return Err(error(
                at,
                "concurrent futures are not supported beside @async in native mode",
            ));
        }
        let worker = format!("__mika_task_{}", self.fresh().trim_start_matches(PREFIX));
        let base = format!("{PREFIX}base");
        let mut inputs: Vec<(String, Type, Expr)> = Vec::new();
        let mut scope = HashMap::new();
        let (ty, mut body) = match &future.kind {
            E::Block(b) => {
                let mut declared = HashSet::new();
                let mut copy = b.clone();
                ast_walk::each_stmt_mut(&mut copy, &mut |s| {
                    let mut names = Vec::new();
                    match s {
                        Stmt::Let { name, .. } => names.push(name.clone()),
                        Stmt::For { pattern, .. } => bound(pattern, &mut names),
                        Stmt::Expr(e) => {
                            if let E::Assign { target, .. } = &e.kind {
                                if let E::Tuple(items) = &target.kind {
                                    names.extend(items.iter().filter_map(bare).map(str::to_owned));
                                }
                            }
                        }
                        _ => {}
                    }
                    declared.extend(names);
                    Ok(())
                })?;
                visit(b, &mut |e| {
                    if let E::Match { arms, .. } = &e.kind {
                        let mut names = Vec::new();
                        arms.iter().for_each(|a| bound(&a.pattern, &mut names));
                        declared.extend(names);
                    }
                });
                let mut used = Vec::new();
                visit(b, &mut |e| {
                    if let Some(n) = bare(e) {
                        if !declared.contains(n) && !used.iter().any(|u| u == n) {
                            used.push(n.to_owned());
                        }
                    }
                });
                for n in used {
                    let Some(local) = self.local(&n).cloned() else {
                        continue;
                    };
                    let ty = match &local {
                        Local::Barrier => Type::Int,
                        Local::Value(Some(t)) => scalar(t).ok_or_else(|| {
                            error(
                                at,
                                format!("native tasks capture only int, bool and str, not `{n}`"),
                            )
                        })?,
                        _ => return Err(error(at, format!("native tasks cannot capture `{n}`"))),
                    };
                    scope.insert(n.clone(), local);
                    inputs.push((n.clone(), ty, var(&n, at)));
                }
                let ty = self.block_result(b)?;
                let saved = std::mem::replace(&mut self.scopes, vec![scope]);
                let old = (
                    std::mem::replace(&mut self.result, ty.clone()),
                    self.cancellable,
                );
                self.cancellable = true;
                let mut body = b.clone();
                let done = self.body(&mut body, &ty);
                self.scopes = saved;
                (self.result, self.cancellable) = old;
                done?;
                (ty, body)
            }
            _ => {
                let Some((name, args)) =
                    direct(future).filter(|(n, _)| self.asynchronous.contains(*n))
                else {
                    return Err(error(
                        at,
                        "expected an async block or a call of an async function",
                    ));
                };
                let mut args = args.to_vec();
                self.args(name, &mut args, out)?;
                let (params, result) = self.functions[name].clone();
                let ty = match result {
                    None | Some(Type::Unit) => Type::Unit,
                    Some(t) => scalar(&t).ok_or_else(|| error(at, "unsupported async result"))?,
                };
                let mut passed = Vec::new();
                for (i, (arg, param)) in args.into_iter().zip(params).enumerate() {
                    let kind = match &param {
                        Some(Type::Named(n, _)) if n == &format!("{PREFIX}Barrier") => Type::Int,
                        Some(t) => scalar(t)
                            .ok_or_else(|| error(at, "native tasks take only int, bool and str"))?,
                        None => {
                            return Err(error(at, "annotate the parameters of this async function"))
                        }
                    };
                    let n = format!("{PREFIX}a{i}");
                    passed.push(var(&n, at));
                    inputs.push((n, kind, arg));
                }
                let run = call(name, passed, at);
                let stmt = if ty == Type::Unit {
                    Stmt::Expr(run)
                } else {
                    ret(Some(run), at)
                };
                (ty, block(vec![stmt], at))
            }
        };
        if inputs.len() > 8 {
            return Err(error(at, "native tasks take at most 8 inputs"));
        }
        let task = self.fresh();
        out.push(bind(
            &task,
            Some(Type::Int),
            rt("task", vec![boolean(child, at)], at),
            false,
            at,
        ));
        let mut stmts = vec![Stmt::Expr(rt("enter", vec![var(&base, at)], at))];
        for (i, (n, kind, value)) in inputs.into_iter().enumerate() {
            let (put, get, value) = match kind {
                Type::Str => ("put_text", "get_text", value),
                Type::Bool => ("put", "get", rt("word", vec![value], at)),
                _ => ("put", "get", value),
            };
            out.push(Stmt::Expr(rt(
                put,
                vec![var(&task, at), int(i as i64, at), value],
                at,
            )));
            let mut read = rt(get, vec![var(&base, at), int(i as i64, at)], at);
            if kind == Type::Bool {
                read = rt("flag", vec![read], at);
            }
            stmts.push(bind(&n, Some(kind), read, false, at));
        }
        leave(&mut body, &base, &ty);
        stmts.append(&mut body.stmts);
        if ty == Type::Unit {
            stmts.push(ret(
                Some(rt("leave", vec![var(&base, at), int(0, at)], at)),
                at,
            ));
        }
        self.made.push(function(
            &worker,
            vec![(&base, Type::Int)],
            Type::Int,
            block(stmts, at),
        ));
        out.push(Stmt::Expr(rt(
            "started",
            vec![var(&task, at), spawn(&worker, var(&task, at), at)],
            at,
        )));
        Ok((task, ty))
    }

    fn block_result(&self, b: &Block) -> Result<Type, String> {
        let mut types = self.types();
        let mut copy = b.clone();
        let mut found: Option<Expr> = b.tail.as_deref().cloned();
        ast_walk::each_stmt_mut(&mut copy, &mut |s| {
            match s {
                Stmt::Let {
                    name,
                    ty,
                    value: Some(v),
                    ..
                } => {
                    let inner = match direct(v) {
                        Some(("await_task", [i])) => i,
                        _ => v,
                    };
                    if let Some(t) = ty.clone().or_else(|| guess(inner, &types, &self.functions)) {
                        types.insert(name.clone(), t);
                    }
                }
                Stmt::Expr(e) => {
                    if let E::Assign { target, value, .. } = &e.kind {
                        if let (E::Tuple(names), Some(("join", futures))) =
                            (&target.kind, direct(value))
                        {
                            for (n, f) in names.iter().zip(futures) {
                                if let (Some(n), Some(t)) =
                                    (bare(n), guess(f, &types, &self.functions))
                                {
                                    types.insert(n.into(), t);
                                }
                            }
                        }
                    }
                }
                Stmt::Return { value: Some(v), .. } if found.is_none() => found = Some(v.clone()),
                _ => {}
            }
            Ok(())
        })?;
        let Some(value) = found else {
            return Ok(Type::Unit);
        };
        if matches!(value.kind, E::Assign { .. }) {
            return Ok(Type::Unit);
        }
        if let Some((n, _)) = direct(&value) {
            if n == "await_task" {
                if let Some((_, [inner])) = direct(&value) {
                    if let Some(t) = guess(inner, &types, &self.functions)
                        .as_ref()
                        .and_then(scalar)
                    {
                        return Ok(t);
                    }
                }
            }
            if matches!(
                n,
                "print" | "println" | "eprint" | "eprintln" | "sleep" | "yield_now" | "await_task"
            ) || (self
                .functions
                .get(n)
                .is_some_and(|f| matches!(f.1, None | Some(Type::Unit))))
            {
                return Ok(Type::Unit);
            }
        }
        guess(&value, &types, &self.functions)
            .as_ref()
            .and_then(scalar)
            .ok_or_else(|| {
                error(
                    value.span,
                    "cannot infer the int, bool or str result of this async block",
                )
            })
    }

    fn select(
        &mut self,
        name: &str,
        args: &[Expr],
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Result<(), String> {
        let mut started = Vec::new();
        for branch in args.chunks(3) {
            let label = literal(&branch[0]).unwrap_or("_").to_owned();
            let (task, ty) = self.start(&branch[1], true, out)?;
            started.push((label, task, ty, branch[2].clone()));
        }
        let winner = self.fresh();
        out.push(bind(&winner, Some(Type::Int), int(-1, at), true, at));
        let mut poll = vec![bind(
            &format!("{winner}s"),
            Some(Type::Int),
            call(sync::LOAD, vec![int(3281, at)], at),
            false,
            at,
        )];
        for (i, (_, task, ..)) in started.iter().enumerate() {
            poll.push(branch(
                binary(
                    BinOp::And,
                    binary(BinOp::Lt, var(&winner, at), int(0, at), at),
                    binary(
                        BinOp::Eq,
                        call(sync::LOAD, vec![var(task, at)], at),
                        int(2, at),
                        at,
                    ),
                    at,
                ),
                block(vec![assign(var(&winner, at), int(i as i64, at), at)], at),
                None,
                at,
            ));
        }
        if self.cancellable {
            poll.push(branch(
                binary(
                    BinOp::And,
                    binary(BinOp::Lt, var(&winner, at), int(0, at), at),
                    rt("cancelled", vec![], at),
                    at,
                ),
                block(
                    vec![assign(var(&winner, at), int(started.len() as i64, at), at)],
                    at,
                ),
                None,
                at,
            ));
        }
        poll.push(branch(
            binary(BinOp::Lt, var(&winner, at), int(0, at), at),
            block(
                vec![Stmt::Expr(call(
                    sync::WAIT,
                    vec![int(3281, at), var(&format!("{winner}s"), at)],
                    at,
                ))],
                at,
            ),
            None,
            at,
        ));
        out.push(Stmt::While {
            cond: binary(BinOp::Lt, var(&winner, at), int(0, at), at),
            let_pattern: None,
            body: block(poll, at),
            span: at,
        });
        let won = |i: usize| binary(BinOp::Eq, var(&winner, at), int(i as i64, at), at);
        for (i, (_, task, ..)) in started.iter().enumerate() {
            out.push(branch(
                not(won(i), at),
                block(vec![Stmt::Expr(rt("stop", vec![var(task, at)], at))], at),
                None,
                at,
            ));
        }
        self.check(at, out);
        let mut kind: Option<Type> = None;
        let mut arms = Vec::new();
        for (i, (label, task, ty, mut value)) in started.into_iter().enumerate() {
            self.scopes.push(HashMap::new());
            let mut arm = Vec::new();
            let label = if label == "_" { self.fresh() } else { label };
            self.finish_into(&label, &task, &ty, at, &mut arm);
            self.expr(&mut value, &mut arm)?;
            let found = self.guess(&value).as_ref().and_then(scalar);
            self.scopes.pop();
            let found = found
                .ok_or_else(|| error(at, "cannot infer the int, bool or str result of select!"))?;
            if kind.as_ref().is_some_and(|k| *k != found) {
                return Err(error(at, "select! branches have different types"));
            }
            kind = Some(found);
            arm.push(assign(var(name, at), value, at));
            arms.push(branch(won(i), block(arm, at), None, at));
        }
        let kind = kind.unwrap();
        out.push(bind(
            name,
            Some(kind.clone()),
            placeholder(&kind, at).unwrap(),
            true,
            at,
        ));
        out.extend(arms);
        self.declare(name, Local::Value(Some(kind)));
        Ok(())
    }

    /// Beside the hosted library, a spawned block may wait and then settle one promise.
    fn later(&mut self, future: &Expr) -> Result<Expr, String> {
        let at = future.span;
        let refuse = || {
            error(at, "beside @async, a native spawned block may only sleep and then resolve or reject a promise")
        };
        let E::Block(b) = &future.kind else {
            return Err(refuse());
        };
        let strip = |e: &Expr| match direct(e) {
            Some(("await_task", [i])) => i.clone(),
            _ => e.clone(),
        };
        let mut steps: Vec<Expr> = Vec::new();
        let mut last = b.tail.as_deref().cloned();
        for s in &b.stmts {
            match s {
                Stmt::Expr(e) => steps.push(strip(e)),
                Stmt::Return { value: Some(v), .. } if last.is_none() => last = Some(v.clone()),
                _ => return Err(refuse()),
            }
        }
        let last = last.ok_or_else(refuse)?;
        let mut delay = int(0, at);
        for s in &steps {
            match self.builtin(s) {
                Some(("sleep", [ms])) => delay = binary(BinOp::Add, delay, ms.clone(), at),
                Some(("yield_now", [])) => {}
                _ => return Err(refuse()),
            }
        }
        let (base, name, [value]) = method(&last).ok_or_else(refuse)? else {
            return Err(refuse());
        };
        let reject = match name {
            "resolve" => 0,
            "reject" => 1,
            _ => return Err(refuse()),
        };
        let simple = |e: &Expr| {
            !ast_walk::any(e, &|x| {
                matches!(x.kind, E::Call { .. } | E::Assign { .. } | E::Block(_))
            })
        };
        if bare(base).is_none() || !self.is_hosted(base) || !simple(value) || !simple(&delay) {
            return Err(refuse());
        }
        Ok(rt(
            "later",
            vec![
                ast_walk::field(base.clone(), "handle", at),
                delay,
                value.clone(),
                int(reject, at),
            ],
            at,
        ))
    }
}

fn take(task: Expr, ty: &Type, at: Span) -> Expr {
    match ty {
        Type::Str => rt("take_text", vec![task], at),
        Type::Bool => rt("flag", vec![rt("take", vec![task], at)], at),
        _ => rt("take", vec![task], at),
    }
}

/// Publishes each returned value of a worker body.
fn leave(body: &mut Block, base: &str, ty: &Type) {
    let _ = ast_walk::each_stmt_mut(body, &mut |s| {
        if let Stmt::Return { value, span } = s {
            let at = *span;
            let v = value.take().unwrap_or_else(|| int(0, at));
            *value = Some(match ty {
                Type::Str => rt("leave_text", vec![var(base, at), v], at),
                Type::Bool => rt("leave", vec![var(base, at), rt("word", vec![v], at)], at),
                _ => rt("leave", vec![var(base, at), v], at),
            });
        }
        Ok(())
    });
}
