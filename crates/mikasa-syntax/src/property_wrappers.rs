//! Shared checked `@propertyWrapper` source lowering. Internal storage names
//! are unavailable to source programs; ordinary reads yield a value, and every
//! supported literal/assignment is lowered through the declared transform.
use crate::{
    ast::Span,
    expr::{AssignOp, Block, Expr, ExprKind as E, Literal, Stmt, Type, UnOp},
    program::{ClassMember, Field, Item},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};
const PREFIX: &str = "__mika_wrapped_";
pub fn is_storage_name(name: &str) -> bool {
    name.starts_with(PREFIX)
}
#[derive(Clone, Debug)]
pub struct WrapperError {
    pub span: Span,
    pub message: String,
}
impl std::fmt::Display for WrapperError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "property wrapper @ {}..{}: {}",
            self.span.start, self.span.end, self.message
        )
    }
}
impl std::error::Error for WrapperError {}
type Result<T> = std::result::Result<T, WrapperError>;
fn fail<T>(span: Span, msg: impl Into<String>) -> Result<T> {
    Err(WrapperError {
        span,
        message: msg.into(),
    })
}
fn span(r: &Range<usize>) -> Span {
    Span::new(r.start as u32, r.end as u32)
}
fn range(s: Span) -> Range<usize> {
    s.start as usize..s.end as usize
}
#[derive(Clone)]
struct Tok {
    kind: TokenKind,
    text: String,
    range: Range<usize>,
}
fn lex(s: &str) -> Vec<Tok> {
    Tokenizer::source_tokens(s)
        .filter_map(|(t, r)| {
            if matches!(
                t.kind,
                TokenKind::Whitespace
                    | TokenKind::Comment
                    | TokenKind::DocComment
                    | TokenKind::Newline
                    | TokenKind::Eof
            ) || r.is_empty()
            {
                return None;
            }
            let raw = s.get(r.clone())?;
            let trim = raw.trim();
            let offset = raw.len() - raw.trim_start().len();
            Some(Tok {
                kind: t.kind,
                text: trim.into(),
                range: r.start + offset..r.start + offset + trim.len(),
            })
        })
        .collect()
}
#[derive(Clone, Debug)]
struct Ann {
    name: String,
    args: Vec<String>,
    range: Range<usize>,
    at: usize,
}
fn annotations(ts: &[Tok]) -> Result<Vec<Ann>> {
    let mut out = Vec::new();
    let wrapper_mode = ts.iter().any(|t| {
        t.kind == TokenKind::AtIdent && matches!(t.text.as_str(), "@propertyWrapper" | "@Clamped")
    });
    let mut i = 0;
    while i < ts.len() {
        if ts[i].kind != TokenKind::AtIdent {
            i += 1;
            continue;
        }
        let mut group = Vec::new();
        while i < ts.len() && ts[i].kind == TokenKind::AtIdent {
            let start = ts[i].range.start;
            let name = ts[i].text.trim_start_matches('@').to_owned();
            let mut end = ts[i].range.end;
            let mut args = Vec::new();
            i += 1;
            if ts.get(i).is_some_and(|t| t.text == "(") {
                i += 1;
                let mut value = String::new();
                let mut depth = 0;
                loop {
                    let Some(t) = ts.get(i) else {
                        return fail(
                            Span::new(start as u32, end as u32),
                            "unterminated wrapper arguments",
                        );
                    };
                    if t.text == ")" && depth == 0 {
                        if !value.is_empty() {
                            args.push(value);
                        }
                        end = t.range.end;
                        i += 1;
                        break;
                    }
                    if t.text == "," && depth == 0 {
                        args.push(std::mem::take(&mut value));
                        i += 1;
                        continue;
                    }
                    if t.text == "(" {
                        depth += 1;
                    } else if t.text == ")" {
                        depth -= 1;
                    }
                    value.push_str(&t.text);
                    i += 1;
                }
            }
            group.push(Ann {
                name,
                args,
                range: start..end,
                at: 0,
            });
        }
        let target = ts
            .get(i)
            .map_or(ts.last().map_or(0, |t| t.range.end), |t| t.range.start);
        let field = ts.get(i + 1).is_some_and(|t| t.text == ":");
        let typ = ts
            .get(i)
            .is_some_and(|t| matches!(t.text.as_str(), "struct" | "class" | "enum" | "trait"));
        for mut a in group {
            a.at = target;
            if a.name != "resultBuilder" && (wrapper_mode || field || typ) {
                out.push(a);
            }
        }
    }
    Ok(out)
}
fn mask<'a>(s: &'a str, anns: &[Ann]) -> Cow<'a, str> {
    if anns.is_empty() {
        return Cow::Borrowed(s);
    }
    let mut bytes = s.as_bytes().to_vec();
    for a in anns {
        for b in &mut bytes[a.range.clone()] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
    }
    Cow::Owned(String::from_utf8(bytes).expect("masked ASCII ranges"))
}
/// Editor sees source declarations and original field names, not hidden slots.
pub fn editor_source(s: &str) -> Cow<'_, str> {
    match crate::deprecated::mask(s) {
        Ok(Cow::Owned(masked)) => {
            Cow::Owned(editor_source_without_deprecated(&masked).into_owned())
        }
        _ => editor_source_without_deprecated(s),
    }
}
pub(crate) fn editor_source_without_deprecated(s: &str) -> Cow<'_, str> {
    if !s.contains('@') {
        return Cow::Borrowed(s);
    }
    annotations(&lex(s)).map_or(Cow::Borrowed(s), |a| mask(s, &a))
}
/// Call at real source ingestion, before expansion. Generated storage cannot be
/// named from a separate user source module even if that module has no wrappers.
pub fn validate_original(s: &str) -> Result<()> {
    if !s.contains(PREFIX) {
        return Ok(());
    }
    for t in lex(s) {
        if !matches!(t.kind, TokenKind::String | TokenKind::InterpolatedString)
            && t.text.starts_with(PREFIX)
        {
            return fail(
                span(&t.range),
                "reserved property wrapper storage cannot be referenced directly",
            );
        }
        if t.kind == TokenKind::InterpolatedString && t.text.contains(PREFIX) {
            return fail(
                span(&t.range),
                "reserved property wrapper storage cannot be interpolated",
            );
        }
    }
    Ok(())
}
#[derive(Clone, Debug)]
struct Def {
    targets: BTreeSet<String>,
    params: Vec<String>,
}
#[derive(Clone, Debug)]
struct Use {
    name: String,
    args: Vec<i64>,
}
#[derive(Clone, Debug)]
struct Wrapped {
    name: String,
    owner: String,
    hidden: String,
    stack: Vec<Use>,
}
#[derive(Clone)]
struct Edit {
    r: Range<usize>,
    text: String,
    original: Range<usize>,
}
#[derive(Debug)]
pub struct Lowered<'a> {
    pub source: Cow<'a, str>,
    segments: Vec<(Range<usize>, Range<usize>, bool)>,
}
impl Lowered<'_> {
    pub fn original_span(&self, s: Span) -> Span {
        let map = |n: u32, end: bool| {
            let n = n as usize;
            let p = if end { n.saturating_sub(1) } else { n };
            if let Some((out, orig, changed)) =
                self.segments.iter().find(|(o, _, _)| o.contains(&p))
            {
                if *changed {
                    if end {
                        orig.end as u32
                    } else {
                        orig.start as u32
                    }
                } else {
                    (orig.start + n.saturating_sub(out.start).min(orig.len())) as u32
                }
            } else {
                n as u32
            }
        };
        Span::new(map(s.start, false), map(s.end, true))
    }
}
fn parse_raw(s: &str) -> crate::program::Program {
    let tokens = Tokenizer::source_tokens(s)
        .map(|(mut t, r)| {
            if let Some(info) = &mut t.location_data {
                info.range = (r.start, r.end);
            }
            t
        })
        .collect();
    crate::program::parse_tokenized(s, tokens)
}
fn builtin() -> Def {
    Def {
        targets: ["field", "class", "struct"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
        params: vec!["minimum".into(), "maximum".into()],
    }
}
// Wrapper declarations are bounded pure scalar transforms: no calls, global
// access, I/O, borrowing, allocation, recursion, or unbounded loops.
fn pure_expr(e: &Expr, env: &BTreeMap<String, Type>) -> Result<Type> {
    use crate::expr::BinOp;
    match &e.kind {
        E::Literal(Literal::Int(_))=>Ok(Type::Int), E::Literal(Literal::Bool(_))=>Ok(Type::Bool),
        E::Ident(n)=>env.get(n).cloned().ok_or_else(||WrapperError{span:e.span,message:format!("wrapper transform cannot read nonlocal `{n}`")}),
        E::Unary{op,expr}=>{let t=pure_expr(expr,env)?;match (op,t){(UnOp::Neg,Type::Int)=>Ok(Type::Int),(UnOp::Not,Type::Bool)=>Ok(Type::Bool),_=>fail(e.span,"wrapper transform requires int/bool scalar operations")}},
        E::Binary{op,lhs,rhs}=>{let a=pure_expr(lhs,env)?;let b=pure_expr(rhs,env)?;match op{
            BinOp::Add|BinOp::Sub|BinOp::Mul|BinOp::Div|BinOp::Rem|BinOp::BitAnd|BinOp::BitOr|BinOp::BitXor|BinOp::Shl|BinOp::Shr if a==Type::Int&&b==Type::Int=>Ok(Type::Int),
            BinOp::Lt|BinOp::Le|BinOp::Gt|BinOp::Ge if a==Type::Int&&b==Type::Int=>Ok(Type::Bool),
            BinOp::Eq|BinOp::Ne if a==b=>Ok(Type::Bool),BinOp::And|BinOp::Or if a==Type::Bool&&b==Type::Bool=>Ok(Type::Bool),
            _=>fail(e.span,"wrapper transform scalar operation has incompatible operands"),}},
        E::Ternary{cond,then,els}=>{if pure_expr(cond,env)?!=Type::Bool{return fail(cond.span,"wrapper conditional requires bool");}let a=pure_expr(then,env)?;let b=pure_expr(els,env)?;if a!=b{return fail(e.span,"wrapper conditional branches must have the same scalar type");}Ok(a)},
        _=>fail(e.span,"wrapper transform must be pure integer/boolean arithmetic and local control flow (no external calls or references)"),
    }
}
fn pure_stmt(s: &Stmt, env: &mut BTreeMap<String, Type>) -> Result<bool> {
    match s {
        Stmt::Let{name,ty,value:Some(v),span,..}=>{let actual=pure_expr(v,env)?;if ty.as_ref().is_some_and(|t|*t!=actual){return fail(*span,"wrapper local has incompatible scalar type");}env.insert(name.clone(),actual);Ok(false)},
        Stmt::Return{value:Some(v),..}=>{if pure_expr(v,env)?!=Type::Int{return fail(v.span,"wrapper transform must return int");}Ok(true)},
        Stmt::If{cond,then,els,let_pattern,..}=>{if let_pattern.is_some()||pure_expr(cond,env)?!=Type::Bool{return fail(cond.span,"wrapper conditional requires bool");}let a=pure_block(then,&mut env.clone())?;let b=if let Some(s)=els{pure_stmt(s,&mut env.clone())?}else{false};Ok(a&&b)},
        Stmt::Expr(e)=>{if let E::Assign{target,op,value}= &e.kind {let E::Ident(n)=&target.kind else{return fail(target.span,"wrapper transform may only assign local scalar bindings");};let Some(t)=env.get(n)else{return fail(target.span,"wrapper transform cannot assign nonlocal values");};if *t!=pure_expr(value,env)?||(*op!=AssignOp::Plain&&*t!=Type::Int){return fail(e.span,"wrapper assignment has incompatible scalar type");}}else{pure_expr(e,env)?;}Ok(false)},
        Stmt::IncDec{target,..}=>{if !matches!(&target.kind,E::Ident(n) if env.get(n)==Some(&Type::Int)){return fail(target.span,"wrapper increment requires an integer local");}Ok(false)},
        Stmt::BlockStmt(b)=>pure_block(b,&mut env.clone()),
        _=>fail(s.span(),"wrapper transform supports scalar locals, if/else, assignments and explicit int returns only"),
    }
}
fn pure_block(b: &Block, env: &mut BTreeMap<String, Type>) -> Result<bool> {
    let mut returns = false;
    for s in &b.stmts {
        returns |= pure_stmt(s, env)?;
    }
    if let Some(tail) = &b.tail {
        return fail(tail.span, "wrapper transform requires explicit int returns");
    }
    Ok(returns)
}
fn defs(anns: &[Ann], program: &crate::program::Program) -> Result<BTreeMap<String, Def>> {
    let mut defs = BTreeMap::from([("Clamped".into(), builtin())]);
    for a in anns.iter().filter(|a| a.name == "propertyWrapper") {
        let Some(Item::Function {
            name,
            params,
            return_type,
            is_unsafe,
            body,
            ..
        }) = program
            .items
            .iter()
            .find(|i| matches!(i,Item::Function{span,..} if span.start as usize == a.at))
        else {
            return fail(span(&a.range),"@propertyWrapper(field,class,struct) must annotate an ordinary free func int Name(value:int,...) declaration");
        };
        if *is_unsafe
            || *return_type != Some(Type::Int)
            || params.is_empty()
            || params.iter().any(|p| p.ty != Some(Type::Int))
        {
            return fail(
                span(&a.range),
                "wrapper signature must be func int Name(value:int, ... integer parameters)",
            );
        }
        let mut bindings = params.iter().map(|p| (p.name.clone(), Type::Int)).collect();
        if !pure_block(body, &mut bindings)? {
            return fail(body.span, "wrapper transform must return int on every path");
        }
        if params.len() > 9 {
            return fail(
                span(&a.range),
                "wrapper accepts at most eight integer configuration arguments",
            );
        }
        if a.args.is_empty()
            || a.args
                .iter()
                .any(|x| !matches!(x.as_str(), "field" | "struct" | "class"))
        {
            return fail(
                span(&a.range),
                "@propertyWrapper requires one or more targets: field, struct, class",
            );
        }
        let targets: BTreeSet<_> = a.args.iter().cloned().collect();
        if targets.len() != a.args.len() {
            return fail(span(&a.range), "duplicate wrapper target");
        }
        if defs
            .insert(
                name.clone(),
                Def {
                    targets,
                    params: params.iter().skip(1).map(|p| p.name.clone()).collect(),
                },
            )
            .is_some()
        {
            return fail(span(&a.range), format!("duplicate property wrapper {name}"));
        }
    }
    Ok(defs)
}
fn distance(a: &str, b: &str) -> usize {
    let mut row: Vec<_> = (0..=b.len()).collect();
    for (i, x) in a.bytes().enumerate() {
        let mut next = vec![i + 1; b.len() + 1];
        for (j, y) in b.bytes().enumerate() {
            next[j + 1] = (row[j + 1] + 1)
                .min(next[j] + 1)
                .min(row[j] + usize::from(x != y));
        }
        row = next;
    }
    row[b.len()]
}
fn uses(
    anns: &[Ann],
    at: usize,
    target: &str,
    defs: &BTreeMap<String, Def>,
    seen: &mut BTreeSet<usize>,
) -> Result<Vec<Use>> {
    let mut out = Vec::new();
    let mut names = BTreeSet::new();
    for a in anns
        .iter()
        .filter(|a| a.at == at && a.name != "propertyWrapper")
    {
        seen.insert(a.range.start);
        let Some(d) = defs.get(&a.name) else {
            let hint = defs
                .keys()
                .min_by_key(|x| distance(&a.name, x))
                .filter(|x| distance(&a.name, x) <= 3)
                .map(|x| format!("; did you mean @{x}?"))
                .unwrap_or_default();
            return fail(
                span(&a.range),
                format!("unknown property wrapper @{}{}", a.name, hint),
            );
        };
        if !d.targets.contains(target) {
            return fail(
                span(&a.range),
                format!(
                    "@{} cannot target {target}; allowed: {}",
                    a.name,
                    d.targets
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            );
        }
        if !names.insert(a.name.clone()) {
            return fail(span(&a.range), format!("duplicate wrapper @{}", a.name));
        }
        if d.params.len() != a.args.len() {
            return fail(
                span(&a.range),
                format!(
                    "@{} expects {} integer argument(s): {}",
                    a.name,
                    d.params.len(),
                    d.params.join(", ")
                ),
            );
        }
        let args = a
            .args
            .iter()
            .map(|x| {
                x.parse::<i64>().map_err(|_| WrapperError {
                    span: span(&a.range),
                    message: "wrapper arguments must be signed integer literals".into(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        if a.name == "Clamped" && args[0] > args[1] {
            return fail(span(&a.range), "@Clamped minimum must not exceed maximum");
        }
        out.push(Use {
            name: a.name.clone(),
            args,
        });
    }
    Ok(out)
}
fn wrapper_parts(stack: &[Use]) -> (String, String) {
    let mut pre = String::new();
    let mut post = String::new();
    for u in stack.iter().rev() {
        let name = if u.name == "Clamped" {
            "__mika_wrapped_clamp"
        } else {
            &u.name
        };
        pre.push_str(name);
        pre.push('(');
    }
    for u in stack {
        for arg in &u.args {
            if *arg == i64::MIN {
                post.push_str(", (-9223372036854775807 - 1)");
            } else {
                post.push_str(&format!(", {arg}"));
            }
        }
        post.push(')');
    }
    (pre, post)
}
fn token_name(ts: &[Tok], s: Span, name: &str) -> Option<Range<usize>> {
    ts.iter()
        .find(|t| {
            t.range.start >= s.start as usize && t.range.end <= s.end as usize && t.text == name
        })
        .map(|t| t.range.clone())
}
fn target_at(ts: &[Tok], s: Span, word: &str) -> usize {
    ts.iter()
        .find(|t| {
            t.range.start >= s.start as usize && t.range.end <= s.end as usize && t.text == word
        })
        .map_or(s.start as usize, |t| t.range.start)
}
struct Walker<'a> {
    source: &'a str,
    ts: &'a [Tok],
    fields: BTreeMap<String, Wrapped>,
    edits: Vec<Edit>,
}
impl Walker<'_> {
    fn edit(&mut self, r: Range<usize>, text: String, orig: Range<usize>) {
        self.edits.push(Edit {
            r,
            text,
            original: orig,
        });
    }
    fn insert(&mut self, at: usize, text: String, why: Span) {
        self.edit(at..at, text, range(why));
    }
    fn wrap(&mut self, e: &Expr, w: &Wrapped) {
        let (p, s) = wrapper_parts(&w.stack);
        self.insert(e.span.start as usize, p, e.span);
        self.insert(e.span.end as usize, s, e.span);
    }
    fn member(&self, e: &Expr) -> Result<Option<(Wrapped, String)>> {
        if let E::Member {
            base,
            field,
            optional,
        } = &e.kind
        {
            if let Some(w) = self.fields.get(field) {
                if *optional {
                    return fail(e.span,"optional wrapped-field access is not supported; use a direct local receiver");
                }
                let E::Ident(name) = &base.kind else {
                    return fail(e.span,"wrapped fields require a direct local or self receiver; bind the record first");
                };
                return Ok(Some((w.clone(), name.clone())));
            }
        }
        Ok(None)
    }
    fn assignment(&mut self, target: &Expr, op: AssignOp, value: &Expr) -> Result<bool> {
        let Some((w, base)) = self.member(target)? else {
            return Ok(false);
        };
        if base == "self" {
            return fail(target.span, "wrapped self writes are not portable on the current native class ABI; assign through a mutable local receiver");
        }
        let opstr = match op {
            AssignOp::Plain => "",
            AssignOp::Add => "+",
            AssignOp::Sub => "-",
            AssignOp::Mul => "*",
            AssignOp::Div => "/",
            AssignOp::Rem => "%",
            AssignOp::BitAnd => "&",
            AssignOp::BitOr => "|",
            AssignOp::BitXor => "^",
            AssignOp::Shl => "<<",
            AssignOp::Shr => ">>",
        };
        let (p, s) = wrapper_parts(&w.stack);
        let l = format!("{base}.{}", w.hidden);
        let (prefix, suffix) = if op == AssignOp::Plain {
            (format!("{l} = {p}"), s)
        } else {
            (format!("{l} = {p}{l} {opstr} ("), format!("){s}"))
        };
        self.edit(
            target.span.start as usize..value.span.start as usize,
            prefix,
            range(target.span),
        );
        self.insert(value.span.end as usize, suffix, value.span);
        self.expr(value, false)?;
        Ok(true)
    }
    fn expr(&mut self, e: &Expr, borrow: bool) -> Result<()> {
        match &e.kind {
            E::Member { base, .. } => {
                if let Some((w, name)) = self.member(e)? {
                    if borrow { return fail(e.span, "cannot take a reference to wrapped storage; read the integer value or assign it"); }
                    self.edit(range(e.span), format!("({name}.{} + 0)", w.hidden), range(e.span));
                } else { self.expr(base, borrow)?; }
            }
            E::Assign { target, op, value } if !self.assignment(target, *op, value)? => {
                self.expr(target, borrow)?;
                self.expr(value, borrow)?;
            }
            E::Assign { .. } => {}
            E::StructLit { name, fields, spread } => {
                let relevant: Vec<_> = self.fields.values().filter(|w| &w.owner == name).cloned().collect();
                if !relevant.is_empty() && spread.is_some() { return fail(e.span, "wrapped records require explicit initialization, not struct spread"); }
                for w in &relevant {
                    if !fields.iter().any(|(n, _)| n == &w.name) { return fail(e.span, format!("wrapped field {} must be explicitly initialized", w.name)); }
                }
                for (field, value) in fields {
                    if let Some(w) = relevant.iter().find(|w| &w.name == field) {
                        let idx = self.ts.iter().rposition(|t| t.range.end <= value.span.start as usize && t.range.start >= e.span.start as usize);
                        let Some(i) = idx else { return fail(value.span, "wrapped field initializer must be explicit: field: value"); };
                        if self.ts[i].text != ":" || i == 0 || self.ts[i - 1].text != *field { return fail(value.span, "wrapped field initializer must be explicit: field: value"); }
                        let r = self.ts[i - 1].range.clone();
                        self.edit(r.clone(), w.hidden.clone(), r);
                        self.wrap(value, w);
                    }
                    self.expr(value, borrow)?;
                }
                if let Some(v) = spread { self.expr(v, borrow)?; }
            }
            E::Call { callee, args, .. } => { self.expr(callee, borrow)?; for a in args { self.expr(a, borrow)?; } }
            E::Index { base, index } => { self.expr(base, borrow)?; self.expr(index, borrow)?; }
            E::Cast { expr, .. } | E::Try { expr } => self.expr(expr, borrow)?,
            E::Unary { op, expr } => self.expr(expr, borrow || matches!(op, UnOp::Ref | UnOp::RefMut))?,
            E::Binary { lhs, rhs, .. } | E::NullCoalesce { lhs, rhs } => { self.expr(lhs, borrow)?; self.expr(rhs, borrow)?; }
            E::Ternary { cond, then, els } => { self.expr(cond, borrow)?; self.expr(then, borrow)?; self.expr(els, borrow)?; }
            E::Range { start, end, .. } => { self.expr(start, borrow)?; self.expr(end, borrow)?; }
            E::Array(values) | E::Tuple(values) => { for value in values { self.expr(value, borrow)?; } }
            E::Closure { body, .. } => self.expr(body, borrow)?,
            E::If { cond, then, els } => { self.expr(cond, borrow)?; self.expr(then, borrow)?; if let Some(v) = els { self.expr(v, borrow)?; } }
            E::Match { scrutinee, arms } => {
                self.expr(scrutinee, borrow)?;
                for arm in arms { if let Some(g) = &arm.guard { self.expr(g, borrow)?; } self.expr(&arm.body, borrow)?; }
            }
            E::Block(b) => self.block(b)?,
            E::Raw(..) => return fail(e.span, "raw or unsupported expression in a property wrapper source; cannot guarantee checked storage"),
            E::Literal(Literal::Str(t)) if t.parts.iter().any(|p| matches!(p, crate::expr::StrPart::Expr(_))) && self.source.get(range(e.span)).is_some_and(|s| self.fields.keys().any(|n| s.contains(&format!(".{n}")))) => {
                return fail(e.span, "bind a wrapped field value before string interpolation");
            }
            _ => {}
        }
        Ok(())
    }
    fn stmt(&mut self, s: &Stmt) -> Result<()> {
        match s {
            Stmt::Let { value, .. } | Stmt::Return { value, .. } | Stmt::Yield { value, .. } => {
                if let Some(e) = value {
                    self.expr(e, false)?;
                }
            }
            Stmt::IncDec {
                target,
                inc,
                span: s,
            } => {
                if let Some((w, base)) = self.member(target)? {
                    if base == "self" {
                        return fail(target.span, "wrapped self writes are not portable on the current native class ABI; assign through a mutable local receiver");
                    }
                    let (p, q) = wrapper_parts(&w.stack);
                    let l = format!("{base}.{}", w.hidden);
                    self.edit(
                        range(*s),
                        format!("{l} = {p}{l} {} 1{q}", if *inc { "+" } else { "-" }),
                        range(*s),
                    );
                } else {
                    self.expr(target, false)?;
                }
            }
            Stmt::If {
                cond, then, els, ..
            } => {
                self.expr(cond, false)?;
                self.block(then)?;
                if let Some(s) = els {
                    self.stmt(s)?;
                }
            }
            Stmt::While { cond, body, .. } => {
                self.expr(cond, false)?;
                self.block(body)?;
            }
            Stmt::For { iter, body, .. } => {
                self.expr(iter, false)?;
                self.block(body)?;
            }
            Stmt::Guard { cond, els, .. } => {
                self.expr(cond, false)?;
                self.block(els)?;
            }
            Stmt::Loop { body, .. } | Stmt::Defer { body, .. } | Stmt::BlockStmt(body) => {
                self.block(body)?
            }
            Stmt::Unsafe { span, .. } => {
                return fail(
                    *span,
                    "unsafe storage access is not supported in a property wrapper source",
                )
            }
            Stmt::Expr(e) => self.expr(e, false)?,
            Stmt::Contracts { span, .. } => {
                return fail(
                    *span,
                    "contract expressions with property wrappers are not supported yet",
                )
            }
            _ => {}
        }
        Ok(())
    }
    fn block(&mut self, b: &Block) -> Result<()> {
        for s in &b.stmts {
            self.stmt(s)?;
        }
        if let Some(e) = &b.tail {
            self.expr(e, false)?;
        }
        Ok(())
    }
    fn item(&mut self, i: &Item) -> Result<()> {
        match i {
            Item::Function {
                body,
                is_unsafe,
                span,
                ..
            }
            | Item::GenericFunction {
                body,
                is_unsafe,
                span,
                ..
            } => {
                if *is_unsafe {
                    return fail(
                        *span,
                        "unsafe functions are not supported in a property wrapper source",
                    );
                }
                self.block(body)?;
            }
            Item::Class { members, .. } => {
                for m in members {
                    if let ClassMember::Method { body, .. }
                    | ClassMember::Constructor { body, .. } = m
                    {
                        self.block(body)?;
                    }
                }
            }
            Item::Impl { items, .. } | Item::Trait { items, .. } => {
                for i in items {
                    self.item(i)?;
                }
            }
            Item::Stmt(s) => self.stmt(s)?,
            Item::Test { body, .. } => self.block(body)?,
            _ => {}
        }
        Ok(())
    }
}
#[allow(clippy::too_many_arguments)]
fn process_record(
    name: &str,
    target: &str,
    item_span: Span,
    fields: &[&Field],
    generics: bool,
    constructor: bool,
    anns: &[Ann],
    defs: &BTreeMap<String, Def>,
    seen: &mut BTreeSet<usize>,
    walker: &mut Walker<'_>,
    counts: &BTreeMap<String, usize>,
) -> Result<()> {
    let at = target_at(walker.ts, item_span, target);
    let type_rules = uses(anns, at, target, defs, seen)?;
    let mut applied = 0;
    for field in fields {
        let Some(r) = token_name(walker.ts, field.span, &field.name) else {
            continue;
        };
        let mut rules = if field.ty == Some(Type::Int) {
            type_rules.clone()
        } else {
            Vec::new()
        };
        let own = uses(anns, r.start, "field", defs, seen)?;
        if !own.is_empty() && field.ty != Some(Type::Int) {
            return fail(
                field.span,
                "property wrappers currently require a signed int field",
            );
        }
        rules.extend(own);
        if rules.is_empty() {
            continue;
        }
        applied += 1;
        if generics || constructor {
            return fail(item_span,"wrapped records must be concrete and use explicit record literals (no implicit class constructor)");
        }
        if counts.get(&field.name).copied().unwrap_or(0) != 1 {
            return fail(
                field.span,
                format!(
                    "wrapped field '{}' must be unique among record fields in this source file",
                    field.name
                ),
            );
        }
        let mut unique = BTreeSet::new();
        if rules.iter().any(|r| !unique.insert(&r.name)) {
            return fail(
                field.span,
                "duplicate wrapper on a field (including inherited type-level rules)",
            );
        }
        let hidden = format!("{PREFIX}{name}_{}", field.name);
        walker.fields.insert(
            field.name.clone(),
            Wrapped {
                name: field.name.clone(),
                owner: name.into(),
                hidden: hidden.clone(),
                stack: rules,
            },
        );
        walker.edit(r.clone(), hidden, r);
    }
    if !type_rules.is_empty() && applied == 0 {
        return fail(
            item_span,
            "type-level property wrapper requires at least one declared int storage field",
        );
    }
    Ok(())
}
fn render<'a>(s: &'a str, edits: Vec<Edit>) -> Result<Lowered<'a>> {
    if edits.is_empty() {
        return Ok(Lowered {
            source: Cow::Borrowed(s),
            segments: vec![],
        });
    }
    // At a shared start insert wrapping prefixes before replacements. At a shared
    // end close inner wrappers first. Sibling source ranges are disjoint.
    let mut indexed: Vec<_> = edits.into_iter().enumerate().collect();
    indexed.sort_by_key(|(i, e)| {
        let side = if e.r.is_empty() {
            if e.text.starts_with(')') || e.text.starts_with(',') {
                0
            } else {
                1
            }
        } else {
            2
        };
        (
            e.r.start,
            side,
            if side == 0 { usize::MAX - *i } else { *i },
        )
    });
    let mut out = String::with_capacity(s.len() + 512);
    let mut segments = Vec::new();
    let mut cursor = 0;
    for (_, e) in indexed {
        if e.r.start < cursor || e.r.end > s.len() {
            return fail(
                span(&e.original),
                "overlapping property wrapper edits; simplify this expression",
            );
        }
        if cursor < e.r.start {
            let begin = out.len();
            out.push_str(&s[cursor..e.r.start]);
            segments.push((begin..out.len(), cursor..e.r.start, false));
            cursor = e.r.start;
        }
        let begin = out.len();
        out.push_str(&e.text);
        if begin != out.len() {
            segments.push((begin..out.len(), e.original, true));
        }
        cursor = e.r.end.max(cursor);
    }
    if cursor < s.len() {
        let begin = out.len();
        out.push_str(&s[cursor..]);
        segments.push((begin..out.len(), cursor..s.len(), false));
    }
    Ok(Lowered {
        source: Cow::Owned(out),
        segments,
    })
}
pub fn lower_source(s: &str) -> Result<Lowered<'_>> {
    let masked = crate::deprecated::mask(s).map_err(|e| WrapperError {
        span: e.span,
        message: e.message,
    })?;
    match masked {
        Cow::Borrowed(s) => lower_source_without_deprecated(s),
        Cow::Owned(masked) => {
            let lowered = lower_source_without_deprecated(&masked)?;
            Ok(Lowered {
                source: Cow::Owned(lowered.source.into_owned()),
                segments: lowered.segments,
            })
        }
    }
}
fn lower_source_without_deprecated(s: &str) -> Result<Lowered<'_>> {
    if !s.contains('@') {
        return Ok(Lowered {
            source: Cow::Borrowed(s),
            segments: vec![],
        });
    }
    let ts = lex(s);
    let anns = annotations(&ts)?;
    if anns.is_empty() {
        return Ok(Lowered {
            source: Cow::Borrowed(s),
            segments: vec![],
        });
    }
    validate_original(s)?;
    for t in &ts {
        if t.kind == TokenKind::KeyPathStart
            || t.text == "@reflect"
            || t.text == "reflect"
            || t.text == "codable"
            || t.text == "extends"
            || t.text == "implements"
            || (t.kind == TokenKind::Attribute
                && (t.text.contains("repr")
                    || t.text.contains("derive")
                    || t.text.contains("invariant")))
        {
            return fail(span(&t.range),"property wrapper sources cannot combine keypaths, reflection, codable, inheritance, repr, derive or invariants (storage bypass protection)");
        }
    }
    let masked = mask(s, &anns);
    let program = parse_raw(&masked);
    if let Some(e) = program.errors.first() {
        return fail(e.span, format!("cannot lower wrappers: {}", e.message));
    }
    let defs = defs(&anns, &program)?;
    let mut counts = BTreeMap::new();
    for i in &program.items {
        match i {
            Item::Struct { fields, .. } => {
                for f in fields {
                    *counts.entry(f.name.clone()).or_insert(0usize) += 1;
                }
            }
            Item::Class { members, .. } => {
                for m in members {
                    if let ClassMember::Field(f) = m {
                        *counts.entry(f.name.clone()).or_insert(0usize) += 1;
                    }
                }
            }
            _ => {}
        }
    }
    let mut seen = BTreeSet::new();
    let mut walker = Walker {
        source: s,
        ts: &ts,
        fields: BTreeMap::new(),
        edits: Vec::new(),
    };
    for a in &anns {
        seen.insert(a.range.start);
        walker.edit(
            a.range.clone(),
            masked[a.range.clone()].to_string(),
            a.range.clone(),
        );
        if a.name != "propertyWrapper" {
            seen.remove(&a.range.start);
        }
    }
    for item in &program.items {
        match item {
            Item::Struct {
                name,
                generics,
                fields,
                span,
            } => process_record(
                name,
                "struct",
                *span,
                &fields.iter().collect::<Vec<_>>(),
                generics.is_some(),
                false,
                &anns,
                &defs,
                &mut seen,
                &mut walker,
                &counts,
            )?,
            Item::Class {
                name,
                members,
                span,
            } => process_record(
                name,
                "class",
                *span,
                &members
                    .iter()
                    .filter_map(|m| {
                        if let ClassMember::Field(f) = m {
                            Some(f)
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>(),
                false,
                members
                    .iter()
                    .any(|m| matches!(m, ClassMember::Constructor { .. })),
                &anns,
                &defs,
                &mut seen,
                &mut walker,
                &counts,
            )?,
            _ => {}
        }
    }
    for a in &anns {
        if !seen.contains(&a.range.start) {
            return fail(span(&a.range),format!("@{} is not applicable here; annotate an int field, struct or class with a matching target",a.name));
        }
    }
    if !walker.fields.is_empty() {
        for i in &program.items {
            walker.item(i)?;
        }
        if walker
            .fields
            .values()
            .any(|w| w.stack.iter().any(|u| u.name == "Clamped"))
        {
            walker.insert(s.len(),"\nfunc int __mika_wrapped_clamp(value: int, minimum: int, maximum: int) { if value < minimum { return minimum } if value > maximum { return maximum } return value }\n".into(),Span::empty(s.len() as u32));
        }
    }
    render(s, walker.edits)
}
/// Completion metadata with declared parameter names and allowed targets.
#[derive(Debug, Clone)]
pub struct WrapperInfo {
    pub name: String,
    pub parameters: Vec<String>,
    pub targets: Vec<String>,
}
pub fn wrapper_info(s: &str) -> Vec<WrapperInfo> {
    let result = (|| {
        let anns = annotations(&lex(s))?;
        let masked = mask(s, &anns);
        defs(&anns, &parse_raw(&masked))
    })();
    result
        .unwrap_or_else(|_| BTreeMap::from([("Clamped".into(), builtin())]))
        .into_iter()
        .map(|(name, d)| WrapperInfo {
            name,
            parameters: d.params,
            targets: d.targets.into_iter().collect(),
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    const SOURCE: &str = r#"@propertyWrapper(field, class)
func int Shift(value: int, step: int) { return value+step }
struct Meter { @Clamped(0,100) @Shift(2) score: int }
@Clamped(0,10)
class Limits { amount: int
    int current() { return self.amount }
}
func main() {
    mut m = Meter { score: 120 }
    println(m.score)
    m.score = -20
    m.score += 5
    println(m.score)
    box = Limits { amount: 20 }
    println(box.current())
}"#;
    #[test]
    fn lower_and_check_wrappers() {
        let out = lower_source(SOURCE).unwrap();
        eprintln!("{}", out.source);
        assert!(out.source.contains("__mika_wrapped_Meter_score"));
        assert!(!out.source.contains("@Clamped"));
        let p = crate::program::parse_native_program(SOURCE);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
    }
    #[test]
    fn pure_wrapper_declarations_reject_effects_nonlocal_and_missing_returns() {
        for source in [
            "@propertyWrapper(field)\nfunc int Bad(value: int) { println(value) return value }\nstruct R { @Bad n: int }",
            "@propertyWrapper(field)\nfunc int Bad(value: int) { return outside }\nstruct R { @Bad n: int }",
            "@propertyWrapper(field)\nfunc int Bad(value: int) { return true }\nstruct R { @Bad n: int }",
            "@propertyWrapper(field)\nfunc int Bad(value: int) { if value > 0 { return value } }\nstruct R { @Bad n: int }",
            "class R { @Clamped(0,5) n: int\n int update(v:int) { self.n = v return self.n }\n }",
        ] { assert!(lower_source(source).is_err(), "accepted: {source}"); }
    }
    #[test]
    fn rejects_invalid_targets_arguments_and_storage_bypass() {
        for src in ["struct T { @Clamped(4,2) x: int }","struct T { @Clmped(0,2) x: int }","struct T { @Clamped(0,1) x: bool }","@propertyWrapper(class) func int Only(value: int) { return value } struct T { @Only x: int }","struct T { @Clamped(0,1) @Clamped(0,2) x: int }","struct T { @Clamped(0,1) x: int } func main() { mut t = T { x: 0 } p = &mut t.x }","struct T { @Clamped(0,1) x: int } func main() { t = T { x: 1 } other = T { ..t } }"]{assert!(lower_source(src).is_err(),"accepted {src}");}
        assert!(validate_original("func main() { obj.__mika_wrapped_T_x = 9 }").is_err());
    }
}
