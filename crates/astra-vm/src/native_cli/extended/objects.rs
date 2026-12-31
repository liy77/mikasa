//! Typed synchronization objects (`AtomicInt`, `Mutex<int>`, `channel()`, ...)
//! over the shared cells of the native thread runtime.
use super::*;
use ast_walk::{bind, int, not};
use mikasa_syntax::expr::AssignOp;

const ATOMIC: [&str; 4] = ["AtomicInt", "AtomicI64", "AtomicBool", "Ordering"];
const SYNC: [&str; 8] = [
    "Arc",
    "Mutex",
    "RwLock",
    "OnceLock",
    "channel",
    "Sender",
    "Receiver",
    "spawn_with",
];
const TRIGGERS: [&str; 7] = [
    "AtomicInt",
    "AtomicI64",
    "AtomicBool",
    "Mutex",
    "RwLock",
    "OnceLock",
    "channel",
];

pub(super) fn prepare(t: &Tokens, _seen: &mut Seen) -> Option<String> {
    let imported = (0..t.len()).any(|i| {
        let w = t.at(i);
        matches!(w, "@sync" | "@atomic") || (matches!(w, "sync" | "atomic") && t.before(i) == "@")
    });
    if !imported || t.has("static") {
        return None;
    }
    let used = (0..t.len()).any(|i| {
        TRIGGERS.contains(&t.at(i))
            && (t.at(i + 1) == "::" || (t.at(i) == "channel" && t.at(i + 1) == "("))
    });
    if !used {
        return None;
    }
    let mut edits = Vec::new();
    for i in 1..t.len() {
        // A line that opens with `*` or `(` starts another statement.
        if matches!(t.at(i), "*" | "(")
            && t.starts_line(i)
            && (matches!(t.before(i), ")" | "]")
                || t.before(i).chars().all(|c| c.is_alphanumeric() || c == '_'))
        {
            edits.push((t.range(i).start..t.range(i).start, ";".into()));
        }
    }
    Some(splice(t.source, edits))
}

pub(super) fn imports(program: &mut Program, seen: &mut Seen) {
    if program.source.contains("static") && Tokens::new(&program.source).has("static") {
        return;
    }
    let mut taken = Vec::new();
    for item in &program.items {
        let Item::Import { path, kind, .. } = item else {
            continue;
        };
        let module = path.trim_matches(['\'', '"']);
        let known: &[&str] = match module {
            "atomic" => &ATOMIC,
            "sync" => &SYNC,
            _ => continue,
        };
        let ImportKind::Items(names) = kind else {
            return;
        };
        if names.is_empty() || !names.iter().all(|n| known.contains(&n.as_str())) {
            return;
        }
        taken.extend(names.iter().cloned());
    }
    if !taken.iter().any(|n| TRIGGERS.contains(&n.as_str())) {
        return;
    }
    program.items.retain(|i| {
        !matches!(i, Item::Import { path, .. } if matches!(path.trim_matches(['\'', '"']), "atomic" | "sync"))
    });
    seen.objects.extend(taken);
    seen.applied = true;
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Atomic,
    Flag,
    Mutex,
    RwLock,
    Once,
    Sender,
    Receiver,
    Thread,
    Held,
    Reader,
    Writer,
    Int,
    Other,
    Moved,
}

fn kind_of(ty: &Type) -> Option<Kind> {
    let s = spelled(ty);
    let s = s
        .strip_prefix("Arc<")
        .and_then(|s| s.strip_suffix('>'))
        .unwrap_or(&s);
    let (head, inner) = match s.split_once('<') {
        Some((h, rest)) => (h, Some(rest.strip_suffix('>')?)),
        None => (s, None),
    };
    let int = matches!(inner, Some("int" | "i64"));
    Some(match head {
        "AtomicInt" | "AtomicI64" if inner.is_none() => Kind::Atomic,
        "AtomicBool" if inner.is_none() => Kind::Flag,
        "Mutex" if int => Kind::Mutex,
        "RwLock" if int => Kind::RwLock,
        "OnceLock" if int => Kind::Once,
        "Sender" if int => Kind::Sender,
        "Receiver" if int => Kind::Receiver,
        _ => return None,
    })
}

fn head(ty: &Type) -> String {
    spelled(ty).split('<').next().unwrap_or("").to_owned()
}

struct Lower {
    imported: HashSet<String>,
    workers: HashMap<String, Kind>,
    scopes: Vec<HashMap<String, Kind>>,
    /// Senders and receivers this scope owns.
    owned: Vec<Vec<(String, Kind)>>,
    moved: HashSet<String>,
    returns: HashSet<String>,
}

pub(super) fn lower(program: &mut Program, imported: &HashSet<String>) -> Result<(), String> {
    let mut lower = Lower {
        imported: imported.clone(),
        workers: HashMap::new(),
        scopes: Vec::new(),
        owned: Vec::new(),
        moved: HashSet::new(),
        returns: HashSet::new(),
    };
    let mut params_of = HashMap::new();
    for item in &mut program.items {
        let Item::Function {
            name,
            params,
            return_type,
            span,
            ..
        } = item
        else {
            if let Item::Struct { name, .. } | Item::Class { name, .. } = item {
                if imported.contains(name) {
                    return Err(format!("cannot shadow import `{name}`"));
                }
            }
            continue;
        };
        if imported.contains(name) {
            return Err(format!("cannot shadow import `{name}`"));
        }
        let mut kinds = Vec::new();
        for p in params.iter_mut() {
            let Some(ty) = &p.ty else {
                kinds.push((p.name.clone(), Kind::Other));
                continue;
            };
            let h = head(ty);
            let kind = if ATOMIC.contains(&h.as_str()) || SYNC.contains(&h.as_str()) {
                let kind = kind_of(ty)
                    .filter(|_| imported.contains(&h))
                    .ok_or_else(|| {
                        error(
                            p.span,
                            format!("native synchronization does not support `{}`", spelled(ty)),
                        )
                    })?;
                let inner = spelled(ty);
                if let Some(inner) = inner.strip_prefix("Arc<") {
                    let inner = inner.split(['<', '>']).next().unwrap_or("");
                    if !imported.contains(inner) {
                        return Err(error(p.span, format!("`{inner}` is not imported")));
                    }
                }
                p.ty = Some(Type::Int);
                kind
            } else if *ty == Type::Int {
                Kind::Int
            } else {
                Kind::Other
            };
            kinds.push((p.name.clone(), kind));
        }
        if let ([(_, kind)], Some(Type::Int)) = (kinds.as_slice(), &return_type) {
            if *kind != Kind::Other {
                lower.workers.insert(name.clone(), *kind);
            }
        }
        if let Some(ty) = return_type {
            if ATOMIC.contains(&head(ty).as_str()) || SYNC.contains(&head(ty).as_str()) {
                return Err(error(
                    *span,
                    "native functions cannot return synchronization objects",
                ));
            }
        }
        if !matches!(return_type, None | Some(Type::Unit)) {
            lower.returns.insert(name.clone());
        }
        params_of.insert(name.clone(), kinds);
    }
    for item in &mut program.items {
        let Item::Function { name, body, .. } = item else {
            continue;
        };
        lower.scopes = vec![HashMap::new()];
        lower.owned = vec![Vec::new()];
        lower.moved.clear();
        let mut front = Vec::new();
        for (p, kind) in &params_of[name] {
            lower.declare(p, *kind, body.span, &mut front);
        }
        if let Some(tail) = body.tail.take() {
            let span = tail.span;
            let returns = lower.returns.contains(name.as_str());
            body.stmts
                .push(if returns && !matches!(tail.kind, E::Assign { .. }) {
                    ret(Some(*tail), span)
                } else {
                    Stmt::Expr(*tail)
                });
        }
        lower.block(body)?;
        front.append(&mut body.stmts);
        body.stmts = front;
    }
    Ok(())
}

fn order(e: &Expr, allowed: &[&str]) -> Result<(), String> {
    match &e.kind {
        E::Path { segments }
            if segments.len() == 2
                && segments[0] == "Ordering"
                && allowed.contains(&segments[1].as_str()) =>
        {
            Ok(())
        }
        _ => Err(error(
            e.span,
            format!("expected one of Ordering::{}", allowed.join(", Ordering::")),
        )),
    }
}
const ANY: &[&str] = &["Relaxed", "Acquire", "Release", "AcqRel", "SeqCst"];
const LOAD: &[&str] = &["Relaxed", "Acquire", "SeqCst"];
const STORE: &[&str] = &["Relaxed", "Release", "SeqCst"];

fn unwrapped(e: &Expr) -> Option<&Expr> {
    match method(e) {
        Some((base, "unwrap", [])) => Some(base),
        _ => None,
    }
}

impl Lower {
    fn kind(&self, e: &Expr) -> Option<Kind> {
        let n = bare(e)?;
        self.scopes.iter().rev().find_map(|s| s.get(n)).copied()
    }
    fn declare(&mut self, name: &str, kind: Kind, at: Span, out: &mut Vec<Stmt>) {
        self.scopes.last_mut().unwrap().insert(name.into(), kind);
        let drop = match kind {
            Kind::Sender => "sender_drop",
            Kind::Receiver => "receiver_drop",
            _ => return,
        };
        self.owned.last_mut().unwrap().push((name.into(), kind));
        let kept = format!("{PREFIX}kept_{name}");
        out.push(bind(
            &kept,
            Some(Type::Bool),
            ast_walk::boolean(true, at),
            true,
            at,
        ));
        let release = ast_walk::branch(
            var(&kept, at),
            ast_walk::block(vec![Stmt::Expr(rt(drop, vec![var(name, at)], at))], at),
            None,
            at,
        );
        out.push(defer(release, at));
    }
    fn need(&self, name: &str, at: Span) -> Result<(), String> {
        if self.imported.contains(name) {
            Ok(())
        } else {
            Err(error(at, format!("`{name}` is not imported")))
        }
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
    fn scoped(&mut self, body: &mut Block) -> Result<(), String> {
        self.scopes.push(HashMap::new());
        self.owned.push(Vec::new());
        let done = self.block(body);
        self.scopes.pop();
        self.owned.pop();
        done
    }

    fn construct(&mut self, e: &Expr) -> Result<Option<(Kind, Expr)>, String> {
        let at = e.span;
        let Some((p, args)) = path(e) else {
            return Ok(None);
        };
        let Some(ty) = p.strip_suffix("::new") else {
            return Ok(None);
        };
        if !TRIGGERS.contains(&ty) && ty != "Arc" {
            return Ok(None);
        }
        self.need(ty, at)?;
        let mut args = args.to_vec();
        if ty == "Arc" {
            let [inner] = args.as_slice() else {
                return Err(error(at, "Arc::new takes one value"));
            };
            return self
                .construct(inner)?
                .map(Some)
                .ok_or_else(|| error(at, "Arc holds an atomic or a lock here"));
        }
        for a in &mut args {
            self.expr(a)?;
        }
        Ok(Some(match (ty, args.as_slice()) {
            ("AtomicInt" | "AtomicI64", [_]) => (Kind::Atomic, rt("atomic", args, at)),
            ("AtomicBool", [v]) => (
                Kind::Flag,
                rt("atomic", vec![rt("word", vec![v.clone()], at)], at),
            ),
            ("Mutex", [_]) => (Kind::Mutex, rt("mutex", args, at)),
            ("RwLock", [_]) => (Kind::RwLock, rt("mutex", args, at)),
            ("OnceLock", []) => (Kind::Once, rt("once", args, at)),
            _ => return Err(error(at, format!("wrong arguments for {p}"))),
        }))
    }

    /// Hands an object to a worker.
    fn give(&mut self, e: &mut Expr, want: Kind) -> Result<(), String> {
        let at = e.span;
        if want == Kind::Int {
            return self.expr(e);
        }
        if let Some((base, "clone", [])) = method(e) {
            if self.kind(base) == Some(want) && !matches!(want, Kind::Receiver | Kind::Thread) {
                *e = if want == Kind::Sender {
                    rt("sender_clone", vec![base.clone()], at)
                } else {
                    base.clone()
                };
                return Ok(());
            }
        }
        if self.kind(e) == Some(want) {
            if matches!(want, Kind::Sender | Kind::Receiver) {
                let n = bare(e).unwrap().to_owned();
                if !self.owned.last().unwrap().iter().any(|(o, _)| *o == n) {
                    return Err(error(
                        at,
                        "move a channel end only from the block that owns it",
                    ));
                }
                self.moved.insert(n.clone());
                self.scopes.last_mut().unwrap().insert(n, Kind::Moved);
            }
            return Ok(());
        }
        Err(error(
            at,
            "this argument does not match the worker's parameter",
        ))
    }

    fn stmt(&mut self, mut stmt: Stmt, out: &mut Vec<Stmt>) -> Result<(), String> {
        let at = stmt.span();
        match &mut stmt {
            Stmt::Expr(e) if matches!(&e.kind, E::Assign { value, .. } if ast_walk::callee(value) == Some("channel")) =>
            {
                self.need("channel", at)?;
                let E::Assign { target, value, .. } = &e.kind else {
                    unreachable!()
                };
                let (E::Tuple(names), Some((_, []))) = (&target.kind, direct(value)) else {
                    return Err(error(at, "write `(tx, rx) = channel()`"));
                };
                let [tx, rx] = names.as_slice() else {
                    return Err(error(at, "write `(tx, rx) = channel()`"));
                };
                let (Some(tx), Some(rx)) = (bare(tx), bare(rx)) else {
                    return Err(error(at, "write `(tx, rx) = channel()`"));
                };
                out.push(bind(
                    tx,
                    Some(Type::Int),
                    rt("channel", vec![], at),
                    false,
                    at,
                ));
                out.push(bind(rx, Some(Type::Int), var(tx, at), false, at));
                self.declare(tx, Kind::Sender, at, out);
                self.declare(rx, Kind::Receiver, at, out);
                return Ok(());
            }
            Stmt::Let {
                name,
                ty,
                value: Some(value),
                ..
            } => {
                if let Some((kind, made)) = self.construct(value)? {
                    if ty.as_ref().is_some_and(|t| kind_of(t) != Some(kind)) {
                        return Err(error(
                            at,
                            "unsupported type for this synchronization object",
                        ));
                    }
                    out.push(bind(name, Some(Type::Int), made, false, at));
                    self.declare(name, kind, at, out);
                    return Ok(());
                }
                if let Some(("spawn_with", [input, worker])) = direct(value) {
                    self.need("spawn_with", at)?;
                    let worker = bare(worker)
                        .ok_or_else(|| error(at, "spawn_with needs a named worker"))?
                        .to_owned();
                    let want = *self.workers.get(&worker).ok_or_else(|| {
                        error(at, "a native worker takes one value and returns int")
                    })?;
                    let mut input = input.clone();
                    self.moved.clear();
                    self.give(&mut input, want)?;
                    for n in self.moved.drain() {
                        out.push(ast_walk::assign(
                            var(&format!("{PREFIX}kept_{n}"), at),
                            ast_walk::boolean(false, at),
                            at,
                        ));
                    }
                    out.push(bind(
                        name,
                        Some(Type::Int),
                        spawn(&worker, input, at),
                        false,
                        at,
                    ));
                    self.declare(name, Kind::Thread, at, out);
                    return Ok(());
                }
                if let Some((base, m, [])) = unwrapped(value).and_then(method) {
                    let guard = match (self.kind(base), m) {
                        (Some(Kind::Mutex), "lock") => Some((Kind::Held, "hold", "release")),
                        (Some(Kind::RwLock), "read") => Some((Kind::Reader, "read", "read_end")),
                        (Some(Kind::RwLock), "write") => Some((Kind::Writer, "write", "write_end")),
                        _ => None,
                    };
                    if let Some((kind, take, drop)) = guard {
                        out.push(bind(
                            name,
                            Some(Type::Int),
                            rt(take, vec![base.clone()], at),
                            false,
                            at,
                        ));
                        out.push(defer(Stmt::Expr(rt(drop, vec![var(name, at)], at)), at));
                        self.declare(name, kind, at, out);
                        return Ok(());
                    }
                }
                if let Some((base, "clone", [])) = method(value) {
                    if let Some(kind) = self
                        .kind(base)
                        .filter(|k| !matches!(k, Kind::Int | Kind::Other))
                    {
                        if matches!(
                            kind,
                            Kind::Receiver
                                | Kind::Thread
                                | Kind::Held
                                | Kind::Reader
                                | Kind::Writer
                                | Kind::Moved
                        ) {
                            return Err(error(at, "this object cannot be cloned"));
                        }
                        let mut v = value.clone();
                        self.give(&mut v, kind)?;
                        out.push(bind(name, Some(Type::Int), v, false, at));
                        self.declare(name, kind, at, out);
                        return Ok(());
                    }
                }
                self.expr(value)?;
                let kind = if matches!(value.kind, E::Literal(Literal::Int(_))) {
                    Kind::Int
                } else {
                    Kind::Other
                };
                self.declare(name, kind, at, out);
            }
            Stmt::Expr(e) => {
                if let E::Assign { target, op, value } = &mut e.kind {
                    if let Some(g) = deref(target) {
                        if matches!(self.kind(g), Some(Kind::Held | Kind::Writer)) {
                            let g = g.clone();
                            self.expr(value)?;
                            let mut v = (**value).clone();
                            let bin = match op {
                                AssignOp::Plain => None,
                                AssignOp::Add => Some(BinOp::Add),
                                AssignOp::Sub => Some(BinOp::Sub),
                                AssignOp::Mul => Some(BinOp::Mul),
                                AssignOp::Div => Some(BinOp::Div),
                                AssignOp::Rem => Some(BinOp::Rem),
                                _ => {
                                    return Err(error(at, "unsupported assignment through a guard"))
                                }
                            };
                            if let Some(bin) = bin {
                                v = ast_walk::binary(bin, rt("held", vec![g.clone()], at), v, at);
                            }
                            out.push(Stmt::Expr(rt("set_held", vec![g, v], at)));
                            return Ok(());
                        }
                    }
                }
                self.expr(e)?;
            }
            Stmt::IncDec { target, inc, .. } => {
                if let Some(g) = deref(target) {
                    if matches!(self.kind(g), Some(Kind::Held | Kind::Writer)) {
                        let op = if *inc { BinOp::Add } else { BinOp::Sub };
                        let v =
                            ast_walk::binary(op, rt("held", vec![g.clone()], at), int(1, at), at);
                        out.push(Stmt::Expr(rt("set_held", vec![g.clone(), v], at)));
                        return Ok(());
                    }
                }
                self.expr(target)?;
            }
            Stmt::For {
                pattern,
                iter,
                body,
                ..
            } => {
                self.expr(iter)?;
                let mut names = Vec::new();
                bound(pattern, &mut names);
                self.scopes
                    .push(names.into_iter().map(|n| (n, Kind::Int)).collect());
                self.scoped(body)?;
                self.scopes.pop();
            }
            Stmt::If {
                cond, then, els, ..
            } => {
                self.expr(cond)?;
                self.scoped(then)?;
                if let Some(els) = els {
                    let mut after = Vec::new();
                    self.stmt((**els).clone(), &mut after)?;
                    **els = after.pop().unwrap();
                }
            }
            other => {
                match other {
                    Stmt::While { cond, .. } | Stmt::Guard { cond, .. } => self.expr(cond)?,
                    Stmt::Return { value: Some(v), .. } => self.expr(v)?,
                    _ => {}
                }
                blocks_mut(other, &mut |b| self.scoped(b))?;
            }
        }
        out.push(stmt);
        Ok(())
    }

    fn expr(&mut self, e: &mut Expr) -> Result<(), String> {
        let at = e.span;
        if let Some(inner) = deref(e) {
            if matches!(
                self.kind(inner),
                Some(Kind::Held | Kind::Reader | Kind::Writer)
            ) {
                *e = rt("held", vec![inner.clone()], at);
                return Ok(());
            }
            if let Some((base, m, [])) = unwrapped(inner).and_then(method) {
                let read = match (self.kind(base), m) {
                    (Some(Kind::Mutex), "lock") => Some("peek"),
                    (Some(Kind::RwLock), "read" | "write") => Some("rw_peek"),
                    (Some(Kind::Once), "get") => Some("once_get"),
                    _ => None,
                };
                if let Some(read) = read {
                    *e = rt(read, vec![base.clone()], at);
                    return Ok(());
                }
            }
        }
        if let Some((base, outer, [])) = method(e) {
            if matches!(outer, "unwrap" | "is_ok" | "is_err" | "is_some" | "is_none") {
                if let Some((obj, m, args)) = method(base) {
                    if let Some(kind) = self.kind(obj) {
                        let mut args = args.to_vec();
                        let obj = obj.clone();
                        let made = match (kind, m, args.len(), outer) {
                            (Kind::Thread, "join", 0, "unwrap") => {
                                Some(call(sync::JOIN, vec![obj], at))
                            }
                            (Kind::Sender, "send", 1, o)
                                if matches!(o, "unwrap" | "is_ok" | "is_err") =>
                            {
                                self.expr(&mut args[0])?;
                                args.insert(0, obj);
                                Some(outcome(o, "send_must", "send", args, at))
                            }
                            (Kind::Receiver, "recv", 0, "unwrap") => {
                                Some(rt("recv", vec![obj, ast_walk::boolean(true, at)], at))
                            }
                            (Kind::Receiver, "try_recv", 0, "unwrap") => {
                                Some(rt("recv", vec![obj, ast_walk::boolean(false, at)], at))
                            }
                            (Kind::Once, "set", 1, o)
                                if matches!(o, "unwrap" | "is_ok" | "is_err") =>
                            {
                                self.expr(&mut args[0])?;
                                args.insert(0, obj);
                                Some(outcome(o, "once_must", "once_set", args, at))
                            }
                            (Kind::Once, "get", 0, "unwrap") => Some(rt("once_get", vec![obj], at)),
                            (Kind::Once, "get", 0, "is_some") => {
                                Some(rt("once_has", vec![obj], at))
                            }
                            (Kind::Once, "get", 0, "is_none") => {
                                Some(not(rt("once_has", vec![obj], at), at))
                            }
                            (
                                Kind::Atomic | Kind::Flag,
                                "compare_exchange" | "compare_exchange_weak",
                                4,
                                o,
                            ) if matches!(o, "unwrap" | "is_ok" | "is_err") => {
                                self.need("Ordering", at)?;
                                order(&args[2], ANY)?;
                                order(&args[3], LOAD)?;
                                args.truncate(2);
                                for a in &mut args {
                                    self.expr(a)?;
                                    if kind == Kind::Flag {
                                        *a = rt("word", vec![a.clone()], at);
                                    }
                                }
                                args.insert(0, obj);
                                let r = outcome(o, "exchange_or_fail", "exchange", args, at);
                                Some(if kind == Kind::Flag && o == "unwrap" {
                                    rt("flag", vec![r], at)
                                } else {
                                    r
                                })
                            }
                            _ => None,
                        };
                        if let Some(made) = made {
                            *e = made;
                            return Ok(());
                        }
                    }
                }
            }
        }
        if let Some((base, m, args)) = method(e) {
            if let Some(kind @ (Kind::Atomic | Kind::Flag)) = self.kind(base) {
                self.need("Ordering", at)?;
                let mut args = args.to_vec();
                let (helper, allowed, count) = match (m, kind) {
                    ("load", _) => ("load", LOAD, 0),
                    ("store", _) => ("store", STORE, 1),
                    ("swap", _) => ("swap", ANY, 1),
                    ("fetch_add", Kind::Atomic) => ("add", ANY, 1),
                    ("fetch_sub", Kind::Atomic) => ("fetch_sub", ANY, 1),
                    ("fetch_max", Kind::Atomic) => ("fetch_max", ANY, 1),
                    ("fetch_min", Kind::Atomic) => ("fetch_min", ANY, 1),
                    _ => {
                        return Err(error(
                            at,
                            format!("`{m}` is not supported here in native mode"),
                        ))
                    }
                };
                if args.len() != count + 1 {
                    return Err(error(at, format!("wrong number of arguments for `{m}`")));
                }
                order(&args[count], allowed)?;
                args.truncate(count);
                for a in &mut args {
                    self.expr(a)?;
                    if kind == Kind::Flag {
                        *a = rt("word", vec![a.clone()], at);
                    }
                }
                args.insert(0, base.clone());
                let r = rt(helper, args, at);
                *e = if kind == Kind::Flag && helper != "store" {
                    rt("flag", vec![r], at)
                } else {
                    r
                };
                return Ok(());
            }
        }
        if let Some(kind) = self.kind(e) {
            if !matches!(kind, Kind::Int | Kind::Other) {
                return Err(error(
                    at,
                    format!(
                        "unsupported use of `{}` in native synchronization",
                        bare(e).unwrap()
                    ),
                ));
            }
        }
        if ast_walk::callee(e) == Some("spawn_with") {
            return Err(error(at, "bind the handle that spawn_with returns"));
        }
        if let E::Block(b) = &mut e.kind {
            return self.scoped(b);
        }
        ast_walk::children_mut(e, &mut |c| self.expr(c))
    }
}

fn outcome(outer: &str, must: &str, test: &str, args: Vec<Expr>, at: Span) -> Expr {
    match outer {
        "unwrap" => rt(must, args, at),
        "is_ok" => rt(test, args, at),
        _ => not(rt(test, args, at), at),
    }
}
