//! Shared source lowering for concrete class inheritance and interface contracts.
//! The existing language backends retain their ordinary class representation.
//! This pass validates nominal relationships before copying inherited members.
use crate::{
    ast::Span,
    expr::{self, Type},
    tokenizer::{kind::TokenKind, tokenizer::Tokenizer},
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

#[derive(Debug, Clone)]
pub struct OopError {
    pub span: Span,
    pub message: String,
}
impl std::fmt::Display for OopError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "class @ {}..{}: {}",
            self.span.start, self.span.end, self.message
        )
    }
}
impl std::error::Error for OopError {}
fn error(range: Range<usize>, message: impl Into<String>) -> OopError {
    OopError {
        span: Span::new(range.start as u32, range.end as u32),
        message: message.into(),
    }
}
type Result<T> = std::result::Result<T, OopError>;
#[derive(Clone)]
struct Token<'a> {
    text: &'a str,
    range: Range<usize>,
    kind: TokenKind,
}
fn lex(source: &str) -> Vec<Token<'_>> {
    Tokenizer::source_tokens(source)
        .filter_map(|(token, range)| {
            if matches!(
                token.kind,
                TokenKind::Whitespace | TokenKind::Comment | TokenKind::DocComment | TokenKind::Eof
            ) {
                return None;
            }
            let text = source.get(range.clone())?.trim();
            if text.is_empty() && token.kind != TokenKind::Newline {
                return None;
            }
            Some(Token {
                text,
                range,
                kind: token.kind,
            })
        })
        .collect()
}
fn is_name(s: &str) -> bool {
    let mut cs = s.chars();
    cs.next().is_some_and(|c| c == '_' || c.is_alphabetic())
        && cs.all(|c| c == '_' || c.is_alphanumeric())
}
fn skip_lines(tokens: &[Token<'_>], mut i: usize) -> usize {
    while tokens.get(i).is_some_and(|t| t.kind == TokenKind::Newline) {
        i += 1;
    }
    i
}
fn token_is(tokens: &[Token<'_>], i: usize, s: &str) -> bool {
    tokens.get(i).is_some_and(|t| t.text == s)
}
fn close(tokens: &[Token<'_>], open: usize, left: &str, right: &str) -> Result<usize> {
    let mut depth = 0usize;
    for (i, t) in tokens.iter().enumerate().skip(open) {
        if t.text == left {
            depth += 1;
        } else if t.text == right {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Ok(i);
            }
        }
    }
    Err(error(
        tokens[open].range.clone(),
        format!("unclosed {left} in class declaration"),
    ))
}
fn range(tokens: &[Token<'_>], a: usize, b: usize) -> Range<usize> {
    tokens[a].range.start..tokens[b].range.end
}
fn text(source: &str, tokens: &[Token<'_>], a: usize, b: usize) -> String {
    if a > b {
        return String::new();
    }
    source[range(tokens, a, b)].trim().to_string()
}
#[derive(Clone)]
struct Decl {
    name: String,
    interface: bool,
    final_class: bool,
    abstract_class: bool,
    parent: Option<String>,
    interfaces: Vec<String>,
    special: bool,
    generic: bool,
    range: Range<usize>,
    body_start: usize,
    body_end: usize,
}
fn declarations(t: &[Token<'_>]) -> Result<Vec<Decl>> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut depth = 0usize;
    while i < t.len() {
        if t[i].text == "{" {
            depth += 1;
            i += 1;
            continue;
        }
        if t[i].text == "}" {
            depth = depth.saturating_sub(1);
            i += 1;
            continue;
        }
        if depth != 0 || !matches!(t[i].text, "class" | "interface") {
            i += 1;
            continue;
        }
        let interface = t[i].text == "interface";
        let mut start = i;
        let mut final_class = false;
        let mut abstract_class = false;
        while start > 0 && matches!(t[start - 1].text, "final" | "abstract") {
            start -= 1;
            final_class |= t[start].text == "final";
            abstract_class |= t[start].text == "abstract";
        }
        if final_class && abstract_class {
            return Err(error(
                range(t, start, i),
                "class cannot be both abstract and final",
            ));
        }
        let Some(name) = t.get(i + 1).filter(|x| is_name(x.text)) else {
            i += 1;
            continue;
        };
        let mut h = skip_lines(t, i + 2);
        let generic = token_is(t, h, "<");
        if generic {
            h = skip_lines(t, close(t, h, "<", ">")? + 1);
        }
        let mut parent = None;
        let mut interfaces = Vec::new();
        let mut special = interface || final_class || abstract_class;
        if token_is(t, h, "extends") {
            special = true;
            h = skip_lines(t, h + 1);
            loop {
                let Some(n) = t.get(h).filter(|x| is_name(x.text)) else {
                    return Err(error(
                        t[i].range.clone(),
                        "expected a parent name after extends",
                    ));
                };
                if interface {
                    interfaces.push(n.text.to_owned());
                } else if parent.is_none() {
                    parent = Some(n.text.to_owned());
                } else {
                    return Err(error(
                        n.range.clone(),
                        "Mikasa classes allow one base class",
                    ));
                }
                h = skip_lines(t, h + 1);
                if !token_is(t, h, ",") {
                    break;
                }
                h = skip_lines(t, h + 1);
            }
        }
        if token_is(t, h, "implements") {
            special = true;
            h = skip_lines(t, h + 1);
            if interface {
                return Err(error(
                    t[i].range.clone(),
                    "interface uses extends, not implements",
                ));
            }
            loop {
                let Some(n) = t.get(h).filter(|x| is_name(x.text)) else {
                    return Err(error(
                        t[i].range.clone(),
                        "expected an interface name after implements",
                    ));
                };
                interfaces.push(n.text.to_owned());
                h = skip_lines(t, h + 1);
                if !token_is(t, h, ",") {
                    break;
                }
                h = skip_lines(t, h + 1);
            }
        }
        if !token_is(t, h, "{") {
            if special {
                return Err(error(
                    t[i].range.clone(),
                    "expected '{' after class or interface header",
                ));
            }
            i += 1;
            continue;
        }
        let end = close(t, h, "{", "}")?;
        // Member modifiers are meaningful only at class-member depth.
        let mut nested = 0usize;
        for token in &t[h + 1..end] {
            if token.text == "{" {
                nested += 1;
            } else if token.text == "}" {
                nested = nested.saturating_sub(1);
            } else if nested == 0
                && matches!(token.text, "override" | "virtual" | "final" | "abstract")
            {
                special = true;
            }
        }
        out.push(Decl {
            name: name.text.to_owned(),
            interface,
            final_class,
            abstract_class,
            parent,
            interfaces,
            special,
            generic,
            range: range(t, start, end),
            body_start: h + 1,
            body_end: end,
        });
        i = end + 1;
    }
    Ok(out)
}
#[derive(Clone, Debug, PartialEq)]
struct Signature {
    parameters: Vec<Type>,
    result: Type,
    static_method: bool,
    mutating: bool,
}
#[derive(Clone)]
struct Field {
    name: String,
    ty: String,
    source: String,
    at: Range<usize>,
}
#[derive(Clone)]
struct Method {
    name: String,
    result: String,
    params: String,
    signature: Signature,
    body: Option<String>,
    is_override: bool,
    is_final: bool,
    is_abstract: bool,
    at: Range<usize>,
}
#[derive(Clone)]
struct Constructor {
    params: String,
    body: String,
    at: Range<usize>,
}
#[derive(Clone, Default)]
struct Members {
    fields: Vec<Field>,
    methods: Vec<Method>,
    constructor: Option<Constructor>,
}

fn split_params<'a>(source: &'a str) -> Result<(Vec<Type>, bool, bool)> {
    let ts = lex(source);
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, t) in ts.iter().enumerate() {
        match t.text {
            "<" | "(" | "[" => depth += 1,
            ">" | ")" | "]" => depth -= 1,
            "," if depth == 0 => {
                parts.push(&ts[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&ts[start..]);
    let mut types = Vec::new();
    let mut receiver = false;
    let mut mutating = false;
    for p in parts {
        let p: Vec<_> = p.iter().filter(|t| t.kind != TokenKind::Newline).collect();
        if p.is_empty() {
            continue;
        }
        if p.iter().any(|t| t.text == "self") && !p.iter().any(|t| t.text == ":") {
            if receiver || !types.is_empty() {
                return Err(error(
                    p[0].range.clone(),
                    "receiver must be first in method parameters",
                ));
            }
            receiver = true;
            mutating = p.iter().any(|t| t.text == "mut");
            continue;
        }
        let Some(colon) = p.iter().position(|t| t.text == ":") else {
            return Err(error(
                p[0].range.clone(),
                "interface/class parameters require explicit types",
            ));
        };
        if colon == 0 || colon + 1 == p.len() || p.iter().any(|t| t.text == "=") {
            return Err(error(p[0].range.clone(),"method parameters require name: Type; default arguments are not supported in inheritance contracts"));
        }
        let ty = &source[p[colon + 1].range.start..p.last().unwrap().range.end];
        types.push(expr::type_from_source(ty));
    }
    Ok((types, receiver, mutating))
}
fn mutates_self(body: &str) -> bool {
    let t = lex(body);
    t.windows(4).any(|w| {
        w[0].text == "self"
            && w[1].text == "."
            && is_name(w[2].text)
            && matches!(
                w[3].text,
                "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "++" | "--"
            )
    })
}
fn members(source: &str, t: &[Token<'_>], d: &Decl) -> Result<Members> {
    let mut result = Members::default();
    let mut i = d.body_start;
    while i < d.body_end {
        if t[i].kind == TokenKind::Newline || matches!(t[i].text, "," | ";") {
            i += 1;
            continue;
        }
        let start = i;
        let mut is_override = false;
        let mut is_final = false;
        let mut is_static = false;
        let mut is_abstract = false;
        let mut explicit_func = false;
        while i < d.body_end {
            match t[i].text {
                "override" => is_override = true,
                "final" => is_final = true,
                "static" => is_static = true,
                "virtual" => {}
                "abstract" => is_abstract = true,
                "func" => explicit_func = true,
                "pub" | "public" => {}
                _ => break,
            }
            i = skip_lines(t, i + 1);
        }
        if i >= d.body_end {
            return Err(error(
                t[start].range.clone(),
                "expected class member after modifier",
            ));
        }
        let first = i;
        if is_name(t[i].text) && token_is(t, i + 1, ":") {
            if d.interface || is_override || is_final || is_static || is_abstract || explicit_func {
                return Err(error(
                    t[i].range.clone(),
                    "interface/method modifiers cannot be used on a field",
                ));
            }
            let name = t[i].text.to_owned();
            let mut end = i + 2;
            let mut depth = 0i32;
            while end < d.body_end {
                if depth == 0
                    && (t[end].kind == TokenKind::Newline || matches!(t[end].text, "," | ";" | "}"))
                {
                    break;
                }
                if depth == 0 && t[end].text == "{" {
                    return Err(error(
                        t[end].range.clone(),
                        "property observers are not supported in inherited classes",
                    ));
                }
                match t[end].text {
                    "<" | "(" | "[" => depth += 1,
                    ">" | ")" | "]" => depth -= 1,
                    _ => {}
                }
                end += 1;
            }
            if end == i + 2 {
                return Err(error(t[i].range.clone(), "field type is required"));
            }
            result.fields.push(Field {
                name,
                ty: text(source, t, i + 2, end - 1),
                source: text(source, t, i, end - 1),
                at: range(t, start, end - 1),
            });
            i = end;
            continue;
        }
        let mut open = i;
        let mut depth = 0i32;
        while open < d.body_end {
            match t[open].text {
                "<" => depth += 1,
                ">" => depth -= 1,
                "(" if depth == 0 => break,
                "{" | "}" | ";" if depth == 0 => {
                    return Err(error(
                        t[open].range.clone(),
                        "expected method parameter list",
                    ))
                }
                _ => {}
            }
            open += 1;
        }
        if open == d.body_end || open == first || !is_name(t[open - 1].text) {
            return Err(error(
                t[start].range.clone(),
                "expected a typed class method",
            ));
        }
        let name = t[open - 1].text.to_owned();
        let constructor = name == d.name && open == first + 1;
        let last = close(t, open, "(", ")")?;
        let params = text(source, t, open + 1, last.saturating_sub(1));
        let after = skip_lines(t, last + 1);
        let (body, end) = if token_is(t, after, "{") {
            let end = close(t, after, "{", "}")?;
            (
                Some(source[t[after].range.end..t[end].range.start].to_owned()),
                end,
            )
        } else if (d.interface || is_abstract) && (token_is(t, after, ";") || after == d.body_end) {
            (None, if after == d.body_end { last } else { after })
        } else {
            return Err(error(
                t[start].range.clone(),
                "method body required; interface signatures must end with ';'",
            ));
        };
        if constructor {
            if d.interface
                || is_override
                || is_final
                || is_static
                || is_abstract
                || result.constructor.is_some()
            {
                return Err(error(
                    t[start].range.clone(),
                    "invalid or duplicate constructor",
                ));
            }
            result.constructor = Some(Constructor {
                params,
                body: body.unwrap(),
                at: range(t, start, end),
            });
        } else {
            if open == first + 1 {
                return Err(error(
                    t[start].range.clone(),
                    "method return type is required",
                ));
            }
            let ret = text(source, t, first, open - 2);
            let (parameters, receiver, declared_mut) = split_params(&params).map_err(|mut e| {
                e.span = Span::new(t[open].range.start as u32, t[last].range.end as u32);
                e
            })?;
            let static_method = is_static || (explicit_func && !receiver && !d.interface);
            if static_method && receiver {
                return Err(error(
                    t[start].range.clone(),
                    "static method cannot declare self",
                ));
            }
            if d.interface
                && (body.is_some() || is_override || is_final || is_abstract || static_method)
            {
                return Err(error(
                    t[start].range.clone(),
                    "interfaces declare instance method signatures only",
                ));
            }
            let mutating = declared_mut || body.as_deref().is_some_and(mutates_self);
            result.methods.push(Method {
                name,
                result: ret.clone(),
                params,
                signature: Signature {
                    parameters,
                    result: expr::type_from_source(&ret),
                    static_method,
                    mutating,
                },
                body,
                is_override,
                is_final,
                is_abstract,
                at: range(t, start, end),
            });
        }
        i = end + 1;
    }
    Ok(result)
}

#[derive(Clone, Default)]
struct Resolved {
    fields: Vec<Field>,
    methods: BTreeMap<String, Method>,
    helpers: BTreeMap<String, Method>,
    requirements: BTreeMap<String, Method>,
    constructor: Option<Constructor>,
    constructor_source: Option<String>,
}
struct Resolver<'a> {
    source: &'a str,
    tokens: &'a [Token<'a>],
    declarations: BTreeMap<String, Decl>,
    done: BTreeMap<String, Resolved>,
    visiting: BTreeSet<String>,
}
fn ensure_signature(a: &Method, b: &Method, context: &str) -> Result<()> {
    if a.signature != b.signature {
        return Err(error(
            a.at.clone(),
            format!(
                "{context}: incompatible signature for '{}' (expected {:?}, got {:?})",
                a.name, b.signature, a.signature
            ),
        ));
    }
    Ok(())
}
fn parameter_names(source: &str) -> Result<Vec<String>> {
    let t = lex(source);
    let mut names = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, tok) in t.iter().enumerate() {
        match tok.text {
            "<" | "(" | "[" => depth += 1,
            ">" | ")" | "]" => depth -= 1,
            ":" if depth == 0 => {
                let Some(name) = t[start..i].iter().rev().find(|s| is_name(s.text)) else {
                    return Err(error(tok.range.clone(), "invalid constructor argument"));
                };
                names.push(name.text.to_owned());
            }
            "," if depth == 0 => start = i + 1,
            _ => {}
        }
    }
    Ok(names)
}
fn default_field(f: &Field) -> Result<&'static str> {
    let normalized = expr::type_from_source(&f.ty);
    match normalized {
        Type::Int=>Ok("0"), Type::Bool=>Ok("false"),
        _=>Err(error(f.at.clone(),format!("inherited constructors currently require defaultable int/bool fields; '{}' has '{}'",f.name,f.ty)))
    }
}
fn concrete_ctor(d: &Decl, fields: &[Field], ctor: &Constructor) -> Result<Option<String>> {
    // Preserve legacy Rust-only constructors on non-scalar layouts. The
    // portable scalar branch executes the whole constructor (not only the
    // legacy Rust parser's direct field-assignment projection).
    let mut values = Vec::new();
    for field in fields {
        let Ok(value) = default_field(field) else {
            return Ok(None);
        };
        values.push(format!("{}: {value}", field.name));
    }
    let name = "__mika_constructed_self";
    if lex(&ctor.params)
        .iter()
        .chain(lex(&ctor.body).iter())
        .any(|t| t.text == name)
    {
        return Err(error(
            ctor.at.clone(),
            "reserved internal constructor identifier",
        ));
    }
    if lex(&ctor.body)
        .iter()
        .any(|t| t.text == "return" || t.text == "super")
    {
        return Err(error(
            ctor.at.clone(),
            "portable constructors cannot contain return or an unbound super",
        ));
    }
    Ok(Some(format!(
        "static {} new({}) {{\nmut {name} = {} {{ {} }}\n{}\nreturn {name}\n}}",
        d.name,
        ctor.params,
        d.name,
        values.join(", "),
        replace_self(&ctor.body, name)
    )))
}
fn replace_tokens(source: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|(r, _)| r.start);
    let mut s = String::new();
    let mut pos = 0;
    for (r, replacement) in edits {
        if r.start < pos {
            continue;
        }
        s.push_str(&source[pos..r.start]);
        s.push_str(&replacement);
        pos = r.end;
    }
    s.push_str(&source[pos..]);
    s
}
fn replace_self(source: &str, name: &str) -> String {
    let t = lex(source);
    // Do not rewrite literals. The object's field statements are resolved by
    // the same parser/native checked record lowering as any other locals.
    let edits = t
        .iter()
        .filter(|t| t.text == "self")
        .map(|t| (t.range.clone(), name.to_owned()))
        .collect();
    replace_tokens(source, edits)
}
fn method_source(m: &Method) -> String {
    let modifier = if m.signature.static_method {
        "static "
    } else {
        ""
    };
    let (_, receiver, _) = split_params(&m.params).unwrap_or_default();
    let params = if !m.signature.static_method {
        let recv = if m.signature.mutating {
            "&mut self"
        } else {
            "&self"
        };
        let rest = if receiver {
            let tokens = lex(&m.params);
            tokens
                .iter()
                .find(|t| t.text == ",")
                .map_or("", |comma| &m.params[comma.range.end..])
                .trim()
        } else {
            m.params.trim()
        };
        if rest.is_empty() {
            recv.to_owned()
        } else {
            format!("{recv}, {rest}")
        }
    } else {
        m.params.clone()
    };
    // Explicit func with a receiver supports generic return types in the Rust
    // class lowerer; ordinary simple returns use the same form.
    format!(
        "{modifier}func {} {}({params}) {{\n{}\n}}",
        m.result,
        m.name,
        m.body.as_deref().unwrap_or("")
    )
}
fn super_methods(
    d: &Decl,
    method: &mut Method,
    base: Option<&Resolved>,
    helpers: &mut BTreeMap<String, Method>,
) -> Result<()> {
    let Some(body) = method.body.as_ref() else {
        return Ok(());
    };
    let t = lex(body);
    let mut edits = Vec::new();
    for (i, tok) in t.iter().enumerate() {
        if tok.text != "super" {
            continue;
        }
        let Some(parent) = d.parent.as_deref() else {
            return Err(error(method.at.clone(), "super requires a base class"));
        };
        let Some(base) = base else {
            return Err(error(method.at.clone(), "missing base class"));
        };
        if method.signature.static_method || !token_is(&t, i + 1, ".") || !token_is(&t, i + 3, "(")
        {
            return Err(error(
                method.at.clone(),
                "use super.method(...) inside an instance method",
            ));
        }
        let name = t.get(i + 2).map(|t| t.text).unwrap_or("");
        let Some(original) = base.methods.get(name) else {
            return Err(error(
                method.at.clone(),
                format!("base class '{parent}' has no method '{name}'"),
            ));
        };
        if original.signature.static_method
            || original.body.is_none()
            || original.signature.mutating
        {
            return Err(error(
                method.at.clone(),
                "super calls require a concrete non-mutating instance method",
            ));
        }
        let helper_name = format!("__mika_super_{parent}_{name}");
        let mut helper = original.clone();
        helper.name = helper_name.clone();
        helpers.insert(helper_name.clone(), helper);
        edits.push((
            tok.range.start..t[i + 2].range.end,
            format!("self.{helper_name}"),
        ));
    }
    method.body = Some(replace_tokens(body, edits));
    Ok(())
}
fn inherited_ctor(
    d: &Decl,
    resolved: &Resolved,
    base: &Resolved,
    ctor: Option<&Constructor>,
) -> Result<Option<(Constructor, String)>> {
    let Some(parent) = d.parent.as_ref() else {
        return Ok(None);
    };
    let base_ctor = base.constructor.as_ref();
    let (params, args, rest, at) = if let Some(ctor) = ctor {
        let tokens = lex(&ctor.body);
        let i = skip_lines(&tokens, 0);
        if !token_is(&tokens, i, "super") {
            if tokens.iter().any(|t| t.text == "super") {
                return Err(error(
                    ctor.at.clone(),
                    "super(...) must be the first statement in a constructor",
                ));
            }
            if base_ctor.is_some()
                || base
                    .methods
                    .get("new")
                    .is_some_and(|m| m.signature.static_method)
            {
                return Err(error(
                    ctor.at.clone(),
                    format!("constructor of '{}' must call super(...) first", d.name),
                ));
            }
            return Ok(None);
        }
        if !token_is(&tokens, i + 1, "(") {
            return Err(error(
                ctor.at.clone(),
                "expected super(...) constructor call",
            ));
        }
        let end = close(&tokens, i + 1, "(", ")")?;
        let args = text(&ctor.body, &tokens, i + 2, end.saturating_sub(1));
        let rest = ctor.body[tokens[end].range.end..]
            .trim_start_matches(|c: char| c.is_whitespace() || c == ';')
            .to_owned();
        if lex(&rest)
            .iter()
            .any(|t| t.text == "super" || t.text == "return")
        {
            return Err(error(
                ctor.at.clone(),
                "constructor after super cannot contain another super or return",
            ));
        }
        if base_ctor.is_none()
            && !base
                .methods
                .get("new")
                .is_some_and(|m| m.signature.static_method)
        {
            return Err(error(ctor.at.clone(), "base class has no constructor"));
        }
        (ctor.params.clone(), args, rest, ctor.at.clone())
    } else if let Some(base_ctor) = base_ctor {
        (
            base_ctor.params.clone(),
            parameter_names(&base_ctor.params)?.join(", "),
            String::new(),
            d.range.clone(),
        )
    } else {
        return Ok(None);
    };
    let names = ["__mika_parent_obj", "__mika_child_obj"];
    if lex(&params)
        .iter()
        .chain(lex(&rest).iter())
        .any(|t| names.contains(&t.text))
    {
        return Err(error(
            at.clone(),
            "reserved internal constructor identifier",
        ));
    }
    let mut fields = Vec::new();
    for f in &resolved.fields {
        let val = if base.fields.iter().any(|bf| bf.name == f.name) {
            format!("{}.{}", names[0], f.name)
        } else {
            default_field(f)?.to_owned()
        };
        fields.push(format!("{}: {val}", f.name));
    }
    let source=format!("static {} new({params}) {{\n {} = {parent}::new({args})\n mut {} = {} {{ {} }}\n {}\n return {}\n}}",d.name,names[0],names[1],d.name,fields.join(", "),replace_self(&rest,names[1]),names[1]);
    Ok(Some((
        Constructor {
            params,
            body: String::new(),
            at,
        },
        source,
    )))
}
impl<'a> Resolver<'a> {
    fn resolve(
        &mut self,
        name: &str,
        reference: &Range<usize>,
        kind_interface: bool,
    ) -> Result<Resolved> {
        let Some(d) = self.declarations.get(name).cloned() else {
            return Err(error(reference.clone(),format!("unknown {} '{name}' (inheritance declarations must be in the same source file)",if kind_interface {"interface"}else{"base class"})));
        };
        if d.interface != kind_interface {
            return Err(error(
                reference.clone(),
                format!(
                    "'{name}' is not an {}",
                    if kind_interface { "interface" } else { "class" }
                ),
            ));
        }
        if let Some(r) = self.done.get(name) {
            return Ok(r.clone());
        }
        if self.visiting.len() >= 64 {
            return Err(error(reference.clone(), "inheritance depth exceeds 64"));
        }
        if !self.visiting.insert(name.to_owned()) {
            return Err(error(
                reference.clone(),
                format!("inheritance cycle involving '{name}'"),
            ));
        }
        if d.generic {
            return Err(error(
                d.range.clone(),
                "generic inheritance declarations are not supported yet",
            ));
        }
        let own = members(self.source, self.tokens, &d)?;
        let mut out = Resolved::default();
        let mut base = None;
        if let Some(parent) = d.parent.as_deref() {
            let b = self.resolve(parent, &d.range, false)?;
            if self.declarations[parent].final_class {
                return Err(error(
                    d.range.clone(),
                    format!("cannot extend final class '{parent}'"),
                ));
            }
            out = b.clone();
            out.constructor = None;
            out.constructor_source = None;
            out.methods.remove("new");
            base = Some(b);
        }
        for interface in &d.interfaces {
            let r = self.resolve(interface, &d.range, true)?;
            for (name, method) in r.requirements {
                if let Some(prev) = out.requirements.get(&name) {
                    ensure_signature(&method, prev, "conflicting interface contracts")?;
                }
                out.requirements.insert(name, method);
            }
        }
        let mut local = BTreeSet::new();
        for field in own.fields {
            if !local.insert(field.name.clone())
                || out.fields.iter().any(|f| f.name == field.name)
                || out.methods.contains_key(&field.name)
            {
                return Err(error(
                    field.at.clone(),
                    format!("duplicate or inherited field '{}'", field.name),
                ));
            }
            if field.name.starts_with("__mika_super_") {
                return Err(error(
                    field.at.clone(),
                    "reserved inheritance member prefix",
                ));
            }
            out.fields.push(field);
        }
        for mut method in own.methods {
            if method.name.starts_with("__mika_super_")
                || !local.insert(method.name.clone())
                || out.fields.iter().any(|f| f.name == method.name)
            {
                return Err(error(
                    method.at.clone(),
                    format!("duplicate or reserved member '{}'", method.name),
                ));
            }
            if d.interface {
                if let Some(prev) = out.requirements.get(&method.name) {
                    ensure_signature(&method, prev, "conflicting interface signature")?;
                }
                out.requirements.insert(method.name.clone(), method);
                continue;
            }
            if (method.is_abstract || method.body.is_none())
                && (!d.abstract_class
                    || !method.is_abstract
                    || method.body.is_some()
                    || method.is_final
                    || method.signature.static_method)
            {
                return Err(error(
                    method.at.clone(),
                    "abstract methods must be bodyless non-static, non-final methods on an abstract class",
                ));
            }
            let inherited = out.methods.get(&method.name);
            if let Some(prev) = inherited {
                if prev.is_final {
                    return Err(error(
                        method.at.clone(),
                        format!("cannot override final method '{}'", method.name),
                    ));
                }
                if prev.signature.static_method || method.signature.static_method {
                    return Err(error(
                        method.at.clone(),
                        format!("static method '{}' cannot be overridden", method.name),
                    ));
                }
                if !method.is_override {
                    return Err(error(
                        method.at.clone(),
                        format!(
                            "method '{}' overrides a base method; use override",
                            method.name
                        ),
                    ));
                }
                ensure_signature(&method, prev, "invalid override")?;
            } else if method.is_override && !out.requirements.contains_key(&method.name) {
                return Err(error(
                    method.at.clone(),
                    format!(
                        "override method '{}' has no matching base or interface declaration",
                        method.name
                    ),
                ));
            }
            if method.is_abstract {
                if let Some(prev) = out.requirements.get(&method.name) {
                    ensure_signature(&method, prev, "abstract contract")?;
                }
                out.requirements.insert(method.name.clone(), method.clone());
            } else {
                super_methods(&d, &mut method, base.as_ref(), &mut out.helpers)?;
            }
            out.methods.insert(method.name.clone(), method);
        }
        if !d.interface {
            for (name, m) in &out.requirements {
                let Some(actual) = out.methods.get(name) else {
                    if d.abstract_class {
                        continue;
                    }
                    return Err(error(
                        d.range.clone(),
                        format!(
                            "class '{}' does not implement required method '{name}'",
                            d.name
                        ),
                    ));
                };
                ensure_signature(actual, m, "interface contract")?;
                if actual.body.is_none() && !d.abstract_class {
                    return Err(error(
                        d.range.clone(),
                        format!(
                            "concrete class '{}' must implement abstract method '{name}'",
                            d.name
                        ),
                    ));
                }
            }
            if own.constructor.is_some() && out.methods.contains_key("new") {
                return Err(error(
                    d.range.clone(),
                    "cannot declare both a constructor and a new method",
                ));
            }
            if let Some(b) = base.as_ref() {
                if let Some((ctor, source)) = inherited_ctor(&d, &out, b, own.constructor.as_ref())?
                {
                    out.constructor = Some(ctor);
                    out.constructor_source = Some(source);
                } else {
                    out.constructor = own.constructor;
                }
            } else {
                out.constructor = own.constructor;
            }
            if out.constructor_source.is_none() {
                if let Some(ctor) = &out.constructor {
                    out.constructor_source = concrete_ctor(&d, &out.fields, ctor)?;
                }
            }
        }
        self.visiting.remove(name);
        self.done.insert(name.into(), out.clone());
        Ok(out)
    }
}
#[derive(Debug)]
pub struct Lowered<'a> {
    pub source: Cow<'a, str>,
    pub classes: BTreeMap<String, Vec<crate::ast::ClassMember>>,
    ranges: Vec<(Range<usize>, Range<usize>, bool)>,
}
impl Lowered<'_> {
    pub fn original_span(&self, span: Span) -> Span {
        let map = |offset: u32, end: bool| -> u32 {
            let offset = offset as usize;
            let pos = if end {
                offset.saturating_sub(1)
            } else {
                offset
            };
            if let Some((out, orig, generated)) =
                self.ranges.iter().find(|(out, _, _)| out.contains(&pos))
            {
                if *generated {
                    if end {
                        orig.end as u32
                    } else {
                        orig.start as u32
                    }
                } else {
                    (orig.start + (offset.saturating_sub(out.start)).min(orig.len())) as u32
                }
            } else {
                offset as u32
            }
        };
        Span::new(map(span.start, false), map(span.end, true))
    }
}
fn editor_params(source: &str, at: Span, receiver: bool) -> Vec<crate::ast::Param> {
    let tokens = lex(source);
    let mut result = Vec::new();
    if receiver {
        result.push(crate::ast::Param {
            name: "self".into(),
            type_name: None,
            span: at,
        });
    }
    let mut depth = 0i32;
    let mut begin = 0;
    for end in 0..=tokens.len() {
        if end < tokens.len() && !(tokens[end].text == "," && depth == 0) {
            match tokens[end].text {
                "<" | "(" | "[" => depth += 1,
                ">" | ")" | "]" => depth -= 1,
                _ => {}
            }
            continue;
        }
        let part = &tokens[begin..end];
        if let Some(colon) = part.iter().position(|t| t.text == ":") {
            if let (Some(name), Some(first), Some(last)) = (
                part[..colon].iter().rev().find(|t| is_name(t.text)),
                part.get(colon + 1),
                part.last(),
            ) {
                result.push(crate::ast::Param {
                    name: name.text.to_owned(),
                    type_name: Some(source[first.range.start..last.range.end].trim().to_owned()),
                    span: at,
                });
            }
        }
        begin = end + 1;
    }
    result
}
fn editor_members(resolved: &Resolved, interface: bool) -> Vec<crate::ast::ClassMember> {
    let span = |at: &Range<usize>| Span::new(at.start as u32, at.end as u32);
    let mut items = Vec::new();
    for f in &resolved.fields {
        items.push(crate::ast::ClassMember::Field {
            name: f.name.clone(),
            type_name: Some(f.ty.clone()),
            span: span(&f.at),
        });
    }
    if let Some(ctor) = &resolved.constructor {
        let at = span(&ctor.at);
        items.push(crate::ast::ClassMember::Constructor {
            params: editor_params(&ctor.params, at, false),
            span: at,
            body: None,
        });
    }
    let methods = if interface {
        &resolved.requirements
    } else {
        &resolved.methods
    };
    for m in methods.values() {
        let at = span(&m.at);
        items.push(crate::ast::ClassMember::Method {
            name: m.name.clone(),
            params: editor_params(&m.params, at, !m.signature.static_method),
            return_type: Some(m.result.clone()),
            span: at,
            body: None,
        });
    }
    items
}
pub fn lower_source(source: &str) -> Result<Lowered<'_>> {
    if ![
        "extends",
        "implements",
        "interface",
        "override",
        "virtual",
        "final",
        "abstract",
    ]
    .iter()
    .any(|s| source.contains(s))
    {
        return Ok(Lowered {
            source: Cow::Borrowed(source),
            classes: BTreeMap::new(),
            ranges: Vec::new(),
        });
    }
    let tokens = lex(source);
    if !tokens.iter().any(|t| {
        matches!(
            t.text,
            "extends" | "implements" | "interface" | "override" | "virtual" | "final" | "abstract"
        )
    }) {
        return Ok(Lowered {
            source: Cow::Borrowed(source),
            classes: BTreeMap::new(),
            ranges: Vec::new(),
        });
    }
    let declarations = declarations(&tokens)?;
    if !declarations.iter().any(|d| d.special) {
        return Ok(Lowered {
            source: Cow::Borrowed(source),
            classes: BTreeMap::new(),
            ranges: Vec::new(),
        });
    }
    let mut all = BTreeMap::new();
    for d in declarations {
        if all.insert(d.name.clone(), d.clone()).is_some() {
            return Err(error(
                d.range.clone(),
                format!("duplicate class or interface '{}'", d.name),
            ));
        }
    }
    let targets: Vec<_> = all.values().filter(|d| d.special).cloned().collect();
    // No abstract class value can be constructed directly in this source.
    // Internal base construction generated below is intentionally exempt.
    for (i, token) in tokens.iter().enumerate() {
        if all.get(token.text).is_some_and(|d| d.abstract_class) {
            let direct_ctor = token_is(&tokens, i + 1, "::") && token_is(&tokens, i + 2, "new");
            let direct_literal = token_is(&tokens, i + 1, "{")
                && (i == 0 || !matches!(tokens[i - 1].text, "class" | "extends" | "implements"));
            if direct_ctor || direct_literal {
                return Err(error(
                    token.range.clone(),
                    format!("cannot instantiate abstract class '{}'", token.text),
                ));
            }
        }
    }
    let mut resolver = Resolver {
        source,
        tokens: &tokens,
        declarations: all,
        done: BTreeMap::new(),
        visiting: BTreeSet::new(),
    };
    for d in &targets {
        resolver.resolve(&d.name, &d.range, d.interface)?;
    }
    let mut edits = Vec::new();
    let mut classes = BTreeMap::new();
    for (name, resolved) in &resolver.done {
        let d = &resolver.declarations[name];
        classes.insert(name.clone(), editor_members(resolved, d.interface));
        if d.interface
            || (d.abstract_class
                && resolved.fields.is_empty()
                && resolved.constructor.is_none()
                && !resolved.methods.values().any(|m| m.signature.static_method))
        {
            // Preserve newlines for diagnostics outside generated classes.
            let masked = source[d.range.clone()]
                .chars()
                .map(|c| if c == '\n' || c == '\r' { c } else { ' ' })
                .collect::<String>();
            edits.push((d.range.clone(), masked));
            continue;
        }
        let mut body = format!("class {} {{\n", d.name);
        for f in &resolved.fields {
            body.push_str("    ");
            body.push_str(&f.source);
            body.push('\n');
        }
        if let Some(code) = &resolved.constructor_source {
            body.push_str(code);
            body.push('\n');
        } else if let Some(ctor) = &resolved.constructor {
            body.push_str(&format!(
                "{}({}) {{\n{}\n}}\n",
                d.name, ctor.params, ctor.body
            ));
        }
        for method in resolved
            .methods
            .values()
            .chain(resolved.helpers.values())
            .filter(|m| m.body.is_some())
        {
            body.push_str(&method_source(method));
            body.push('\n');
        }
        body.push_str("}\n");
        edits.push((d.range.clone(), body));
    }
    edits.sort_by_key(|(r, _)| r.start);
    let mut out = String::new();
    let mut ranges = Vec::new();
    let mut pos = 0;
    for (r, body) in edits {
        if pos < r.start {
            let start = out.len();
            out.push_str(&source[pos..r.start]);
            ranges.push((start..out.len(), pos..r.start, false));
        }
        let start = out.len();
        out.push_str(&body);
        ranges.push((start..out.len(), r.clone(), true));
        pos = r.end;
        if out.len() > 8 * 1024 * 1024 {
            return Err(error(r, "inheritance expansion exceeds 8 MiB"));
        }
    }
    let start = out.len();
    out.push_str(&source[pos..]);
    if pos < source.len() {
        ranges.push((start..out.len(), pos..source.len(), false));
    }
    Ok(Lowered {
        source: Cow::Owned(out),
        classes,
        ranges,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const POSITIVE: &str = include_str!("../../../examples/mikasa/inheritance.mika");
    #[test]
    fn resolves_inheritance_interfaces_and_super() {
        let lowered = lower_source(POSITIVE).unwrap();
        assert!(lowered.source.contains("class Grandchild"));
        assert!(lowered.source.contains("__mika_super_Child_value"));
        assert!(lowered.source.contains("count: int"));
        assert!(!lowered.source.contains("implements Identified"));
        let program = crate::program::parse_program(POSITIVE);
        assert!(
            program.errors.is_empty(),
            "{:?}\n{}",
            program.errors,
            lowered.source
        );
    }
    #[test]
    fn rejects_bad_contracts_and_cycles() {
        for (source, expected) in [
            ("class A extends Nope { x: int }","unknown base"),
            ("class A extends B { x: int } class B extends A { y: int }","cycle"),
            ("interface I { int f(); } class A implements I { x: int }","does not implement"),
            ("interface I { bool f(); } class A implements I { int f() { return 1 } }","incompatible signature"),
            ("class A { int f() { return 1 } } class B extends A { int f() { return 2 } }","use override"),
            ("class A { final int f() { return 1 } } class B extends A { override int f() { return 2 } }","final method"),
            ("final class A { x: int } class B extends A { y: int }","final class"),
            ("class A { x: int } class B extends A { x: int }","inherited field"),
            ("class A { override int f() { return 1 } }","no matching"),
            ("class A { virtual int f() { return 1 } } class B extends A { override bool f() { return true } }","incompatible signature"),
            ("abstract class A { abstract int f(); } class B extends A { x:int }","must implement abstract method"),
            ("abstract class A { x:int } func main() { a = A { x: 1 } }","cannot instantiate abstract"),
            ("abstract final class A { x:int }","both abstract and final"),
        ] {
            let result=lower_source(source).unwrap_err();
            assert!(result.message.contains(expected), "{}: {:?}", source,result);
        }
    }
    #[test]
    fn ordinary_class_and_string_literals_remain_unchanged() {
        let source =
            "class Plain { x: int }\nfunc main() { println(\"interface A extends B override\") }";
        assert_eq!(lower_source(source).unwrap().source, source);
    }
}
