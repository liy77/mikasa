//! Calls, builtin methods and inlined closures of the value lowering.
use super::control::Dest;
use super::*;

const FLOAT_METHODS: &[&str] = &[
    "abs", "recip", "sqrt", "round", "floor", "ceil", "trunc", "sin", "cos", "atan", "log2", "ln",
    "log10", "exp2", "exp",
];

fn unit(at: Span) -> Val {
    (boolean(false, at), Ty::Unit)
}

fn unknown(name: &str, at: Span) -> String {
    error(at, format!("method `{name}` is not supported here"))
}

/// The result of a private operation.
fn sealed(name: &str) -> Option<Ty> {
    use super::super as c;
    use crate::native_ir::Scalar;
    use mikasa_syntax::rust_forms::statics;
    Some(match name {
        "native_math_to_bits64" | "native_math_to_bits32" => Ty::Int,
        "native_math_from_bits64" => Ty::Float,
        c::NATIVE_TEXT_PACK
        | c::NATIVE_FS_HOST_WINDOWS
        | c::NATIVE_FS_STATUS
        | c::NATIVE_FS_LIST
        | c::NATIVE_FS_WRITE
        | c::NATIVE_FS_NAMES_LEN
        | c::NATIVE_FS_OP
        | c::NATIVE_HOST_OP => Ty::Int,
        c::NATIVE_TEXT_UNPACK
        | c::NATIVE_TEXT_SLICE
        | c::NATIVE_TEXT_CUT
        | c::NATIVE_TEXT_FROM_BYTES
        | c::NATIVE_CSV_FROM_BYTES
        | c::NATIVE_TEXT_JOIN_BYTES
        | c::NATIVE_FS_READ
        | c::NATIVE_FS_NAMES_GET
        | c::NATIVE_HOST_TEXT => Ty::Str,
        statics::STORE => Ty::Unit,
        n if statics::arity(n).is_some() => Ty::Int,
        n => {
            let result = crate::native_ir::service::Op::named(n)
                .map(|op| op.result())
                .or_else(|| crate::native_time::signature(n).map(|s| s.1))
                .or_else(|| crate::native_sync::signature(n).map(|s| s.1))
                .or_else(|| {
                    crate::rust_only_concurrency::NativeAtomicOp::from_private(n)
                        .map(|op| op.signature().1)
                })?;
            match result {
                Scalar::Unit => Ty::Unit,
                Scalar::Str => Ty::Str,
                Scalar::Bool => Ty::Bool,
                Scalar::Int => Ty::Int,
                _ => return None,
            }
        }
    })
}

/// A closure about to be inlined.
struct Closure {
    params: Vec<String>,
    body: Expr,
}

/// The values `return` gives inside a closure body.
fn returned(body: &Expr) -> Option<Vec<Expr>> {
    let mut found = None::<Vec<Expr>>;
    let mut copy = super::control::as_block(body.clone());
    let _ = ast_walk::each_stmt_mut(&mut copy, &mut |s| {
        if let Stmt::Return { value, .. } = s {
            found.get_or_insert_with(Vec::new).extend(value.clone());
        }
        Ok(())
    });
    found
}

fn reads_stdin(e: &Expr) -> bool {
    match &e.kind {
        E::Path { segments } => segments.last().is_some_and(|n| n == "stdin"),
        E::Call { callee, .. } => reads_stdin(callee),
        E::Member { base, .. } => reads_stdin(base),
        _ => false,
    }
}

/// The `std::` paths the VM answers, and the helpers behind them.
fn std_path(path: &str) -> Option<(&'static str, usize)> {
    Some(match path {
        "std::process::exit" => ("__mk_std_exit", 1),
        "std::env::var" => ("__mk_rs_var", 1),
        "std::env::args" => ("__mk_rs_args", 0),
        "std::fs::read_to_string" => ("__mk_rs_read", 1),
        "std::fs::write" => ("__mk_rs_write", 2),
        "std::path::Path::new" => ("__mkv_Path", 1),
        "std::time::Duration::from_millis" => ("__mkv_Duration", 1),
        "std::time::SystemTime::now" => ("__mkv_Instant", 0),
        "std::thread::sleep" => ("sleep", 1),
        "std::io::Write::flush" => ("flush", 1),
        _ => return None,
    })
}

impl Lower {
    pub(super) fn invoke(
        &mut self,
        e: &Expr,
        callee: &Expr,
        args: &[Expr],
        turbofish: Option<&str>,
        want: Option<&Ty>,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let at = e.span;
        match &callee.kind {
            E::Ident(name) => self.invoke_named(e, name, args, want, out),
            E::Member {
                base,
                field: name,
                optional,
            } => {
                if name == "read_line" && reads_stdin(base) {
                    return self.read_line(args, at, out);
                }
                if *optional {
                    // As on the VM: `None` stays `None`, anything else takes the call.
                    let (v, ty) = self.expr(base, None, out)?;
                    if let Ty::Opt(inner) = &ty {
                        let inner = inner.settle();
                        let held = self.hold(v, &ty.settle(), out);
                        let local = self.fresh();
                        let mut moved = vec![];
                        let c = Closure {
                            params: vec![local.clone()],
                            body: method(ident(&local, at), name, args.to_vec(), at),
                        };
                        let whole = Ty::opt(inner);
                        let (got, got_ty) =
                            self.inline(&c, vec![(held.clone(), whole)], None, at, &mut moved)?;
                        let result = got_ty.settle();
                        if !matches!(result, Ty::Opt(_)) {
                            return Err(error(at, "`?.` needs a method that returns an Option"));
                        }
                        let slot = self.slot(&result, at, out);
                        self.store(slot.clone(), got, &result, &mut moved);
                        out.push(branch(field(held, "tag", at), block(moved, at), None, at));
                        return Ok((slot, result));
                    }
                }
                self.invoke_method(base, name, args, turbofish, want, at, out)
            }
            E::Path { segments } => {
                if let Some((target, arity)) = std_path(&segments.join("::")) {
                    if args.len() != arity {
                        return Err(error(
                            at,
                            format!("`{}` expects {arity} arguments", segments.join("::")),
                        ));
                    }
                    return self.std_call(target, args, at, out);
                }
                if let [owner, name] = segments.as_slice() {
                    if let Some(v) = self.construct(owner, name, args, want, at, out)? {
                        return Ok(v);
                    }
                    if owner == "Vec" && name == "new" && args.is_empty() {
                        let hint = turbofish
                            .and_then(|t| self.turbofish(t))
                            .map(Ty::vec)
                            .or_else(|| want.cloned());
                        return self.array(&[], hint.as_ref(), at, out);
                    }
                    if owner == "String" && name == "new" && args.is_empty() {
                        return Ok((text("", at), Ty::Str));
                    }
                    if owner == "String" && name == "from" && args.len() == 1 {
                        return Ok((self.expect(&args[0], &Ty::Str, out)?, Ty::Str));
                    }
                    let target = format!("{owner}_{name}");
                    if self.methods.contains(&(owner.clone(), name.clone())) {
                        return self.apply(&target, None, args, at, out);
                    }
                }
                self.passthrough(e, out)
            }
            _ => Err(error(at, "unsupported call target")),
        }
    }

    fn now_nanos(&mut self, at: Span) -> Expr {
        let ms = self.lib("__mk_std_now_ms", vec![], at);
        bin(BinOp::Mul, ms, int(1_000_000, at))
    }

    fn std_call(
        &mut self,
        target: &str,
        args: &[Expr],
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let handle = |me: &mut Self, name: &str, f: &str, v: Expr| {
            let ty = Ty::Rec(name.into());
            (me.build(&ty, vec![(f.into(), v)], at), ty)
        };
        Ok(match target {
            "__mkv_Path" => {
                let v = self.expect(&args[0], &Ty::Str, out)?;
                handle(self, target, "path", v)
            }
            "__mkv_Duration" => {
                let v = self.expect(&args[0], &Ty::Int, out)?;
                handle(
                    self,
                    target,
                    "nanos",
                    bin(BinOp::Mul, v, int(1_000_000, at)),
                )
            }
            "__mkv_Instant" => {
                let v = self.now_nanos(at);
                handle(self, target, "nanos", v)
            }
            "sleep" => {
                let ty = Ty::Rec("__mkv_Duration".into());
                let v = self.expect(&args[0], &ty, out)?;
                let v = self.hold(v, &ty, out);
                let ms = bin(BinOp::Div, field(v, "nanos", at), int(1_000_000, at));
                (self.lib("__mk_std_sleep_ms", vec![ms], at), Ty::Unit)
            }
            "flush" => {
                let ty = Ty::res(Ty::Unit, Ty::Str);
                (self.some(&ty, boolean(false, at)), ty)
            }
            _ => {
                self.used.insert(target.into());
                let mut sig = self.library[target].clone();
                if target == "__mk_rs_args" {
                    sig.result = Ty::vec(Ty::Str);
                }
                self.apply_sig(target, sig, None, args, at, out)?
            }
        })
    }

    fn handle_method(
        &mut self,
        owner: &str,
        v: Expr,
        name: &str,
        args: &[Expr],
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let nanos = field(v.clone(), "nanos", at);
        let since = |me: &mut Self, now: Expr, before: Expr| {
            let ty = Ty::res(Ty::Rec("__mkv_Duration".into()), Ty::Str);
            let gap = me.lib("__mk_rs_since", vec![now, before], at);
            let gap = me.build(&ty.inner(), vec![("nanos".into(), gap)], at);
            (me.some(&ty, gap), ty)
        };
        Ok(match (owner, name, args) {
            ("__mkv_Path", "exists" | "is_file" | "is_dir", []) => (
                self.lib(&format!("__mk_fs_{name}"), vec![field(v, "path", at)], at),
                Ty::Bool,
            ),
            ("__mkv_Instant", "duration_since", [other]) => {
                let ty = Ty::Rec(owner.into());
                let other = self.expect(other, &ty, out)?;
                let other = self.hold(other, &ty, out);
                since(self, nanos, field(other, "nanos", at))
            }
            ("__mkv_Instant", "elapsed", []) => {
                let now = self.now_nanos(at);
                since(self, now, nanos)
            }
            ("__mkv_Duration", "as_nanos", []) => (nanos, Ty::Int),
            ("__mkv_Duration", "as_micros", []) => {
                (bin(BinOp::Div, nanos, int(1_000, at)), Ty::Int)
            }
            ("__mkv_Duration", "as_millis", []) => {
                (bin(BinOp::Div, nanos, int(1_000_000, at)), Ty::Int)
            }
            ("__mkv_Duration", "as_secs", []) => {
                (bin(BinOp::Div, nanos, int(1_000_000_000, at)), Ty::Int)
            }
            _ => return Err(unknown(name, at)),
        })
    }

    /// `stdin().read_line(&mut line)` appends a line and counts its bytes.
    fn read_line(&mut self, args: &[Expr], at: Span, out: &mut Vec<Stmt>) -> Check<Val> {
        let line = self.lib("__mk_rs_line", vec![], at);
        let line = self.temp(line, &Ty::Str, false, out);
        if let [target] = args {
            let mut target = target;
            while let E::Unary { expr, .. } = &target.kind {
                target = expr;
            }
            let local = bare(target)
                .and_then(|n| self.local(n))
                .filter(|l| l.ty == Ty::Str && l.mutable)
                .ok_or_else(|| error(at, "`read_line` needs a mutable text variable"))?;
            let slot = ident(&local.name, at);
            out.push(assign(
                slot.clone(),
                bin(BinOp::Add, slot, line.clone()),
                at,
            ));
        }
        let ty = Ty::res(Ty::Int, Ty::Str);
        let count = method(line, "byte_len", vec![], at);
        Ok((self.some(&ty, count), ty))
    }

    fn turbofish(&self, raw: &str) -> Option<Ty> {
        let inner = raw.trim().strip_prefix('<')?.strip_suffix('>')?;
        let ty = self.ty(&expr::type_from_source(inner.trim()));
        (!ty.opaque() && !ty.open()).then_some(ty)
    }

    /// Keep a call this pass does not know for the later checker.
    fn passthrough(&mut self, e: &Expr, out: &mut Vec<Stmt>) -> Check<Val> {
        let mut e = e.clone();
        if let E::Call { callee, args, .. } = &mut e.kind {
            if let E::Member { base, .. } = &mut callee.kind {
                base.kind = self.expr(base, None, out)?.0.kind;
            }
            for arg in args.iter_mut() {
                let (v, ty) = self.expr(arg, None, out)?;
                if ty.composite() || matches!(&ty, Ty::Vec(t) if !matches!(**t, Ty::Int | Ty::Bool))
                {
                    return Err(error(arg.span, "this value cannot reach an unknown call"));
                }
                *arg = v;
            }
        }
        Ok((e, Ty::Opaque))
    }

    fn invoke_named(
        &mut self,
        e: &Expr,
        name: &str,
        args: &[Expr],
        want: Option<&Ty>,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let at = e.span;
        if self.local(name).is_some_and(|l| l.closure.is_some()) {
            let closure = self.closure(&ident(name, at))?;
            let list: Vec<_> = args.iter().map(|a| (a, None)).collect();
            let mut values = vec![];
            for (v, t) in self.operands(&list, out)? {
                let t = t.settle();
                let v = self.own(v, &t);
                values.push((self.pin(v, &t, out), t));
            }
            return self.inline(&closure, values, want, at, out);
        }
        match (name, args) {
            ("print" | "println" | "eprint" | "eprintln", _) => {
                let line = match args {
                    [] => return Ok((call(name, vec![], at), Ty::Unit)),
                    [one] => {
                        let (v, t) = self.expr(one, None, out)?;
                        match t {
                            Ty::Int | Ty::Bool | Ty::Str | Ty::Opaque => v,
                            t => self.show(v, &t.settle(), out)?,
                        }
                    }
                    _ => self.render(args, at, out)?,
                };
                return Ok((call(name, vec![line], at), Ty::Unit));
            }
            ("assert", [test, rest @ ..]) => {
                let mut list = vec![(test, Some(Ty::Bool))];
                list.extend(rest.iter().map(|a| (a, None)));
                let mut values = self.operands(&list, out)?.into_iter();
                let (c, t) = values.next().unwrap();
                let c = self.fit(c, &t, &Ty::Bool)?;
                let reason = match values.next() {
                    Some((v, t)) => self.show(v, &t.settle(), out)?,
                    None => text("assertion failed", at),
                };
                return Ok((self.lib(self.check, vec![c, reason], at), Ty::Unit));
            }
            ("panic" | "unreachable", _) => {
                let reason = if args.is_empty() {
                    text(&format!("{name}!"), at)
                } else {
                    self.render(args, at, out)?
                };
                return Ok((self.lib(self.stop, vec![reason], at), Ty::Unit));
            }
            ("Some" | "Ok" | "Err", [inner]) => return self.wrap(name, inner, want, at, out),
            ("vec", [one]) if matches!(one.kind, E::Array(_)) => {
                return self.expr(one, want, out);
            }
            ("drop", [one]) => {
                let (v, t) = self.expr(one, None, out)?;
                if t.opaque() {
                    return Ok((call(name, vec![v], at), Ty::Unit));
                }
                self.discard(v, &t, out);
                return Ok(unit(at));
            }
            _ => {}
        }
        if self.functions.contains_key(name) {
            return self.apply(name, None, args, at, out);
        }
        if name.starts_with("__mk_")
            && self.library.contains_key(name)
            && !self.functions.contains_key(name)
        {
            self.used.insert(name.into());
            let sig = self.library[name].clone();
            return self.apply_sig(name, sig, None, args, at, out);
        }
        let (v, _) = self.passthrough(e, out)?;
        Ok((v, sealed(name).unwrap_or(Ty::Opaque)))
    }

    fn discard(&mut self, v: Expr, ty: &Ty, out: &mut Vec<Stmt>) {
        if super::super::order::is_constant(&v) || bare(&v).is_some() {
            return;
        }
        if *ty == Ty::Unit {
            out.push(Stmt::Expr(v));
        } else {
            self.temp(v, &ty.settle(), false, out);
        }
    }

    /// The line `print` writes for several arguments.
    fn render(&mut self, args: &[Expr], at: Span, out: &mut Vec<Stmt>) -> Check<Expr> {
        let list: Vec<_> = args.iter().map(|a| (a, None)).collect();
        let values = self.operands(&list, out)?;
        let first = values[0].1.clone();
        let mut shown = vec![];
        for (v, t) in values {
            shown.push(self.show(v, &t.settle(), out)?);
        }
        if shown.len() == 1 {
            return Ok(shown.pop().unwrap());
        }
        if first == Ty::Str {
            let Some(format) = literal(&args[0]) else {
                return Err(error(at, "a format with arguments must be a literal"));
            };
            if format.contains('{') {
                let mut parts = vec![];
                let mut plain = String::new();
                let mut rest = shown.into_iter().skip(1);
                let mut chars = format.chars().peekable();
                while let Some(c) = chars.next() {
                    match c {
                        '{' | '}' if chars.peek() == Some(&c) => {
                            chars.next();
                            plain.push(c);
                        }
                        '{' => {
                            for n in chars.by_ref() {
                                if n == '}' {
                                    break;
                                }
                            }
                            parts.push(text(&std::mem::take(&mut plain), at));
                            parts.extend(rest.next());
                        }
                        other => plain.push(other),
                    }
                }
                parts.push(text(&plain, at));
                for left in rest {
                    self.discard(left, &Ty::Str, out);
                }
                return Ok(concat(parts, at));
            }
        }
        let mut parts = vec![];
        for (i, s) in shown.into_iter().enumerate() {
            if i > 0 {
                parts.push(text(" ", at));
            }
            parts.push(s);
        }
        Ok(concat(parts, at))
    }

    fn wrap(
        &mut self,
        name: &str,
        inner: &Expr,
        want: Option<&Ty>,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let (shape, hint) = match (name, want) {
            ("Some", Some(t @ Ty::Opt(x))) => (t.clone(), (**x).clone()),
            ("Ok", Some(t @ Ty::Res(x, _))) | ("Err", Some(t @ Ty::Res(_, x))) => {
                (t.clone(), (**x).clone())
            }
            ("Some", _) => (Ty::opt(Ty::Open), Ty::Open),
            _ => (Ty::res(Ty::Open, Ty::Open), Ty::Open),
        };
        self.teach(inner, &hint);
        let (v, t) = self.expr(inner, Some(&hint), out)?;
        let t = if hint.open() {
            hint.fill(&t)
        } else {
            self.fit(v.clone(), &t, &hint)?;
            hint
        };
        if !self.storable(&t.settle()) {
            return Err(error(at, "unsupported payload"));
        }
        let ty = match name {
            "Some" => Ty::opt(t),
            "Ok" => Ty::res(t, shape.failure()),
            _ => Ty::res(shape.inner(), t),
        };
        let built = if name == "Err" {
            self.err(&ty.settle(), v)
        } else {
            self.some(&ty.settle(), v)
        };
        Ok((built, ty))
    }

    fn apply(
        &mut self,
        name: &str,
        receiver: Option<Val>,
        args: &[Expr],
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let sig = self.functions[name].clone();
        if sig.target.starts_with("__mk_") && self.library.contains_key(&sig.target) {
            self.used.insert(sig.target.clone());
        }
        if let (None, [first, rest @ ..], true) = (&receiver, args, self.writebacks.contains(name))
        {
            if !self.writable(first) {
                let held = self.expr(first, None, out)?;
                return self.change_through(name, first, held, rest, at, out);
            }
        }
        self.apply_sig(name, sig, receiver, args, at, out)
    }

    fn writable(&self, e: &Expr) -> bool {
        bare(e)
            .and_then(|n| self.local(n))
            .is_some_and(|l| l.mutable)
    }

    fn change_through(
        &mut self,
        name: &str,
        base: &Expr,
        held: Val,
        args: &[Expr],
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let ty = held.1.clone();
        if !matches!(ty, Ty::Rec(_)) {
            return self.apply_sig(
                name,
                self.functions[name].clone(),
                Some(held),
                args,
                at,
                out,
            );
        }
        let sig = self.functions[name].clone();
        let mut done = unit(at);
        self.through_record(base, held, at, out, &mut |me, local, out| {
            let (r, t) =
                me.apply_sig(name, sig.clone(), Some((local, ty.clone())), args, at, out)?;
            if t == Ty::Unit {
                me.discard(r, &t, out);
            } else {
                let t = t.settle();
                done = (me.temp(r, &t, matches!(t, Ty::Vec(_)), out), t);
            }
            Ok(())
        })?;
        Ok(done)
    }

    fn apply_sig(
        &mut self,
        name: &str,
        sig: Sig,
        receiver: Option<Val>,
        args: &[Expr],
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let skip = usize::from(receiver.is_some());
        if sig.params.len() != args.len() + skip {
            return Err(error(
                at,
                format!(
                    "`{name}` expects {} arguments, got {}",
                    sig.params.len() - skip.min(sig.params.len()),
                    args.len()
                ),
            ));
        }
        let mut list = vec![];
        for (a, (t, _)) in args.iter().zip(&sig.params[skip..]) {
            self.teach(a, t);
            list.push((a, Some(t.clone())));
        }
        let mut done = vec![];
        if let Some(r) = receiver {
            done.push((r, vec![]));
        }
        for (i, (a, want)) in list.into_iter().enumerate() {
            let mut moved = vec![];
            let how = sig.params[i + skip].1;
            let v = self.expr(a, want.as_ref(), &mut moved)?;
            if how == Pass::Exclusive && bare(&v.0).is_none() {
                return Err(error(a.span, "a mutable borrow needs a local"));
            }
            done.push((v, moved));
        }
        // Borrowed places stay where they are.
        let places: Vec<Option<Expr>> = done
            .iter()
            .zip(&sig.params)
            .enumerate()
            .map(|(i, (((v, _), _), (_, how)))| {
                let keeps = *how == Pass::Exclusive
                    || i == 0 && self.writebacks.contains(&sig.target) && bare(v).is_some();
                keeps.then(|| v.clone())
            })
            .collect();
        let values = self.order(done, out);
        let mut passed = vec![];
        for (i, (((mut v, t), (want, how)), place)) in
            values.into_iter().zip(&sig.params).zip(places).enumerate()
        {
            if want.open() && !t.open() {
                self.learned.teach(&format!("{name}#{i}"), &t);
            }
            if let Some(p) = place {
                v = p;
            } else if !want.open() {
                v = self.fit(v, &t, want)?;
            }
            passed.push(match (how, want) {
                (Pass::Value, w) => {
                    let w = if w.open() { t.settle() } else { w.clone() };
                    self.own(v, &w)
                }
                (Pass::Shared, Ty::Opaque) => v,
                (Pass::Shared, w) => {
                    let v = self.hold(v, w, out);
                    borrow(v, false)
                }
                (Pass::Exclusive, _) => borrow(v, true),
            });
        }
        let result = if sig.guessed && sig.result == Ty::Unit {
            Ty::Opaque
        } else if sig.result.open() && self.last {
            sig.result.settle()
        } else {
            sig.result
        };
        Ok((call(&sig.target, passed, at), result))
    }

    // ------------------------------------------------------------ closures

    fn closure(&self, e: &Expr) -> Check<Closure> {
        let at = e.span;
        if let E::Closure { params, body } = &e.kind {
            return Ok(Closure {
                params: params.clone(),
                body: (**body).clone(),
            });
        }
        if let Some(name) = bare(e) {
            if let Some(local) = self.local(name) {
                if let Some((params, body)) = &local.closure {
                    return Ok(Closure {
                        params: params.clone(),
                        body: body.clone(),
                    });
                }
            } else if let Some(sig) = self.functions.get(name) {
                let params: Vec<String> = (0..sig.params.len())
                    .map(|i| format!("__mkv_arg{i}"))
                    .collect();
                let args = params.iter().map(|p| ident(p, at)).collect();
                return Ok(Closure {
                    params,
                    body: call(name, args, at),
                });
            }
        }
        Err(error(at, "expected a closure"))
    }

    fn enter(&mut self, c: &Closure, args: Vec<Val>, at: Span, out: &mut Vec<Stmt>) -> Check<()> {
        if self.inlined > 8 {
            return Err(error(at, "closures nest too deeply"));
        }
        if c.params.len() < args.len() && !(c.params.is_empty() && args.len() == 1) {
            return Err(error(at, "this closure takes fewer arguments"));
        }
        if c.params.len() > args.len() {
            return Err(error(at, "this closure takes more arguments"));
        }
        self.scopes.push(HashMap::new());
        self.inlined += 1;
        for (p, (v, t)) in c.params.iter().zip(args) {
            let vector = matches!(t, Ty::Vec(_));
            let v = self.own(v, &t);
            let bound = self.bind_local(p, &t, vector, String::new());
            let declared = self.lane_type(&t);
            out.push(bind(&bound, Some(declared), v, vector, at));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.inlined -= 1;
        self.scopes.pop();
    }

    fn inline(
        &mut self,
        c: &Closure,
        args: Vec<Val>,
        want: Option<&Ty>,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let Some(values) = returned(&c.body) else {
            self.enter(c, args, at, out)?;
            let done = self.expr(&c.body, want, out);
            self.leave();
            return done;
        };
        let mut ty = want.cloned().unwrap_or(Ty::Open);
        if ty.open() {
            ty = ty.fill(&self.peek_closure(
                c,
                args.iter().map(|a| a.1.clone()).collect(),
                None,
                at,
            )?);
        }
        self.enter(c, args, at, out)?;
        let (dest, result) = if ty == Ty::Unit || values.is_empty() && ty == Ty::Open {
            (Dest::Drop, unit(at))
        } else {
            let ty = ty.settle();
            let slot = self.slot(&ty, at, out);
            (Dest::Slot(slot.clone(), ty.clone()), (slot, ty))
        };
        let done = self.once(c, &dest, at, out);
        self.leave();
        done?;
        Ok(result)
    }

    /// Run a closure body that returns early in a loop of one turn.
    fn once(&mut self, c: &Closure, dest: &Dest, at: Span, out: &mut Vec<Stmt>) -> Check<()> {
        let outer = (
            self.exit.replace(dest.clone()),
            std::mem::take(&mut self.loops),
        );
        let mut body = vec![];
        let done = self.deliver(c.body.clone(), dest, &mut body);
        (self.exit, self.loops) = outer;
        done?;
        body.push(Stmt::Break { span: at });
        out.push(Stmt::Loop {
            body: block(body, at),
            span: at,
        });
        Ok(())
    }

    fn inline_test(&mut self, c: &Closure, arg: Val, at: Span, out: &mut Vec<Stmt>) -> Check<Expr> {
        let (v, t) = self.inline(c, vec![arg], Some(&Ty::Bool), at, out)?;
        self.fit(v, &t, &Ty::Bool)
    }

    fn peek_closure(
        &mut self,
        c: &Closure,
        args: Vec<Ty>,
        want: Option<&Ty>,
        at: Span,
    ) -> Check<Ty> {
        let taken = self.taken.clone();
        let mut scratch = vec![];
        let args = args.into_iter().map(|t| (self.zero(&t, at), t)).collect();
        self.enter(c, args, at, &mut scratch)?;
        let outer = (
            self.exit.replace(Dest::Drop),
            std::mem::take(&mut self.loops),
            self.seen.replace(Ty::Open),
        );
        let mut ty = self.peek(&c.body, want);
        let seen = self.seen.take().unwrap_or(Ty::Open);
        (self.exit, self.loops, self.seen) = outer;
        if seen != Ty::Open {
            ty = if ty == Ty::Unit || ty.opaque() {
                seen
            } else {
                ty.fill(&seen)
            };
        }
        for v in returned(&c.body).unwrap_or_default() {
            if !ty.open() && !ty.opaque() && ty != Ty::Unit {
                break;
            }
            let found = self.peek_arm(&v, want);
            if found != Ty::Unit {
                ty = if ty == Ty::Unit {
                    found
                } else {
                    ty.fill(&found)
                };
            }
        }
        self.leave();
        self.taken = taken;
        Ok(ty)
    }

    // ------------------------------------------------------------ methods

    #[allow(clippy::too_many_arguments)]
    fn invoke_method(
        &mut self,
        base: &Expr,
        name: &str,
        args: &[Expr],
        turbofish: Option<&str>,
        want: Option<&Ty>,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        // What the context says about the receiver.
        let hint = match (name, want) {
            (
                "unwrap" | "expect" | "unwrap_or" | "unwrap_or_default" | "unwrap_or_else",
                Some(t),
            ) => Some(Ty::res(t.clone(), Ty::Open)),
            ("ok", Some(Ty::Opt(t))) => Some(Ty::res((**t).clone(), Ty::Open)),
            _ => None,
        };
        let mut hint = hint;
        if let ("unwrap_or", [other]) = (name, args) {
            if hint.is_none() && open_form(base) {
                let t = self.peek(other, None);
                hint = Some(Ty::res(t, Ty::Open));
            }
        }
        let (v, ty) = match &hint {
            Some(h) if open_form(base) => {
                let h = if bare(base) == Some("None") {
                    Ty::opt(h.inner())
                } else {
                    h.clone()
                };
                self.expr(base, Some(&h), out)?
            }
            Some(h)
                if ast_walk::callee(base).is_none()
                    && method_call(base).is_some_and(|(_, m, _)| m == "parse") =>
            {
                self.expr(base, Some(h), out)?
            }
            _ => self.expr(base, None, out)?,
        };
        if let Ty::Rec(owner) = &ty {
            if owner.starts_with("__mkv_") && !matches!(name, "clone" | "to_string") {
                let v = self.hold(v, &ty, out);
                return self.handle_method(owner, v, name, args, at, out);
            }
        }
        if let Ty::Rec(owner) | Ty::Enum(owner) = &ty {
            if self.methods.contains(&(owner.clone(), name.to_owned())) {
                let target = format!("{owner}_{name}");
                if self.writebacks.contains(&target) && !self.writable(base) {
                    return self.change_through(&target, base, (v, ty), args, at, out);
                }
                return self.apply(&target, Some((v, ty)), args, at, out);
            }
        }
        if ty.opaque() {
            let e = method(base.clone(), name, args.to_vec(), at);
            return self.passthrough(&e, out);
        }
        let open = ty.clone();
        let ty = ty.settle();
        // The checker behind this pass takes no method call on a field.
        let v = if ty.scalar() && matches!(v.kind, E::Member { .. }) && name != "clone" {
            self.temp(v, &ty, false, out)
        } else {
            v
        };
        match (name, args) {
            ("to_string", []) => return Ok((self.show(v, &ty, out)?, Ty::Str)),
            ("clone", []) => {
                return Ok(match &ty {
                    Ty::Vec(item) if bare(&v).is_some() => (self.copy(v, item), open),
                    _ => (v, open),
                })
            }
            _ => {}
        }
        match &ty {
            Ty::Int => match (name, args) {
                ("abs", []) => Ok((method(v, name, vec![], at), Ty::Int)),
                ("to_float", []) => Ok((method(v, name, vec![], at), Ty::Float)),
                _ => Err(unknown(name, at)),
            },
            Ty::Float => match (name, args) {
                ("is_nan" | "is_infinite" | "is_finite", []) => {
                    Ok((method(v, name, vec![], at), Ty::Bool))
                }
                (m, []) if FLOAT_METHODS.contains(&m) => {
                    Ok((method(v, name, vec![], at), Ty::Float))
                }
                _ => Err(unknown(name, at)),
            },
            Ty::Str => self.text_method(v, name, args, turbofish, want, at, out),
            Ty::Vec(item) => {
                let item = (**item).clone();
                self.vector_method(base, v, item, name, args, want, at, out)
            }
            Ty::Opt(_) | Ty::Res(..) => self.wrapped_method(v, ty, name, args, want, at, out),
            _ => Err(unknown(name, at)),
        }
    }

    /// The arguments after a receiver that was already lowered.
    fn after(
        &mut self,
        v: Expr,
        ty: &Ty,
        args: &[Expr],
        wants: &[Ty],
        out: &mut Vec<Stmt>,
    ) -> Check<Vec<Expr>> {
        let mut done = vec![((v, ty.clone()), vec![])];
        for (a, w) in args.iter().zip(wants) {
            let mut moved = vec![];
            let x = self.expect(a, w, &mut moved)?;
            done.push(((x, w.clone()), moved));
        }
        Ok(self.order(done, out).into_iter().map(|(v, _)| v).collect())
    }

    #[allow(clippy::too_many_arguments)]
    fn text_method(
        &mut self,
        v: Expr,
        name: &str,
        args: &[Expr],
        turbofish: Option<&str>,
        want: Option<&Ty>,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        use Ty::{Bool, Float, Int, Str};
        let texts = || Ty::vec(Ty::Str);
        let (helper, wants, result): (&str, Vec<Ty>, Ty) = match (name, args.len()) {
            ("byte_len", 0) => return Ok((method(v, name, vec![], at), Int)),
            ("byte_at", 1) => {
                let mut all = self.after(v, &Str, args, &[Int], out)?;
                let i = all.pop().unwrap();
                return Ok((method(all.pop().unwrap(), name, vec![i], at), Int));
            }
            ("parse", 0) => {
                let target = match turbofish {
                    Some(raw) => Some(
                        self.turbofish(raw)
                            .ok_or_else(|| error(at, "unsupported parse target"))?,
                    ),
                    None => match want {
                        Some(Ty::Res(t, _)) if **t == Float => Some(Float),
                        _ => None,
                    },
                };
                // Untyped, a literal with a fraction reads as a float.
                let target = target.or_else(|| {
                    let t = literal(&v)?;
                    let t = t.trim();
                    (t.parse::<i64>().is_err() && t.parse::<f64>().is_ok()).then_some(Float)
                });
                return Ok(match target {
                    None | Some(Int) => (self.lib("__mk_parse", vec![v], at), Ty::res(Int, Str)),
                    Some(Float) => (
                        self.lib("__mk_parse_float", vec![v], at),
                        Ty::res(Float, Str),
                    ),
                    _ => return Err(error(at, "unsupported parse target")),
                });
            }
            ("len" | "count", 0) => ("__mk_count", vec![], Int),
            ("is_empty", 0) => ("__mk_empty", vec![], Bool),
            ("trim", 0) => ("__mk_trim", vec![], Str),
            ("trim_start", 0) => ("__mk_trim_start", vec![], Str),
            ("trim_end", 0) => ("__mk_trim_end", vec![], Str),
            ("to_lowercase", 0) => ("__mk_lower", vec![], Str),
            ("to_uppercase", 0) => ("__mk_upper", vec![], Str),
            ("contains", 1) => ("__mk_contains", vec![Str], Bool),
            ("starts_with", 1) => ("__mk_starts_with", vec![Str], Bool),
            ("ends_with", 1) => ("__mk_ends_with", vec![Str], Bool),
            ("find", 1) => ("__mk_find", vec![Str], Int),
            ("replace", 2) => ("__mk_replace", vec![Str, Str], Str),
            ("slice", 2) => ("__mk_slice", vec![Int, Int], Str),
            ("slice", 1) => ("__mk_rest", vec![Int], Str),
            ("char_at", 1) => ("__mk_char_at", vec![Int], Str),
            ("split", 1) => ("__mk_split", vec![Str], texts()),
            ("split", 0) | ("chars", 0) => ("__mk_chars", vec![], texts()),
            ("lines", 0) => ("__mk_lines", vec![], texts()),
            _ => return Err(unknown(name, at)),
        };
        let all = self.after(v, &Str, args, &wants, out)?;
        Ok((self.lib(helper, all, at), result))
    }

    /// A mutable local that holds a value of type `ty`.
    fn slot(&mut self, ty: &Ty, at: Span, out: &mut Vec<Stmt>) -> Expr {
        let zero = self.zero(ty, at);
        self.temp(zero, ty, true, out)
    }

    #[allow(clippy::too_many_arguments)]
    fn vector_method(
        &mut self,
        base: &Expr,
        v: Expr,
        item: Ty,
        name: &str,
        args: &[Expr],
        want: Option<&Ty>,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let ty = Ty::vec(item.clone());
        let width = self.lanes(&item);
        let family = match item {
            Ty::Int => Some("__mk_vec"),
            Ty::Bool => Some("__mk_bools"),
            Ty::Str => Some("__mk_texts"),
            _ => None,
        };
        let plain = if item == Ty::Bool {
            "__mk_bools"
        } else if width == 1 {
            "__mk"
        } else {
            "__mk_lanes"
        };
        let mutates = matches!(
            name,
            "push" | "pop" | "next" | "clear" | "truncate" | "map_put"
        );
        if mutates && matches!(base.kind, E::Member { .. } | E::Index { .. }) {
            let mut done = unit(at);
            self.through(base, at, out, &mut |me, local, out| {
                let (r, t) = me.vector_method(
                    &local,
                    local.clone(),
                    item.clone(),
                    name,
                    args,
                    want,
                    at,
                    out,
                )?;
                if t == Ty::Unit {
                    me.discard(r, &t, out);
                } else {
                    done = (r, t);
                }
                Ok(())
            })?;
            return Ok(done);
        }
        if mutates {
            if let Some(local) = bare(base).and_then(|n| self.local(n)) {
                if !local.mutable {
                    return Err(error(at, "cannot change a shared vector"));
                }
            }
        }
        let v = self.hold(v, &ty, out);
        let shared = borrow(v.clone(), false);
        let exclusive = borrow(v.clone(), true);
        let lanes = |mut all: Vec<Expr>| {
            if width > 1 {
                all.push(int(width, at));
            }
            all
        };
        match (name, args) {
            ("len" | "count", []) => Ok((self.count(v, &item), Ty::Int)),
            ("is_empty", []) => Ok((method(v, name, vec![], at), Ty::Bool)),
            ("iter" | "copied" | "cloned" | "collect", []) => Ok((v, ty)),
            ("into_iter", []) => Ok((self.copy(v, &item), ty)),
            ("rev" | "reversed", []) => Ok((
                self.lib(&format!("{plain}_reversed"), lanes(vec![shared]), at),
                ty,
            )),
            ("take" | "skip", [_]) => {
                let mut all = self.after(v, &ty, args, &[Ty::Int], out)?;
                all[0] = borrow(all[0].clone(), false);
                Ok((self.lib(&format!("{plain}_{name}"), lanes(all), at), ty))
            }
            ("sorted", []) => {
                let helper = match item {
                    Ty::Int => "__mk_vec_sorted",
                    Ty::Bool => "__mk_bools_sorted",
                    Ty::Str => "__mk_sorted",
                    Ty::Float => "__mk_floats_sorted",
                    _ => {
                        let texts = Ty::vec(Ty::Str);
                        let keys = self.slot(&texts, at, out);
                        let counter = self.fresh();
                        let mut body = vec![];
                        let x = self.element(&v, &item, ident(&counter, at), false, &mut body);
                        let shown = self.show(x, &item, &mut body)?;
                        self.append(&keys, &Ty::Str, shown, &mut body);
                        out.push(each(&counter, self.count(v, &item), body));
                        let args = vec![shared, borrow(keys, false), int(width, at)];
                        return Ok((self.lib("__mk_sorted_by", args, at), ty));
                    }
                };
                Ok((self.lib(helper, vec![shared], at), ty))
            }
            ("map_has", [_]) | ("map_get_or" | "map_put", [_, _]) => {
                let Ty::Tup(pair) = &item else {
                    return Err(unknown(name, at));
                };
                if pair.len() != 2 || !pair.iter().all(|t| matches!(t, Ty::Int | Ty::Bool)) {
                    return Err(error(at, "map lanes require int or bool"));
                }
                let mut all = self.after(v, &ty, args, pair, out)?;
                let v = all.remove(0);
                let mut lanes = vec![];
                for (x, t) in all.into_iter().zip(pair) {
                    self.encode(t, x, &mut lanes);
                }
                let key = self.hold(lanes[0].clone(), &Ty::Int, out);
                let found = self.lib(
                    "__mk_map_find",
                    vec![borrow(v.clone(), false), key.clone()],
                    at,
                );
                let present = bin(BinOp::Ge, found, int(0, at));
                let typed = |raw: Expr| {
                    if pair[1] == Ty::Bool {
                        bin(BinOp::Ne, raw, int(0, at))
                    } else {
                        raw
                    }
                };
                Ok(match name {
                    "map_has" => (present, Ty::Bool),
                    "map_get_or" => {
                        let args = vec![borrow(v, false), key, lanes[1].clone()];
                        (typed(self.lib("__mk_map_get", args, at)), pair[1].clone())
                    }
                    _ => {
                        let room = bin(
                            BinOp::Lt,
                            length(v.clone()),
                            int(2 * crate::native_ir::MAP_MAX_ENTRIES, at),
                        );
                        let fits = self.temp(bin(BinOp::Or, present, room), &Ty::Bool, false, out);
                        let args = vec![borrow(v, true), key, lanes[1].clone()];
                        out.push(Stmt::Expr(self.lib("__mk_map_put", args, at)));
                        (fits, Ty::Bool)
                    }
                })
            }
            ("sum", []) => match item {
                Ty::Int => Ok((self.lib("__mk_vec_sum", vec![shared], at), Ty::Int)),
                Ty::Float => Ok((self.lib("__mk_floats_sum", vec![shared], at), Ty::Float)),
                _ => Err(unknown(name, at)),
            },
            ("join", [] | [_]) => {
                let mut all = self.after(v, &ty, args, &[Ty::Str], out)?;
                all[0] = borrow(all[0].clone(), false);
                if all.len() == 1 {
                    all.push(text("", at));
                }
                let joiner = self.joiner(&item)?;
                Ok((call(&joiner, all, at), Ty::Str))
            }
            ("clear", []) => Ok((method(v, name, vec![], at), Ty::Unit)),
            ("truncate", [n]) => {
                let mut n = self.expect(n, &Ty::Int, out)?;
                if width > 1 {
                    n = bin(BinOp::Mul, n, int(width, at));
                }
                Ok((method(v, name, vec![n], at), Ty::Unit))
            }
            ("push", [x]) => {
                let hinted = bare(base)
                    .and_then(|n| self.local(n))
                    .is_some_and(|l| !l.hint.is_empty());
                let x = if hinted {
                    let (x, t) = self.expr(x, None, out)?;
                    self.teach(base, &Ty::vec(t.clone()));
                    if t.fill(&item) != item && !self.last {
                        return Ok(unit(at));
                    }
                    self.fit(x, &t, &item)?
                } else {
                    self.expect(x, &item, out)?
                };
                self.append(&v, &item, x, out);
                Ok(unit(at))
            }
            ("first" | "last" | "pop" | "next", []) => {
                let result = Ty::opt(item.clone());
                if let (Some(f), false) = (family, mutates) {
                    return Ok((self.lib(&format!("{f}_{name}"), vec![shared], at), result));
                }
                let slot = self.slot(&result, at, out);
                let mut body = vec![];
                let i = if matches!(name, "first" | "next") {
                    int(0, at)
                } else {
                    bin(BinOp::Sub, self.count(v.clone(), &item), int(1, at))
                };
                let got = self.element(&v, &item, i, false, &mut body);
                let got = self.some(&result, got);
                body.push(assign(slot.clone(), got, at));
                match name {
                    "pop" => {
                        let left = bin(BinOp::Sub, length(v.clone()), int(width, at));
                        body.push(Stmt::Expr(method(v.clone(), "truncate", vec![left], at)));
                    }
                    "next" if item == Ty::Bool => body.push(Stmt::Expr(self.lib(
                        "__mk_bools_shift",
                        vec![exclusive],
                        at,
                    ))),
                    "next" => body.push(Stmt::Expr(self.lib(
                        "__mk_lanes_shift",
                        vec![exclusive, int(width, at)],
                        at,
                    ))),
                    _ => {}
                }
                out.push(branch(
                    bin(BinOp::Gt, length(v), int(0, at)),
                    block(body, at),
                    None,
                    at,
                ));
                Ok((slot, result))
            }
            ("map" | "filter" | "for_each" | "any" | "all" | "find", [f]) => {
                let c = self.closure(f)?;
                let v = self.snapshot(v, &item, &c, out);
                let counter = self.fresh();
                let count = self.count(v.clone(), &item);
                let mut body = vec![];
                let x = self.element(&v, &item, ident(&counter, at), false, &mut body);
                let x = self.hold(x, &item, &mut body);
                let arg = (x.clone(), item.clone());
                let stop = Stmt::Break { span: at };
                let (slot, result) = match name {
                    "map" => {
                        let hint = match want {
                            Some(Ty::Vec(t)) => Some((**t).clone()),
                            _ => None,
                        };
                        let made = self
                            .peek_closure(&c, vec![item.clone()], hint.as_ref(), at)?
                            .fill(hint.as_ref().unwrap_or(&Ty::Open))
                            .settle();
                        if !self.storable(&made) {
                            return Err(error(at, "unsupported result of `map`"));
                        }
                        let result = Ty::vec(made.clone());
                        let slot = self.slot(&result, at, out);
                        let (y, t) = self.inline(&c, vec![arg], Some(&made), at, &mut body)?;
                        let y = self.fit(y, &t, &made)?;
                        self.append(&slot, &made, y, &mut body);
                        (slot, result)
                    }
                    "filter" => {
                        let slot = self.slot(&ty, at, out);
                        let test = self.inline_test(&c, arg, at, &mut body)?;
                        let mut keep = vec![];
                        self.append(&slot, &item, x, &mut keep);
                        body.push(branch(test, block(keep, at), None, at));
                        (slot, ty)
                    }
                    "for_each" => {
                        self.enter(&c, vec![arg], at, &mut body)?;
                        let done = if returned(&c.body).is_some() {
                            self.once(&c, &Dest::Drop, at, &mut body)
                        } else {
                            self.statement(c.body.clone(), &mut body)
                        };
                        self.leave();
                        done?;
                        out.push(each(&counter, count, body));
                        return Ok(unit(at));
                    }
                    "any" | "all" => {
                        let any = name == "any";
                        let slot = self.temp(boolean(!any, at), &Ty::Bool, true, out);
                        let mut test = self.inline_test(&c, arg, at, &mut body)?;
                        if !any {
                            test = not(test, at);
                        }
                        let hit = vec![assign(slot.clone(), boolean(any, at), at), stop];
                        body.push(branch(test, block(hit, at), None, at));
                        (slot, Ty::Bool)
                    }
                    _ => {
                        let result = Ty::opt(item.clone());
                        let slot = self.slot(&result, at, out);
                        let test = self.inline_test(&c, arg, at, &mut body)?;
                        let hit = vec![assign(slot.clone(), self.some(&result, x), at), stop];
                        body.push(branch(test, block(hit, at), None, at));
                        (slot, result)
                    }
                };
                out.push(each(&counter, count, body));
                Ok((slot, result))
            }
            ("reduce", [start, f]) => {
                let c = self.closure(f)?;
                let (init, t) = self.expr(start, want, out)?;
                let t = t.settle();
                if !self.storable(&t) {
                    return Err(error(at, "unsupported accumulator of `reduce`"));
                }
                let init = self.own(init, &t);
                let slot = self.temp(init, &t, true, out);
                let v = self.snapshot(v, &item, &c, out);
                let counter = self.fresh();
                let count = self.count(v.clone(), &item);
                let mut body = vec![];
                let x = self.element(&v, &item, ident(&counter, at), false, &mut body);
                self.enter(
                    &c,
                    vec![(slot.clone(), t.clone()), (x, item)],
                    at,
                    &mut body,
                )?;
                let dest = Dest::Slot(slot.clone(), t.clone());
                let done = if returned(&c.body).is_some() {
                    self.once(&c, &dest, at, &mut body)
                } else {
                    self.scoped_into(super::control::as_block(c.body.clone()), &dest)
                        .map(|b| body.extend(b.stmts))
                };
                self.leave();
                done?;
                out.push(each(&counter, count, body));
                Ok((slot, t))
            }
            _ => Err(unknown(name, at)),
        }
    }

    /// Adapters walk the elements present when they started.
    fn snapshot(&mut self, v: Expr, item: &Ty, c: &Closure, out: &mut Vec<Stmt>) -> Expr {
        let Some(name) = bare(&v) else { return v };
        if name.starts_with("__mkv") || !ast_walk::any(&c.body, &|x| bare(x) == Some(name)) {
            return v;
        }
        let copy = self.copy(v, item);
        self.temp(copy, &Ty::vec(item.clone()), true, out)
    }

    #[allow(clippy::too_many_arguments)]
    fn wrapped_method(
        &mut self,
        v: Expr,
        ty: Ty,
        name: &str,
        args: &[Expr],
        want: Option<&Ty>,
        at: Span,
        out: &mut Vec<Stmt>,
    ) -> Check<Val> {
        let option = matches!(ty, Ty::Opt(_));
        let inner = ty.inner();
        let v = self.hold(v, &ty, out);
        let tag = field(v.clone(), "tag", at);
        let value = self.get(v.clone(), "v", &inner);
        let failure = self.get(v.clone(), "e", &ty.failure());
        match (name, args) {
            ("is_some", []) if option => Ok((tag, Ty::Bool)),
            ("is_none", []) if option => Ok((not(tag, at), Ty::Bool)),
            ("is_ok", []) if !option => Ok((tag, Ty::Bool)),
            ("is_err", []) if !option => Ok((not(tag, at), Ty::Bool)),
            ("unwrap", []) | ("expect", [_]) => {
                if let [message] = args {
                    let (m, t) = self.expr(message, None, out)?;
                    if !t.opaque() {
                        self.discard(m, &t, out);
                    }
                }
                let reason = if option {
                    "unwrap em `None` de Option"
                } else {
                    "unwrap em `Err` de Result"
                };
                let stop = self.lib(self.check, vec![tag, text(reason, at)], at);
                out.push(Stmt::Expr(stop));
                Ok((value, inner))
            }
            ("unwrap_or", [other]) => {
                let other = self.expect(other, &inner, out)?;
                let other = self.own(other, &inner);
                let slot = self.temp(other, &inner, true, out);
                let mut hit = vec![];
                self.store(slot.clone(), value, &inner, &mut hit);
                out.push(branch(tag, block(hit, at), None, at));
                Ok((slot, inner))
            }
            ("unwrap_or_default", []) => {
                if inner != Ty::Str {
                    return Err(error(
                        at,
                        "`unwrap_or_default` falls back to empty text; use `unwrap_or`",
                    ));
                }
                Ok((value, inner))
            }
            ("ok", []) => {
                if option {
                    return Ok((v, ty));
                }
                let result = Ty::opt(inner);
                let made = self.build(&result, vec![("tag".into(), tag), ("v".into(), value)], at);
                Ok((made, result))
            }
            ("map" | "and_then", [f]) => {
                let c = self.closure(f)?;
                let hint = match (name, want) {
                    ("map", Some(t)) if t.wrapped() => Some(t.inner()),
                    ("and_then", t) => t.cloned(),
                    _ => None,
                };
                let mut made = self.peek_closure(&c, vec![inner.clone()], hint.as_ref(), at)?;
                if let Some(h) = &hint {
                    made = made.fill(h);
                }
                let result = if name == "map" {
                    let made = made.settle();
                    if !self.storable(&made) {
                        return Err(error(at, "unsupported result of `map`"));
                    }
                    if option {
                        Ty::opt(made)
                    } else {
                        Ty::res(made, ty.failure())
                    }
                } else {
                    if std::mem::discriminant(&made) != std::mem::discriminant(&ty) {
                        return Err(error(at, "`and_then` must return the same kind of value"));
                    }
                    let made = if option {
                        made.settle()
                    } else {
                        made.fill(&Ty::res(Ty::Open, ty.failure())).settle()
                    };
                    if !option && made.failure() != ty.failure() {
                        return Err(error(at, "`and_then` needs the same error type"));
                    }
                    made
                };
                let start = if option {
                    self.zero(&result, at)
                } else {
                    self.build(&result, vec![("e".into(), failure)], at)
                };
                let slot = self.temp(start, &result, true, out);
                let mut body = vec![];
                let target = if name == "map" {
                    result.inner()
                } else {
                    result.clone()
                };
                let (y, t) = self.inline(&c, vec![(value, inner)], Some(&target), at, &mut body)?;
                let mut y = self.fit(y, &t, &target)?;
                if name == "map" {
                    y = self.some(&result, y);
                }
                body.push(assign(slot.clone(), y, at));
                out.push(branch(tag, block(body, at), None, at));
                Ok((slot, result))
            }
            ("unwrap_or_else", [f]) => {
                let c = self.closure(f)?;
                let slot = self.temp(value, &inner, true, out);
                let mut body = vec![];
                let given = match (option, c.params.len()) {
                    (_, 0) => vec![],
                    (true, _) => vec![(boolean(false, at), Ty::Unit)],
                    (false, _) => vec![(failure, ty.failure())],
                };
                let (y, t) = self.inline(&c, given, Some(&inner), at, &mut body)?;
                let y = self.fit(y, &t, &inner)?;
                self.store(slot.clone(), y, &inner, &mut body);
                out.push(branch(not(tag, at), block(body, at), None, at));
                Ok((slot, inner))
            }
            _ => Err(unknown(name, at)),
        }
    }
}
