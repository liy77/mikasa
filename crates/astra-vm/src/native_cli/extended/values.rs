//! `map` and `filter` with closures, literal JSON objects, and shared class
//! instances in programs written for the managed backend.
use super::*;
use ast_walk::{bind, block, branch, int};
use mikasa_syntax::program::{ClassMember, Field};

pub(super) fn wanted(t: &Tokens) -> bool {
    (0..t.len()).any(|i| {
        (t.at(i) == "json" && t.at(i + 1) == "{")
            || method_call(t, i, "map")
            || method_call(t, i, "filter")
    })
}

/// Whether token `i` holds a call `.name(`. The tokenizer may join the dot
/// or the parenthesis to a neighbor, so the source around the word decides.
fn method_call(t: &Tokens, i: usize, name: &str) -> bool {
    let word = t.at(i);
    if word.starts_with(['"', '\'']) {
        return false;
    }
    word.match_indices(name).any(|(at, _)| {
        let start = t.range(i).start + at;
        t.source[..start].trim_end().ends_with('.')
            && t.source[start + name.len()..].trim_start().starts_with('(')
    })
}

struct Lower {
    functions: Signatures,
    own: HashSet<String>,
    classes: HashSet<String>,
    made: Vec<Item>,
    next: usize,
    types: HashMap<String, Type>,
    aliases: HashMap<String, String>,
    json: HashMap<String, Vec<String>>,
}

pub(super) fn lower(program: &mut Program) -> Result<(), String> {
    let mut lower = Lower {
        functions: signatures(&program.items),
        own: HashSet::new(),
        classes: HashSet::new(),
        made: Vec::new(),
        next: 0,
        types: HashMap::new(),
        aliases: HashMap::new(),
        json: HashMap::new(),
    };
    let mut managed = false;
    for item in &program.items {
        match item {
            Item::Class { name, members, .. } => {
                lower.classes.insert(name.clone());
                for m in members {
                    if let ClassMember::Method { name, .. } = m {
                        lower.own.insert(name.clone());
                    }
                }
            }
            Item::Impl { items, .. } => {
                lower.own.extend(signatures(items).into_keys());
            }
            Item::Struct { name, .. } if name == "json" => {
                lower.own.insert("json".into());
            }
            Item::Function { body, .. } => {
                managed |= ast_walk::any_in(
                    body,
                    &|e| matches!(&e.kind, E::StructLit { name, .. } if name == "json"),
                );
            }
            _ => {}
        }
    }
    if !managed || lower.own.contains("json") {
        lower.classes.clear();
    }
    for item in &mut program.items {
        if let Item::Function { params, body, .. } = item {
            lower.types = params
                .iter()
                .filter_map(|p| Some((p.name.clone(), p.ty.clone()?)))
                .collect();
            lower.aliases.clear();
            lower.json.clear();
            lower.block(body)?;
        }
    }
    program.items.append(&mut lower.made);
    Ok(())
}

impl Lower {
    fn fresh(&mut self) -> String {
        self.next += 1;
        format!("{PREFIX}v{}", self.next)
    }
    fn guess(&self, e: &Expr) -> Option<Type> {
        guess(e, &self.types, &self.functions)
    }

    fn block(&mut self, body: &mut Block) -> Result<(), String> {
        let saved = (self.types.clone(), self.aliases.clone(), self.json.clone());
        let mut out = Vec::new();
        let stmts = std::mem::take(&mut body.stmts);
        let mut tail = body.tail.take();
        let mut stmts = stmts.into_iter();
        while let Some(stmt) = stmts.next() {
            let alias = !self.classes.is_empty()
                && matches!(&stmt, Stmt::Let { value: Some(v), .. } if bare(v).is_some());
            let rest = if alias {
                Block {
                    stmts: stmts.as_slice().to_vec(),
                    tail: tail.clone(),
                    span: body.span,
                }
            } else {
                block(vec![], body.span)
            };
            self.stmt(stmt, &rest, &mut out)?;
        }
        if let Some(t) = &mut tail {
            self.expr(t, &mut out)?;
        }
        body.stmts = out;
        body.tail = tail;
        (self.types, self.aliases, self.json) = saved;
        Ok(())
    }

    fn stmt(&mut self, mut stmt: Stmt, rest: &Block, out: &mut Vec<Stmt>) -> Result<(), String> {
        let at = stmt.span();
        match &mut stmt {
            Stmt::Let {
                name,
                ty,
                value: Some(value),
                mutable,
                ..
            } => {
                if self.aliases.contains_key(name.as_str())
                    || self.aliases.values().any(|a| a == name)
                {
                    return Err(error(at, "this binding hides a shared class instance"));
                }
                if let E::StructLit {
                    name: n,
                    fields,
                    spread: None,
                } = &value.kind
                {
                    if n == "json" && !self.own.contains("json") && !*mutable {
                        let record =
                            format!("__MikaJson{}", self.fresh().trim_start_matches(PREFIX));
                        let (mut keys, mut decl, mut init) = (Vec::new(), Vec::new(), Vec::new());
                        for (i, (k, v)) in fields.iter().enumerate() {
                            let mut v = v.clone();
                            self.expr(&mut v, out)?;
                            let kind =
                                self.guess(&v).as_ref().and_then(scalar).ok_or_else(|| {
                                    error(
                                        v.span,
                                        "native JSON literals hold int, bool and str fields",
                                    )
                                })?;
                            let f = format!("f{i}");
                            decl.push(Field {
                                name: f.clone(),
                                ty: Some(kind),
                                span: at,
                            });
                            init.push((f, v));
                            keys.push(k.clone());
                        }
                        self.made.push(Item::Struct {
                            name: record.clone(),
                            generics: None,
                            fields: decl,
                            span: at,
                        });
                        out.push(bind(
                            name,
                            None,
                            Expr::new(
                                E::StructLit {
                                    name: record,
                                    fields: init,
                                    spread: None,
                                },
                                at,
                            ),
                            false,
                            at,
                        ));
                        self.json.insert(name.clone(), keys);
                        return Ok(());
                    }
                }
                if let (Some(source), false) = (bare(value), *mutable) {
                    let source = self
                        .aliases
                        .get(source)
                        .cloned()
                        .unwrap_or_else(|| source.to_owned());
                    if matches!(self.types.get(&source), Some(Type::Named(c, _)) if self.classes.contains(c))
                    {
                        let rebound = |n: &str| {
                            let mut copy = rest.clone();
                            let mut hit = ast_walk::any_in(
                                rest,
                                &|e| matches!(&e.kind, E::Assign { target, .. } if bare(target) == Some(n)),
                            );
                            let _ = ast_walk::each_stmt_mut(&mut copy, &mut |s| {
                                hit |= matches!(s, Stmt::Let { name, .. } if name == n);
                                Ok(())
                            });
                            hit
                        };
                        if !rebound(&source) && !rebound(name) {
                            self.aliases.insert(name.clone(), source);
                            return Ok(());
                        }
                    }
                }
                let start = out.len();
                self.expr(value, out)?;
                if let Some(held) = bare(value)
                    .filter(|n| {
                        n.starts_with(PREFIX) && matches!(self.types.get(*n), Some(Type::Vec(_)))
                    })
                    .map(str::to_owned)
                {
                    // The binding itself becomes the vector the loop fills.
                    let mut filled = block(out.split_off(start), at);
                    if ast_walk::any_in(&filled, &|e| bare(e) == Some(name.as_str())) {
                        return Err(error(at, "give this vector a new name"));
                    }
                    ast_walk::rewrite_block(&mut filled, &mut |e| {
                        if let E::Ident(n) = &mut e.kind {
                            if *n == held {
                                *n = name.clone();
                            }
                        }
                        Ok(())
                    })?;
                    ast_walk::each_stmt_mut(&mut filled, &mut |s| {
                        if let Stmt::Let { name: n, ty: t, .. } = s {
                            if *n == held {
                                *n = name.clone();
                                if ty.is_some() {
                                    *t = ty.clone();
                                }
                            }
                        }
                        Ok(())
                    })?;
                    out.append(&mut filled.stmts);
                    let kind = ty.clone().or_else(|| self.types.get(&held).cloned());
                    if let Some(kind) = kind {
                        self.types.insert(name.clone(), kind);
                    }
                    self.json.remove(name.as_str());
                    return Ok(());
                }
                let made = path(value).and_then(|(p, _)| {
                    let c = p.strip_suffix("::new")?;
                    self.classes
                        .contains(c)
                        .then(|| Type::Named(c.into(), vec![]))
                });
                match made.or_else(|| ty.clone()).or_else(|| self.guess(value)) {
                    Some(t) => self.types.insert(name.clone(), t),
                    None => self.types.remove(name),
                };
                self.json.remove(name.as_str());
            }
            Stmt::Expr(e) | Stmt::Return { value: Some(e), .. } => self.expr(e, out)?,
            Stmt::If {
                cond, then, els, ..
            } => {
                self.expr(cond, out)?;
                self.block(then)?;
                if let Some(els) = els {
                    let mut after = Vec::new();
                    self.stmt((**els).clone(), &block(vec![], at), &mut after)?;
                    **els = if after.len() == 1 {
                        after.pop().unwrap()
                    } else {
                        Stmt::BlockStmt(block(after, at))
                    };
                }
            }
            Stmt::While { cond, body, .. } => {
                self.lazy(cond)?;
                self.block(body)?;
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
                let saved = self.types.clone();
                let mut names = Vec::new();
                bound(pattern, &mut names);
                for n in names {
                    match &kind {
                        Some(t) => self.types.insert(n, t.clone()),
                        None => self.types.remove(&n),
                    };
                }
                let done = self.block(body);
                self.types = saved;
                done?;
            }
            Stmt::Guard { cond, els, .. } => {
                self.expr(cond, out)?;
                self.block(els)?;
            }
            other => blocks_mut(other, &mut |b| self.block(b))?,
        }
        out.push(stmt);
        Ok(())
    }

    fn lazy(&mut self, e: &mut Expr) -> Result<(), String> {
        let mut before = Vec::new();
        self.expr(e, &mut before)?;
        if before.is_empty() {
            Ok(())
        } else {
            Err(error(
                e.span,
                "bind this collection before using it in a conditional operand",
            ))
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
                if movable(e) || bare(e).is_some() {
                    return Ok(None);
                }
                let mut this = this.borrow_mut();
                let Some(ty) = this.guess(e) else {
                    return Err(error(
                        e.span,
                        "bind this value before the collection operation after it",
                    ));
                };
                let name = this.fresh();
                this.types.insert(name.clone(), ty);
                Ok(Some(name))
            },
        )
    }

    fn expr(&mut self, e: &mut Expr, out: &mut Vec<Stmt>) -> Result<(), String> {
        let at = e.span;
        if let Some(("print" | "println" | "eprint" | "eprintln", _)) = direct(e) {
            if let E::Call { args, .. } = &mut e.kind {
                let mut operands: Vec<&mut Expr> = Vec::new();
                for arg in args {
                    if matches!(arg.kind, E::Literal(Literal::Str(_))) {
                        if let E::Literal(Literal::Str(t)) = &mut arg.kind {
                            for part in &mut t.parts {
                                if let StrPart::Expr(inner) = part {
                                    operands.push(inner);
                                }
                            }
                        }
                    } else {
                        operands.push(arg);
                    }
                }
                self.operands(operands, out)?;
            }
            return Ok(());
        }
        if let E::Literal(Literal::Str(t)) = &mut e.kind {
            if t.parts.iter().any(|p| matches!(p, StrPart::Expr(_))) {
                let mut built: Option<Expr> = None;
                for part in std::mem::take(&mut t.parts) {
                    let piece = match part {
                        StrPart::Lit(s) => ast_walk::text(&s, at),
                        StrPart::Expr(mut inner) => {
                            self.expr(&mut inner, out)?;
                            match self.guess(&inner).as_ref().and_then(scalar) {
                                Some(Type::Str) => *inner,
                                Some(Type::Int) => rt("int_text", vec![*inner], at),
                                Some(Type::Bool) => rt("bool_text", vec![*inner], at),
                                _ => {
                                    return Err(error(
                                        inner.span,
                                        "cannot infer the type of this interpolated value",
                                    ))
                                }
                            }
                        }
                    };
                    built = Some(match built {
                        Some(left) => rt("cat", vec![left, piece], at),
                        None => piece,
                    });
                }
                *e = built.unwrap();
            }
            return Ok(());
        }
        if let E::Index { base, index } = &e.kind {
            if let Some(keys) = bare(base).and_then(|n| self.json.get(n)) {
                let key = literal(index)
                    .ok_or_else(|| error(at, "native JSON literals are read with a literal key"))?;
                let i = keys
                    .iter()
                    .rposition(|k| k == key)
                    .ok_or_else(|| error(at, format!("this JSON literal has no key `{key}`")))?;
                *e = ast_walk::field((**base).clone(), &format!("f{i}"), at);
                return Ok(());
            }
        }
        if let E::Ident(n) = &mut e.kind {
            if let Some(source) = self.aliases.get(n) {
                *n = source.clone();
            } else if self.json.contains_key(n) {
                return Err(error(
                    at,
                    "native JSON literals are only read with `value[\"key\"]`",
                ));
            }
            return Ok(());
        }
        if let Some((base, m @ ("map" | "filter"), [f])) = method(e) {
            if let (false, E::Closure { params, body }) = (self.own.contains(m), &f.kind) {
                if let [param] = params.as_slice() {
                    let (mut base, mut body, param, filter) =
                        (base.clone(), (**body).clone(), param.clone(), m == "filter");
                    if matches!(body.kind, E::Block(_)) {
                        return Ok(());
                    }
                    let mut before = Vec::new();
                    self.expr(&mut base, &mut before)?;
                    let Some(Type::Vec(item)) = self.guess(&base) else {
                        return Ok(());
                    };
                    let Some(item) = scalar(&item) else {
                        return Ok(());
                    };
                    out.append(&mut before);
                    if bare(&base).is_none() {
                        let held = self.fresh();
                        out.push(bind(
                            &held,
                            Some(Type::Vec(Box::new(item.clone()))),
                            base,
                            false,
                            at,
                        ));
                        base = var(&held, at);
                    }
                    let saved = self.types.insert(param.clone(), item.clone());
                    let result = if filter {
                        Some(item.clone())
                    } else {
                        self.guess(&body).as_ref().and_then(scalar)
                    };
                    let mut inner = Vec::new();
                    self.expr(&mut body, &mut inner)?;
                    match saved {
                        Some(t) => self.types.insert(param.clone(), t),
                        None => self.types.remove(&param),
                    };
                    let Some(result) = result else {
                        return Err(error(at, "cannot infer the result of this closure"));
                    };
                    let (made, i) = (self.fresh(), self.fresh());
                    let ty = Type::Vec(Box::new(result));
                    out.push(bind(
                        &made,
                        Some(ty.clone()),
                        Expr::new(E::Array(vec![]), at),
                        true,
                        at,
                    ));
                    let mut steps = vec![bind(
                        &param,
                        Some(item),
                        ast_walk::index(base.clone(), var(&i, at), at),
                        false,
                        at,
                    )];
                    steps.extend(inner);
                    let push =
                        |v| Stmt::Expr(ast_walk::method(var(&made, at), "push", vec![v], at));
                    steps.push(if filter {
                        branch(body, block(vec![push(var(&param, at))], at), None, at)
                    } else {
                        push(body)
                    });
                    out.push(Stmt::For {
                        pattern: Pattern::Ident(i),
                        iter: Expr::new(
                            E::Range {
                                start: Box::new(int(0, at)),
                                end: Box::new(ast_walk::method(base, "len", vec![], at)),
                                inclusive: false,
                            },
                            at,
                        ),
                        body: block(steps, at),
                        span: at,
                    });
                    self.types.insert(made.clone(), ty);
                    *e = var(&made, at);
                    return Ok(());
                }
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
            E::If { .. } | E::Match { .. } | E::Closure { .. } | E::Block(_) => {
                ast_walk::children_mut(e, &mut |c| self.lazy(c))
            }
            E::Call { callee, args, .. } => {
                self.expr(callee, out)?;
                self.operands(args.iter_mut(), out)
            }
            E::Binary { lhs, rhs, .. } => self.operands([&mut **lhs, &mut **rhs], out),
            E::Array(items) | E::Tuple(items) => self.operands(items.iter_mut(), out),
            _ => ast_walk::children_mut(e, &mut |c| self.expr(c, out)),
        }
    }
}
