//! Checked native derives for nominal scalar records. Lower real operations
//! into ordinary AST functions before the existing nominal/ownership checks.
//! No host traits, fake callbacks, bytecode changes, or Rust execution.
use mikasa_syntax::{
    ast::Span,
    derives,
    expr::{
        AssignOp, BinOp, Block, Expr, ExprKind as E, Literal, Stmt, StrPart, StrTemplate, Type,
    },
    program::{Field, Item, Param, Program},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::collections::{HashMap, HashSet};

const TRAITS: &[&str] = &[
    "Debug",
    "Clone",
    "Copy",
    "PartialEq",
    "Eq",
    "PartialOrd",
    "Ord",
    "Hash",
    "Default",
];

struct Request {
    name: String,
    traits: HashSet<String>,
    fields: Vec<Field>,
    span: Span,
}

impl Request {
    fn fail(&self, text: impl std::fmt::Display) -> String {
        format!(
            "native derive @ {}..{}: {text}",
            self.span.start, self.span.end
        )
    }
    fn has(&self, name: &str) -> bool {
        self.traits.contains(name)
    }
}

/// The names are intentionally not source identifiers. Nominal lowering resolves
/// receiver types, then selects a sealed signature generated from that type.
pub(crate) fn symbol(owner: &str, method: &str) -> String {
    format!("<native derive {owner} {method}>")
}

pub(crate) fn expand(program: &mut Program) -> Result<(), String> {
    if derives::first_explicit(&program.source).is_none() {
        return Ok(());
    }
    let tokens: Vec<_> = Tokenizer::source_tokens(&program.source)
        .filter(|(t, _)| {
            !matches!(
                t.kind,
                TokenKind::Whitespace
                    | TokenKind::Newline
                    | TokenKind::Comment
                    | TokenKind::DocComment
                    | TokenKind::Eof
            )
        })
        .collect();
    let mut cursor = 0usize;
    let mut depth = 0usize;
    let mut masked = Vec::new();
    let mut requests = Vec::new();
    let mut owners = HashSet::new();
    while cursor < tokens.len() {
        let (token, range) = &tokens[cursor];
        let Some(parsed) = (token.kind == TokenKind::Attribute)
            .then(|| derives::names(&token.value))
            .flatten()
        else {
            match token.kind {
                TokenKind::BraceStart => depth += 1,
                TokenKind::BraceEnd => depth = depth.saturating_sub(1),
                _ => {}
            }
            cursor += 1;
            continue;
        };
        let span = Span::new(range.start as u32, range.end as u32);
        let fail = |text: &str| format!("native derive @ {}..{}: {text}", span.start, span.end);
        if depth != 0 {
            return Err(fail("derive is only supported on a top-level named struct"));
        }
        if cursor > 0 && tokens[cursor - 1].0.kind == TokenKind::Attribute {
            return Err(fail(
                "non-derive stacked attributes are unsupported in native mode",
            ));
        }
        let mut names = parsed.map_err(fail)?;
        masked.push(range.clone());
        let mut next = cursor + 1;
        while let Some((attribute, range)) = tokens.get(next) {
            if attribute.kind != TokenKind::Attribute {
                break;
            }
            let Some(list) = derives::names(&attribute.value) else {
                return Err(fail(
                    "non-derive stacked attributes are unsupported in native mode",
                ));
            };
            names.extend(list.map_err(fail)?);
            masked.push(range.clone());
            next += 1;
        }
        let mut traits = HashSet::new();
        for name in names {
            if !TRAITS.contains(&name.as_str()) {
                return Err(fail("unsupported native derive trait; qualified or custom derives require the Rust backend"));
            }
            if !traits.insert(name) {
                return Err(fail("duplicate native derive trait"));
            }
        }
        if traits.is_empty() {
            return Err(fail("expected at least one native derive trait"));
        }
        if tokens
            .get(next)
            .is_some_and(|(t, _)| matches!(t.value.as_str(), "pub" | "public"))
        {
            next += 1;
        }
        if tokens.get(next).map(|(t, _)| t.value.as_str()) != Some("struct")
            || tokens.get(next + 2).map(|(t, _)| t.value.as_str()) != Some("{")
        {
            return Err(fail(
                "native derives require a non-generic named-field struct",
            ));
        }
        let name = &tokens[next + 1].0.value;
        let mut matches = program.items.iter().filter_map(|item| match item {
            Item::Struct {
                name: owner,
                fields,
                generics: None,
                ..
            } if owner == name => Some(fields),
            _ => None,
        });
        let Some(fields) = matches.next() else {
            return Err(fail("native derives require a parsed plain struct, not an invariant or opaque declaration"));
        };
        if matches.next().is_some() || !owners.insert(name.clone()) || fields.is_empty() {
            return Err(fail(
                "native derives require a uniquely declared nonempty struct",
            ));
        }
        requests.push(Request {
            name: name.clone(),
            traits,
            fields: fields.clone(),
            span,
        });
        cursor = next;
    }

    let by_name: HashMap<_, _> = requests.iter().map(|r| (r.name.as_str(), r)).collect();
    let mut generated = Vec::new();
    for request in &requests {
        validate(request, &by_name, &program.items)?;
        generate(request, &by_name, &mut generated)?;
    }
    // Keep original byte and line offsets. The sealed generated AST items are
    // the implementation, including for imports resolved before this pass.
    let mut source = program.source.as_bytes().to_vec();
    for range in masked {
        for byte in &mut source[range] {
            if !matches!(*byte, b'\r' | b'\n') {
                *byte = b' ';
            }
        }
    }
    program.source = String::from_utf8(source).expect("complete UTF-8 attribute tokens");
    program.items.extend(generated);
    Ok(())
}

fn validate(
    request: &Request,
    definitions: &HashMap<&str, &Request>,
    items: &[Item],
) -> Result<(), String> {
    for (name, prereq) in [
        ("Copy", "Clone"),
        ("Eq", "PartialEq"),
        ("PartialOrd", "PartialEq"),
        ("Ord", "Eq"),
        ("Ord", "PartialOrd"),
    ] {
        if request.has(name) && !request.has(prereq) {
            return Err(request.fail(format!("{name} requires {prereq}")));
        }
    }
    let methods = [
        ("Default", "default"),
        ("Clone", "clone"),
        ("Copy", "copy"),
        ("PartialEq", "eq"),
        ("PartialEq", "ne"),
        ("PartialOrd", "partial_cmp"),
        ("Ord", "cmp"),
        ("Hash", "hash"),
        ("Debug", "debug"),
    ];
    for item in items {
        if let Item::Impl {
            target,
            trait_name,
            items,
            ..
        } = item
        {
            if target == &request.name && trait_name.as_deref() == Some("Drop") {
                return Err(request
                    .fail("native derives cannot be combined with resource Drop implementations"));
            }
            if target == &request.name && (trait_name.as_ref().is_some_and(|n| request.has(n))
                || items.iter().any(|item| matches!(item,
                    Item::Function { name, .. } | Item::GenericFunction { name, .. }
                    if methods.iter().any(|(trait_name, method)| request.has(trait_name) && name == method))))
            {
                return Err(request.fail("native derived method conflicts with a user implementation"));
            }
        }
    }
    let mut names = HashSet::new();
    for field in &request.fields {
        if !names.insert(&field.name) {
            return Err(request.fail("native derives require unique field names"));
        }
        match field.ty.as_ref() {
            Some(Type::Int | Type::Bool) => {}
            Some(Type::Named(name, args)) if args.is_empty() && definitions.contains_key(name.as_str()) => {
                let child = definitions[name.as_str()];
                for trait_name in TRAITS {
                    if request.has(trait_name) && !child.has(trait_name) {
                        return Err(request.fail(format!("field {} of type {} does not derive {trait_name}", field.name, name)));
                    }
                }
            }
            _ => return Err(request.fail("native derives support only int, bool and explicitly derived scalar records in the same source file")),
        }
    }
    // Bound the recursive generation even for unused or adversarial types.
    fn lanes(
        request: &Request,
        definitions: &HashMap<&str, &Request>,
        stack: &mut Vec<String>,
        count: &mut usize,
    ) -> Result<(), String> {
        if stack.len() >= 32 || stack.contains(&request.name) {
            return Err(request.fail("recursive or overdeep native derive record layout"));
        }
        stack.push(request.name.clone());
        for field in &request.fields {
            if let Some(Type::Named(name, _)) = &field.ty {
                let child = definitions
                    .get(name.as_str())
                    .ok_or_else(|| request.fail("nested record requires native derives"))?;
                lanes(child, definitions, stack, count)?;
            } else {
                *count += 1;
                if *count > 65 {
                    return Err(request.fail("native derive record exceeds 65 scalar lanes"));
                }
            }
        }
        stack.pop();
        Ok(())
    }
    lanes(request, definitions, &mut vec![], &mut 0)
}

struct Ast {
    span: Span,
}

impl Ast {
    fn expr(&self, kind: E) -> Expr {
        Expr::new(kind, self.span)
    }
    fn int(&self, n: i64) -> Expr {
        self.expr(E::Literal(Literal::Int(n)))
    }
    fn bool(&self, b: bool) -> Expr {
        self.expr(E::Literal(Literal::Bool(b)))
    }
    fn str(&self, s: impl Into<String>) -> Expr {
        self.expr(E::Literal(Literal::Str(StrTemplate {
            parts: vec![StrPart::Lit(s.into())],
        })))
    }
    fn var(&self, n: &str) -> Expr {
        self.expr(E::Ident(n.into()))
    }
    fn member(&self, owner: &str, field: &str) -> Expr {
        self.expr(E::Member {
            base: Box::new(self.var(owner)),
            field: field.into(),
            optional: false,
        })
    }
    fn call(&self, n: &str, args: Vec<Expr>) -> Expr {
        self.expr(E::Call {
            callee: Box::new(self.var(n)),
            args,
            turbofish: None,
        })
    }
    fn derived(&self, owner: &str, method: &str, args: Vec<Expr>) -> Expr {
        self.call(&symbol(owner, method), args)
    }
    fn bin(&self, op: BinOp, a: Expr, b: Expr) -> Expr {
        self.expr(E::Binary {
            op,
            lhs: Box::new(a),
            rhs: Box::new(b),
        })
    }
    fn as_int(&self, value: Expr, ty: &Type) -> Expr {
        if *ty == Type::Bool {
            self.expr(E::Ternary {
                cond: Box::new(value),
                then: Box::new(self.int(1)),
                els: Box::new(self.int(0)),
            })
        } else {
            value
        }
    }
    fn ret(&self, e: Expr) -> Stmt {
        Stmt::Return {
            value: Some(e),
            span: self.span,
        }
    }
    fn block(&self, stmts: Vec<Stmt>) -> Block {
        Block {
            stmts,
            tail: None,
            span: self.span,
        }
    }
    fn if_(&self, cond: Expr, stmts: Vec<Stmt>) -> Stmt {
        Stmt::If {
            cond,
            let_pattern: None,
            then: self.block(stmts),
            els: None,
            span: self.span,
        }
    }
    fn param(&self, name: &str, ty: Type) -> Param {
        Param {
            name: name.into(),
            ty: Some(ty),
            span: self.span,
        }
    }
    fn fun(&self, name: String, params: Vec<Param>, ty: Type, stmts: Vec<Stmt>) -> Item {
        Item::Function {
            name,
            params,
            return_type: Some(ty),
            body: self.block(stmts),
            is_unsafe: false,
            span: self.span,
        }
    }
    fn bind(&self, n: &str, value: Expr, mutable: bool) -> Stmt {
        Stmt::Let {
            name: n.into(),
            ty: None,
            value: Some(value),
            mutable,
            span: self.span,
        }
    }
    fn assign(&self, n: &str, value: Expr) -> Stmt {
        Stmt::Expr(self.expr(E::Assign {
            target: Box::new(self.var(n)),
            op: AssignOp::Plain,
            value: Box::new(value),
        }))
    }
    fn output(&self, name: &str, text: Expr) -> Stmt {
        Stmt::Expr(self.call(name, vec![text]))
    }
}

fn record_type(n: &str) -> Type {
    Type::Named(n.into(), vec![])
}

fn default_value(
    a: &Ast,
    request: &Request,
    definitions: &HashMap<&str, &Request>,
) -> Result<Expr, String> {
    let mut fields = Vec::new();
    for f in &request.fields {
        let value = match f.ty.as_ref() {
            Some(Type::Int) => a.int(0),
            Some(Type::Bool) => a.bool(false),
            Some(Type::Named(n, _)) => default_value(a, definitions[n.as_str()], definitions)?,
            _ => return Err(request.fail("invalid default field")),
        };
        fields.push((f.name.clone(), value));
    }
    Ok(a.expr(E::StructLit {
        name: request.name.clone(),
        fields,
        spread: None,
    }))
}

fn generate(
    r: &Request,
    definitions: &HashMap<&str, &Request>,
    out: &mut Vec<Item>,
) -> Result<(), String> {
    let a = Ast { span: r.span };
    let name = &r.name;
    let value = || a.param("value", record_type(name));
    let pair = || vec![value(), a.param("other", record_type(name))];
    let sym = |method| symbol(name, method);
    if r.has("Default") {
        // Preserve the existing static inherent method lowering.
        out.push(Item::Impl {
            target: name.clone(),
            trait_name: None,
            items: vec![a.fun(
                "default".into(),
                vec![],
                record_type(name),
                vec![a.ret(default_value(&a, r, definitions)?)],
            )],
            span: r.span,
        });
    }
    for (trait_name, method) in [("Clone", "clone"), ("Copy", "copy")] {
        if r.has(trait_name) {
            out.push(a.fun(
                sym(method),
                vec![value()],
                record_type(name),
                vec![a.ret(a.var("value"))],
            ));
        }
    }
    if r.has("PartialEq") {
        let mut checks = a.bool(true);
        for f in &r.fields {
            let lhs = a.member("value", &f.name);
            let rhs = a.member("other", &f.name);
            let test = match f.ty.as_ref().unwrap() {
                Type::Named(child, _) => a.derived(child, "eq", vec![lhs, rhs]),
                _ => a.bin(BinOp::Eq, lhs, rhs),
            };
            checks = a.bin(BinOp::And, checks, test);
        }
        out.push(a.fun(sym("eq"), pair(), Type::Bool, vec![a.ret(checks)]));
    }
    if r.has("PartialOrd") {
        let mut statements = Vec::new();
        for (index, f) in r.fields.iter().enumerate() {
            let lhs = a.member("value", &f.name);
            let rhs = a.member("other", &f.name);
            let ty = f.ty.as_ref().unwrap();
            if let Type::Named(child, _) = ty {
                let local = format!("comparison{index}");
                statements.push(a.bind(
                    &local,
                    a.derived(child, "partial_cmp", vec![lhs, rhs]),
                    false,
                ));
                statements.push(a.if_(
                    a.bin(BinOp::Ne, a.var(&local), a.int(0)),
                    vec![a.ret(a.var(&local))],
                ));
            } else {
                let lhs = a.as_int(lhs, ty);
                let rhs = a.as_int(rhs, ty);
                statements.push(a.if_(
                    a.bin(BinOp::Lt, lhs.clone(), rhs.clone()),
                    vec![a.ret(a.int(-1))],
                ));
                statements.push(a.if_(a.bin(BinOp::Gt, lhs, rhs), vec![a.ret(a.int(1))]));
            }
        }
        statements.push(a.ret(a.int(0)));
        out.push(a.fun(sym("partial_cmp"), pair(), Type::Int, statements));
    }
    if r.has("Ord") {
        out.push(a.fun(
            sym("cmp"),
            pair(),
            Type::Int,
            vec![a.ret(a.derived(name, "partial_cmp", vec![a.var("value"), a.var("other")]))],
        ));
    }
    if r.has("Hash") {
        // Deterministic FNV-1a-32, feeding eight little-endian two's-complement
        // bytes per scalar lane. Every intermediate fits signed i64, so checked
        // arithmetic remains enabled; no unchecked wrap or pointer hashing.
        let mut lane = vec![
            a.bind("word", a.var("input"), true),
            a.bind("negative", a.bin(BinOp::Lt, a.var("word"), a.int(0)), false),
            a.if_(
                a.var("negative"),
                vec![a.assign("word", a.bin(BinOp::Sub, a.var("word"), a.int(i64::MIN)))],
            ),
            a.bind("hash", a.var("seed"), true),
        ];
        lane.push(Stmt::For {
            pattern: mikasa_syntax::expr::Pattern::Ident("index".into()),
            iter: a.expr(E::Range {
                start: Box::new(a.int(0)),
                end: Box::new(a.int(8)),
                inclusive: false,
            }),
            body: a.block(vec![
                a.bind("byte", a.bin(BinOp::Rem, a.var("word"), a.int(256)), true),
                a.if_(
                    a.bin(
                        BinOp::And,
                        a.var("negative"),
                        a.bin(BinOp::Eq, a.var("index"), a.int(7)),
                    ),
                    vec![a.assign("byte", a.bin(BinOp::Add, a.var("byte"), a.int(128)))],
                ),
                a.assign(
                    "hash",
                    a.bin(
                        BinOp::Rem,
                        a.bin(
                            BinOp::Mul,
                            a.bin(BinOp::BitXor, a.var("hash"), a.var("byte")),
                            a.int(16_777_619),
                        ),
                        a.int(4_294_967_296),
                    ),
                ),
                a.assign("word", a.bin(BinOp::Div, a.var("word"), a.int(256))),
            ]),
            span: a.span,
        });
        lane.push(a.ret(a.var("hash")));
        out.push(a.fun(
            sym("hash_lane"),
            vec![a.param("seed", Type::Int), a.param("input", Type::Int)],
            Type::Int,
            lane,
        ));
        let mut feed = vec![a.bind("hash", a.var("seed"), true)];
        for f in &r.fields {
            let field = a.member("value", &f.name);
            let ty = f.ty.as_ref().unwrap();
            let next = match ty {
                Type::Named(child, _) => a.derived(child, "hash_feed", vec![a.var("hash"), field]),
                _ => a.derived(name, "hash_lane", vec![a.var("hash"), a.as_int(field, ty)]),
            };
            feed.push(a.assign("hash", next));
        }
        feed.push(a.ret(a.var("hash")));
        out.push(a.fun(
            sym("hash_feed"),
            vec![a.param("seed", Type::Int), value()],
            Type::Int,
            feed,
        ));
        out.push(a.fun(
            sym("hash"),
            vec![value()],
            Type::Int,
            vec![a.ret(a.derived(
                name,
                "hash_feed",
                vec![a.int(2_166_136_261), a.var("value")],
            ))],
        ));
    }
    if r.has("Debug") {
        let mut body = vec![a.output("eprint", a.str(format!("{name} {{ ")))];
        for (index, f) in r.fields.iter().enumerate() {
            body.push(a.output(
                "eprint",
                a.str(format!(
                    "{}{}: ",
                    if index == 0 { "" } else { ", " },
                    f.name
                )),
            ));
            let field = a.member("value", &f.name);
            match f.ty.as_ref().unwrap() {
                Type::Named(child, _) => {
                    body.push(Stmt::Expr(a.derived(child, "debug_body", vec![field])))
                }
                _ => body.push(a.output("eprint", field)),
            }
        }
        body.push(a.output("eprint", a.str(" }")));
        out.push(a.fun(sym("debug_body"), vec![value()], Type::Unit, body));
        out.push(a.fun(
            sym("debug"),
            vec![value()],
            Type::Unit,
            vec![
                Stmt::Expr(a.derived(name, "debug_body", vec![a.var("value")])),
                a.output("eprintln", a.str("")),
            ],
        ));
        out.push(a.fun(
            sym("debug_site"),
            vec![value(), a.param("site", Type::Str)],
            Type::Unit,
            vec![
                a.output("eprint", a.var("site")),
                a.output("eprint", a.str(" = ")),
                Stmt::Expr(a.derived(name, "debug", vec![a.var("value")])),
            ],
        ));
        out.push(a.fun(
            sym("dbg"),
            vec![value(), a.param("site", Type::Str)],
            record_type(name),
            vec![
                Stmt::Expr(a.derived(name, "debug_site", vec![a.var("value"), a.var("site")])),
                a.ret(a.var("value")),
            ],
        ));
    }
    Ok(())
}
