//! A tolerant token outline of a source file: declarations with their
//! written types, read even where the full parser gives up.

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ident,
    Number,
    Str,
    Char,
    Punct,
    /// The dot of `module.member`, read as a path separator.
    ModuleDot,
}

#[derive(Debug, Clone, Copy)]
pub struct Tok {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
    /// Index of the matching bracket, or `usize::MAX`.
    pub pair: usize,
    pub newline: bool,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: Option<String>,
    pub at: usize,
}

#[derive(Debug, Clone)]
pub struct Func {
    pub name: String,
    pub name_tok: usize,
    pub params: Vec<Param>,
    pub ret: Option<String>,
    pub generics: Vec<String>,
    pub header: String,
    pub start: usize,
    pub body: Option<(usize, usize)>,
    pub is_static: bool,
}

#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub ty: String,
    pub at: usize,
}

#[derive(Debug, Clone)]
pub struct Variant {
    pub name: String,
    pub fields: Vec<String>,
    pub named: Vec<Field>,
    pub text: String,
    pub at: usize,
}

#[derive(Debug, Clone, Default)]
pub struct TypeDecl {
    pub name: String,
    pub kind: &'static str,
    pub generics: Vec<String>,
    pub fields: Vec<Field>,
    pub methods: Vec<Func>,
    pub variants: Vec<Variant>,
    pub at: usize,
    pub declared: bool,
}

#[derive(Debug, Clone)]
pub struct Global {
    pub ty: Option<String>,
    pub value: (usize, usize),
    pub at: usize,
    pub text: String,
}

#[derive(Default)]
pub struct Outline {
    pub toks: Vec<Tok>,
    pub funcs: HashMap<String, Func>,
    pub types: HashMap<String, TypeDecl>,
    pub globals: HashMap<String, Global>,
    pub aliases: HashMap<String, String>,
    /// Every function body: (open, close, owner).
    pub bodies: Vec<(usize, usize, Option<String>, String)>,
    /// Whether the file spells numbers the Rust way.
    pub rust_numbers: bool,
}

pub fn lex(src: &str) -> Vec<Tok> {
    let b = src.as_bytes();
    let mut out: Vec<Tok> = Vec::new();
    let mut i = 0;
    let mut newline = true;
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80;
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            newline = true;
            i += 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let mut depth = 0;
            while i < b.len() {
                if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            continue;
        }
        let start = i;
        let kind;
        let raw_at = if c == b'r' {
            Some(i)
        } else if c == b'b' && b.get(i + 1) == Some(&b'r') {
            Some(i + 1)
        } else {
            None
        };
        let raw = raw_at.and_then(|r| {
            let hashes = b[r + 1..].iter().take_while(|&&x| x == b'#').count();
            (b.get(r + 1 + hashes) == Some(&b'"')).then_some((r + 2 + hashes, hashes))
        });
        if let Some((body, hashes)) = raw {
            let close = format!("\"{}", "#".repeat(hashes));
            i = src[body..]
                .find(&close)
                .map_or(b.len(), |e| body + e + close.len());
            kind = Kind::Str;
        } else if c == b'"' || (c == b'b' && b.get(i + 1) == Some(&b'"')) {
            i += if c == b'b' { 2 } else { 1 };
            while i < b.len() && b[i] != b'"' {
                if b[i] == b'\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(b.len());
            kind = Kind::Str;
        } else if c == b'\'' || (c == b'b' && b.get(i + 1) == Some(&b'\'')) {
            let q = if c == b'b' { i + 1 } else { i };
            let rest = &src[q + 1..];
            let len = match rest.chars().next() {
                Some('\\') => rest.get(2..).and_then(|r| r.find('\'')).map(|n| n + 2),
                Some(ch) => Some(ch.len_utf8()),
                None => None,
            };
            if let Some(len) = len.filter(|&l| l < 12 && rest.as_bytes().get(l) == Some(&b'\'')) {
                i = q + 1 + len + 1;
                kind = Kind::Char;
            } else {
                i = q + 1;
                while i < b.len() && ident(b[i]) {
                    i += 1;
                }
                kind = Kind::Punct;
            }
        } else if c.is_ascii_digit() {
            while i < b.len() {
                let x = b[i];
                if x.is_ascii_alphanumeric()
                    || x == b'_'
                    || x == b'.'
                        && b.get(i + 1).is_some_and(u8::is_ascii_digit)
                        && !src[start..i].contains('.')
                {
                    i += 1;
                } else {
                    break;
                }
            }
            kind = Kind::Number;
        } else if ident(c) {
            while i < b.len() && ident(b[i]) {
                i += 1;
            }
            kind = Kind::Ident;
        } else {
            let rest = &b[i..];
            let ops: [&[u8]; 22] = [
                b"..=", b"::", b"->", b"=>", b"==", b"!=", b"<=", b">=", b"&&", b"||", b"..",
                b"?.", b"??", b"+=", b"-=", b"*=", b"/=", b"%=", b"++", b"--", b"|=", b"&=",
            ];
            i += ops
                .iter()
                .find(|op| rest.starts_with(op))
                .map_or(1, |op| op.len());
            kind = Kind::Punct;
        }
        out.push(Tok {
            kind,
            start,
            end: i,
            pair: usize::MAX,
            newline,
        });
        newline = false;
    }
    let mut stack: Vec<usize> = Vec::new();
    for k in 0..out.len() {
        if out[k].kind != Kind::Punct {
            continue;
        }
        match &src[out[k].start..out[k].end] {
            "(" | "[" | "{" => stack.push(k),
            close @ (")" | "]" | "}") => {
                let open = match close {
                    ")" => "(",
                    "]" => "[",
                    _ => "{",
                };
                if let Some(pos) = stack
                    .iter()
                    .rposition(|&o| &src[out[o].start..out[o].end] == open)
                {
                    let o = stack[pos];
                    stack.truncate(pos);
                    out[o].pair = k;
                    out[k].pair = o;
                }
            }
            _ => {}
        }
    }
    if src.contains("import") {
        use mikasa_syntax::module_access::{accesses, module_names, Word};
        let words: Vec<Word> = out
            .iter()
            .map(|t| Word {
                text: &src[t.start..t.end],
                newline: t.newline,
                literal: matches!(t.kind, Kind::Str | Kind::Char | Kind::Number),
            })
            .collect();
        let names = module_names(&words);
        for access in accesses(&words, &names) {
            if access.dotted {
                out[access.separator].kind = Kind::ModuleDot;
            }
        }
    }
    out
}

/// Read-only view over an outline and its source.
#[derive(Clone, Copy)]
pub struct View<'a> {
    pub src: &'a str,
    pub toks: &'a [Tok],
}

impl<'a> View<'a> {
    pub fn t(&self, i: usize) -> &'a str {
        match self.toks.get(i) {
            Some(t) if t.kind == Kind::ModuleDot => "::",
            Some(t) => &self.src[t.start..t.end],
            None => "",
        }
    }
    pub fn is(&self, i: usize, s: &str) -> bool {
        self.t(i) == s
    }
    pub fn ident(&self, i: usize) -> bool {
        self.toks.get(i).is_some_and(|t| t.kind == Kind::Ident)
    }
    pub fn kind(&self, i: usize) -> Kind {
        match self.toks.get(i) {
            Some(t) if t.kind != Kind::ModuleDot => t.kind,
            _ => Kind::Punct,
        }
    }
    pub fn close(&self, i: usize) -> Option<usize> {
        let p = self.toks.get(i)?.pair;
        (p != usize::MAX && p > i).then_some(p)
    }
    pub fn open(&self, i: usize) -> Option<usize> {
        let p = self.toks.get(i)?.pair;
        (p != usize::MAX && p < i).then_some(p)
    }
    pub fn text(&self, a: usize, b: usize) -> String {
        if a >= b || b > self.toks.len() {
            return String::new();
        }
        let raw = &self.src[self.toks[a].start..self.toks[b - 1].end];
        raw.split_whitespace().collect::<Vec<_>>().join(" ")
    }
    pub fn ty(&self, a: usize, b: usize) -> Option<String> {
        let mut out = String::new();
        let mut prev = "";
        for i in a..b.min(self.toks.len()) {
            let s = self.t(i);
            if s.starts_with('\'') && self.kind(i) == Kind::Punct {
                continue;
            }
            if s == "," && prev.is_empty() {
                continue;
            }
            let word = |x: &str| {
                x.chars()
                    .next()
                    .is_some_and(|c| c.is_alphanumeric() || c == '_')
            };
            if prev == "," || (word(prev) && (word(s) || s == "&" || s == "(" || s == "[")) {
                out.push(' ');
            }
            out.push_str(s);
            prev = s;
        }
        let out = out.replace("<,", "<").replace(",>", ">").replace(",)", ")");
        let out = out.trim().to_owned();
        (!out.is_empty()).then(|| normalize(&out))
    }
    /// Skip a `<...>` group starting at `i`.
    pub fn angle_end(&self, i: usize) -> Option<usize> {
        if !self.is(i, "<") {
            return None;
        }
        let mut depth = 0;
        let mut k = i;
        while k < self.toks.len() && k < i + 200 {
            match self.t(k) {
                "<" => depth += 1,
                ">" => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(k);
                    }
                }
                ";" | "{" | "}" | "=" => return None,
                "(" | "[" => k = self.close(k)?,
                _ => {}
            }
            k += 1;
        }
        None
    }
    /// Split `a..b` on top-level commas.
    pub fn split(&self, a: usize, b: usize, angles: bool) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut start = a;
        let mut k = a;
        while k < b {
            match self.t(k) {
                "(" | "[" | "{" => {
                    if let Some(c) = self.close(k) {
                        k = c;
                    }
                }
                "<" if angles => {
                    if let Some(c) = self.angle_end(k) {
                        k = c;
                    }
                }
                "|" if !angles && self.closure_start(k) => {
                    if let Some(c) = self.closure_bar(k, b) {
                        k = c;
                    }
                }
                "," => {
                    if start < k {
                        out.push((start, k));
                    }
                    start = k + 1;
                }
                _ => {}
            }
            k += 1;
        }
        if start < b {
            out.push((start, b));
        }
        out
    }
    pub fn closure_start(&self, i: usize) -> bool {
        let s = self.t(i);
        if s != "|" && s != "||" {
            return false;
        }
        if i == 0 {
            return true;
        }
        matches!(
            self.t(i - 1),
            "(" | "," | "=" | "=>" | "move" | "return" | "{" | "[" | ":" | ";" | "async"
        ) || (self.toks[i].newline
            && !(s == "||"
                && (matches!(self.t(i - 1), ")" | "]")
                    || matches!(self.kind(i - 1), Kind::Str | Kind::Number | Kind::Char)
                    || (self.ident(i - 1) && !matches!(self.t(i - 1), "in" | "if" | "while")))))
    }
    pub fn closure_bar(&self, i: usize, limit: usize) -> Option<usize> {
        if self.is(i, "||") {
            return Some(i);
        }
        let mut k = i + 1;
        while k < limit {
            match self.t(k) {
                "|" => return Some(k),
                "(" | "[" => k = self.close(k)?,
                "<" => k = self.angle_end(k)?,
                "{" | "}" | ";" | "=" => return None,
                _ => {}
            }
            k += 1;
        }
        None
    }
    /// End of a binding statement whose annotation follows `name_end`.
    /// Commas inside `Map<K, V>` do not end the statement.
    pub fn binding_end(&self, i: usize, name_end: usize, limit: usize) -> usize {
        let end = self.stmt_end(i, limit);
        if !self.is(name_end, ":") || !self.is(end, ",") {
            return end;
        }
        let mut j = name_end + 1;
        while j < limit && (j == name_end + 1 || !self.toks[j].newline) {
            match self.t(j) {
                "=" => return self.stmt_end(j, limit),
                "<" => j = self.angle_end(j).unwrap_or(j),
                "(" | "[" => j = self.close(j).unwrap_or(j),
                ";" | "{" | "}" | ")" | "]" | "," => break,
                _ => {}
            }
            j += 1;
        }
        end
    }

    /// End of the expression or statement that starts at `i`.
    pub fn stmt_end(&self, i: usize, limit: usize) -> usize {
        let mut k = i;
        while k < limit {
            let s = self.t(k);
            if k > i {
                if s == ";" || s == "," {
                    return k;
                }
                if self.toks[k].newline {
                    let prev = self.t(k - 1);
                    let continues = matches!(
                        s,
                        "." | "?." | "::" | "&&" | "||" | "else" | "=>" | "?" | ":" | "??"
                    ) || matches!(
                        prev,
                        "=" | "."
                            | "::"
                            | "+"
                            | "-"
                            | "*"
                            | "/"
                            | "%"
                            | "&&"
                            | "=="
                            | "!="
                            | "<"
                            | ">"
                            | "<="
                            | ">="
                            | "=>"
                            | "|"
                            | "->"
                            | "??"
                            | ":"
                            | "as"
                            | "in"
                    ) || (prev == "||" && !self.closure_start(k - 1));
                    if !continues {
                        return k;
                    }
                }
            }
            if matches!(s, "(" | "[" | "{") {
                match self.close(k) {
                    Some(c) if c < limit => k = c,
                    _ => return limit,
                }
            } else if matches!(s, ")" | "]" | "}") {
                return k;
            } else if s == "|" && self.closure_start(k) {
                if let Some(c) = self.closure_bar(k, limit) {
                    k = c;
                }
            } else if s == "::" && self.is(k + 1, "<") {
                if let Some(c) = self.angle_end(k + 1) {
                    k = c;
                }
            }
            k += 1;
        }
        limit
    }
}

pub fn normalize(ty: &str) -> String {
    let ty = ty.trim();
    if let Some(inner) = ty.strip_suffix('?') {
        return format!("Option<{}>", inner.trim());
    }
    ty.to_owned()
}

impl Outline {
    pub fn new(src: &str) -> Self {
        let toks = lex(src);
        let v = View { src, toks: &toks };
        let mut o = Outline::default();
        o.items(v, 0, toks.len());
        o.rust_numbers = [": usize", ": i64", "func usize", "func i64"]
            .iter()
            .any(|s| src.contains(s));
        o.toks = toks;
        o
    }

    pub fn view<'a>(&'a self, src: &'a str) -> View<'a> {
        View {
            src,
            toks: &self.toks,
        }
    }

    fn items(&mut self, v: View, mut i: usize, end: usize) {
        while i < end {
            let s = v.t(i);
            match s {
                "#" if v.is(i + 1, "[") || v.is(i + 1, "!") => {
                    let open = if v.is(i + 1, "!") { i + 2 } else { i + 1 };
                    i = v.close(open).map_or(i + 1, |c| c + 1);
                    continue;
                }
                "func" | "fn" if v.ident(i) => {
                    if let Some((f, next)) = function(v, i, end) {
                        if let Some((a, b)) = f.body {
                            self.bodies.push((a, b, None, f.name.clone()));
                        }
                        self.funcs.entry(f.name.clone()).or_insert(f);
                        i = next;
                        continue;
                    }
                }
                "struct" | "class" | "interface" | "enum" | "trait" if v.ident(i + 1) => {
                    let name = v.t(i + 1).to_owned();
                    let mut k = i + 2;
                    let mut generics = Vec::new();
                    if let Some(c) = v.angle_end(k) {
                        generics = generic_names(v, k, c);
                        k = c + 1;
                    }
                    let mut tuple = Vec::new();
                    if s == "struct" && v.is(k, "(") {
                        if let Some(c) = v.close(k) {
                            for (n, (a, b)) in v.split(k + 1, c, true).into_iter().enumerate() {
                                let a = skip_vis(v, a);
                                if let Some(ty) = v.ty(a, b) {
                                    tuple.push(Field {
                                        name: n.to_string(),
                                        ty,
                                        at: v.toks[a].start,
                                    });
                                }
                            }
                            k = c + 1;
                        }
                    }
                    while k < end && !matches!(v.t(k), "{" | ";") && !v.toks[k].newline {
                        k += 1;
                    }
                    let kind = match s {
                        "struct" => "struct",
                        "class" => "class",
                        "interface" => "interface",
                        "enum" => "enum",
                        _ => "trait",
                    };
                    let decl = self.types.entry(name.clone()).or_default();
                    decl.name = name.clone();
                    decl.kind = kind;
                    decl.generics = generics;
                    decl.at = v.toks[i].start;
                    decl.declared = true;
                    decl.fields.extend(tuple);
                    if let Some(c) = v.close(k).filter(|_| v.is(k, "{")) {
                        if s == "enum" {
                            let variants = variants(v, k + 1, c);
                            self.types.get_mut(&name).unwrap().variants = variants;
                        } else {
                            self.members(v, &name, k + 1, c);
                        }
                        i = c + 1;
                    } else {
                        i = k;
                    }
                    continue;
                }
                "impl" if v.ident(i) => {
                    let mut k = i + 1;
                    if let Some(c) = v.angle_end(k) {
                        k = c + 1;
                    }
                    let head = k;
                    while k < end && !v.is(k, "{") {
                        k += 1;
                    }
                    let Some(c) = v.close(k) else {
                        i += 1;
                        continue;
                    };
                    let mut from = head;
                    for j in head..k {
                        if v.is(j, "for") {
                            from = j + 1;
                        }
                    }
                    let mut owner = None;
                    let mut j = from;
                    while j < k && !matches!(v.t(j), "<" | "where") {
                        if v.ident(j) {
                            owner = Some(v.t(j).to_owned());
                        }
                        j += 1;
                    }
                    if let Some(owner) = owner {
                        let decl = self.types.entry(owner.clone()).or_default();
                        decl.name = owner.clone();
                        self.members(v, &owner, k + 1, c);
                    }
                    i = c + 1;
                    continue;
                }
                "const" | "static"
                    if v.ident(i + 1) && !v.is(i + 1, "func") && !v.is(i + 1, "fn") =>
                {
                    let mut k = i + 1;
                    if v.is(k, "mut") {
                        k += 1;
                    }
                    let name = v.t(k).to_owned();
                    let stop = v.binding_end(i, k + 1, end);
                    let eq = (k..stop).find(|&j| v.is(j, "="));
                    let ty = if v.is(k + 1, ":") {
                        v.ty(k + 2, eq.unwrap_or(stop))
                    } else {
                        None
                    };
                    if let Some(eq) = eq {
                        self.globals.insert(
                            name,
                            Global {
                                ty,
                                value: (eq + 1, stop),
                                at: v.toks[k].start,
                                text: v.text(i, eq),
                            },
                        );
                    }
                    i = stop.max(i + 1);
                    continue;
                }
                "type" if v.ident(i + 1) && (v.is(i + 2, "=") || v.is(i + 2, "<")) => {
                    let stop = v.stmt_end(i, end);
                    if let Some(eq) = (i..stop).find(|&j| v.is(j, "=")) {
                        if let Some(ty) = v.ty(eq + 1, stop) {
                            self.aliases.insert(v.t(i + 1).to_owned(), ty);
                        }
                    }
                    i = stop.max(i + 1);
                    continue;
                }
                "mod" if v.ident(i + 1) && v.is(i + 2, "{") => {
                    if let Some(c) = v.close(i + 2) {
                        self.items(v, i + 3, c);
                        i = c + 1;
                        continue;
                    }
                }
                "test" if v.kind(i + 1) == Kind::Str => {
                    let mut k = i + 2;
                    while k < end && !v.is(k, "{") {
                        k += 1;
                    }
                    if let Some(c) = v.close(k) {
                        self.bodies.push((k, c, None, String::new()));
                        i = c + 1;
                        continue;
                    }
                }
                "(" | "[" | "{" => {
                    if let Some(c) = v.close(i) {
                        i = c + 1;
                        continue;
                    }
                }
                _ if v.ident(i)
                    && (i == 0
                        || v.toks[i].newline
                        || matches!(v.t(i - 1), "pub" | "private" | ";")) =>
                {
                    let mut k = i;
                    while matches!(v.t(k), "let" | "var" | "mut") && v.ident(k + 1) {
                        k += 1;
                    }
                    if v.ident(k) && (v.is(k + 1, "=") || v.is(k + 1, ":")) {
                        let stop = v.binding_end(i, k + 1, end);
                        let eq = (k + 1..stop).find(|&j| v.is(j, "="));
                        if let Some(eq) = eq {
                            let ty = if v.is(k + 1, ":") {
                                v.ty(k + 2, eq)
                            } else {
                                None
                            };
                            self.globals.entry(v.t(k).to_owned()).or_insert(Global {
                                ty,
                                value: (eq + 1, stop),
                                at: v.toks[k].start,
                                text: v.text(i, eq),
                            });
                            i = stop.max(i + 1);
                            continue;
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }

    fn members(&mut self, v: View, owner: &str, mut i: usize, end: usize) {
        while i < end {
            let s = v.t(i);
            if s == "#" && v.is(i + 1, "[") {
                i = v.close(i + 1).map_or(i + 1, |c| c + 1);
                continue;
            }
            if s == "@" && v.ident(i + 1) {
                i += 2;
                if v.is(i, "(") {
                    i = v.close(i).map_or(i, |c| c + 1);
                }
                continue;
            }
            if matches!(s, "," | ";") {
                i += 1;
                continue;
            }
            let begin = i;
            let mut k = skip_vis(v, i);
            let mut is_static = false;
            while matches!(
                v.t(k),
                "static" | "async" | "unsafe" | "mut" | "override" | "const"
            ) && !(v.is(k + 1, ":"))
            {
                is_static |= v.is(k, "static");
                k += 1;
            }
            let found = if matches!(v.t(k), "func" | "fn") {
                function(v, k, end)
            } else if v.ident(k) && v.is(k + 1, ":") {
                let stop = member_end(v, k + 2, end);
                let eq = (k + 2..stop).find(|&j| v.is(j, "=")).unwrap_or(stop);
                if let Some(ty) = v.ty(k + 2, eq) {
                    self.types.get_mut(owner).unwrap().fields.push(Field {
                        name: v.t(k).to_owned(),
                        ty,
                        at: v.toks[k].start,
                    });
                }
                i = stop.max(k + 1);
                continue;
            } else {
                class_method(v, begin, k, end, owner)
            };
            if let Some((mut f, next)) = found {
                f.is_static |= is_static;
                if let Some((a, b)) = f.body {
                    self.bodies
                        .push((a, b, Some(owner.to_owned()), f.name.clone()));
                }
                let decl = self.types.get_mut(owner).unwrap();
                if !decl.methods.iter().any(|m| m.name == f.name) {
                    decl.methods.push(f);
                }
                i = next;
                continue;
            }
            i = v.stmt_end(k, end).max(k + 1);
        }
    }
}

fn skip_vis(v: View, i: usize) -> usize {
    match v.t(i) {
        "pub" if v.is(i + 1, "(") && matches!(v.t(i + 2), "crate" | "super" | "self" | "in") => {
            v.close(i + 1).map_or(i + 1, |c| c + 1)
        }
        "pub" | "private" | "protected" => i + 1,
        _ => i,
    }
}

fn member_end(v: View, i: usize, end: usize) -> usize {
    let mut k = i;
    while k < end {
        match v.t(k) {
            "," | ";" => return k,
            _ if k > i && v.toks[k].newline => return k,
            "(" | "[" | "{" => k = v.close(k).unwrap_or(k),
            "<" => k = v.angle_end(k).unwrap_or(k),
            _ => {}
        }
        k += 1;
    }
    end
}

fn generic_names(v: View, open: usize, close: usize) -> Vec<String> {
    v.split(open + 1, close, true)
        .into_iter()
        .filter(|(a, _)| v.ident(*a))
        .map(|(a, _)| v.t(a).to_owned())
        .collect()
}

fn variants(v: View, a: usize, b: usize) -> Vec<Variant> {
    let mut out = Vec::new();
    let mut k = a;
    while k < b {
        if v.is(k, "#") && v.is(k + 1, "[") {
            k = v.close(k + 1).map_or(k + 1, |c| c + 1);
            continue;
        }
        if !v.ident(k) {
            k += 1;
            continue;
        }
        let mut var = Variant {
            name: v.t(k).to_owned(),
            fields: Vec::new(),
            named: Vec::new(),
            text: String::new(),
            at: v.toks[k].start,
        };
        let mut next = k + 1;
        if let Some(c) = v.close(next).filter(|_| matches!(v.t(next), "(" | "{")) {
            let braces = v.is(next, "{");
            for (x, y) in v.split(next + 1, c, true) {
                if braces && v.is(x + 1, ":") {
                    if let Some(ty) = v.ty(x + 2, y) {
                        var.named.push(Field {
                            name: v.t(x).to_owned(),
                            ty,
                            at: v.toks[x].start,
                        });
                    }
                } else if let Some(ty) = v.ty(x, y) {
                    var.fields.push(ty);
                }
            }
            next = c + 1;
        }
        var.text = v.text(k, next);
        out.push(var);
        k = member_end(v, next, b);
        if k == next && !matches!(v.t(k), "," | ";") && k < b && !v.toks[k].newline {
            k += 1;
        }
    }
    out
}

pub fn params(v: View, open: usize, close: usize) -> Vec<Param> {
    v.split(open + 1, close, true)
        .into_iter()
        .filter_map(|(a, b)| {
            let mut k = a;
            while k < b && (matches!(v.t(k), "mut" | "&" | "ref") || v.t(k).starts_with('\'')) {
                k += 1;
            }
            let name_end = if v.is(k, "(") { v.close(k)? + 1 } else { k + 1 };
            let name = if name_end == k + 1 {
                v.t(k).to_owned()
            } else {
                v.text(k, name_end)
            };
            let ty = if v.is(name_end, ":") {
                let stop = (name_end + 1..b).find(|&j| v.is(j, "=")).unwrap_or(b);
                v.ty(name_end + 1, stop)
            } else {
                None
            };
            Some(Param {
                name,
                ty,
                at: v.toks[k].start,
            })
        })
        .collect()
}

fn body_after(v: View, mut k: usize, end: usize) -> (Option<(usize, usize)>, usize) {
    while k < end {
        match v.t(k) {
            "{" => {
                if matches!(v.t(k - 1), "requires" | "ensures" | "ghost" | "invariant") {
                    k = v.close(k).unwrap_or(k);
                } else if let Some(c) = v.close(k) {
                    return (Some((k, c)), c + 1);
                } else {
                    return (None, k);
                }
            }
            ";" => return (None, k + 1),
            "(" | "[" => k = v.close(k).unwrap_or(k),
            "func" | "fn" | "struct" | "class" | "impl" | "enum" => return (None, k),
            _ => {}
        }
        k += 1;
    }
    (None, end)
}

fn function(v: View, i: usize, end: usize) -> Option<(Func, usize)> {
    let mut k = i + 1;
    let mut generics = Vec::new();
    if let Some(c) = v.angle_end(k) {
        generics = generic_names(v, k, c);
        k = c + 1;
    }
    let head = k;
    // Find the parameter list: the `(` that follows the function name.
    let mut open = None;
    while k < end && k < head + 80 {
        match v.t(k) {
            "<" => k = v.angle_end(k)?,
            "[" => k = v.close(k)?,
            "(" => {
                let prev = k - 1;
                if k > head && v.ident(prev) && !matches!(v.t(prev), "dyn" | "impl") {
                    open = Some(k);
                    break;
                }
                k = v.close(k)?;
            }
            "{" | ";" | "=" | "}" => return None,
            _ => {}
        }
        k += 1;
    }
    let open = open?;
    let close = v.close(open)?;
    let name_tok = open - 1;
    let mut ret = v.ty(head, name_tok);
    let mut after = close + 1;
    if v.is(after, "->") {
        let mut stop = after + 1;
        while stop < end && !matches!(v.t(stop), "{" | ";" | "where") {
            if v.is(stop, "<") {
                stop = v.angle_end(stop).unwrap_or(stop);
            } else if matches!(v.t(stop), "(" | "[") {
                stop = v.close(stop).unwrap_or(stop);
            }
            stop += 1;
        }
        ret = v.ty(after + 1, stop);
        after = stop;
    }
    let params = params(v, open, close);
    let (body, next) = body_after(v, after, end);
    let is_static = !params.iter().any(|p| p.name == "self");
    Some((
        Func {
            name: v.t(name_tok).to_owned(),
            name_tok,
            params,
            ret,
            generics,
            header: v.text(i, after),
            start: v.toks[i].start,
            body,
            is_static,
        },
        next,
    ))
}

fn class_method(v: View, begin: usize, k: usize, end: usize, owner: &str) -> Option<(Func, usize)> {
    if v.is(k, owner) && v.is(k + 1, "(") {
        let close = v.close(k + 1)?;
        let (body, next) = body_after(v, close + 1, end);
        return Some((
            Func {
                name: "new".into(),
                name_tok: k,
                params: params(v, k + 1, close),
                ret: Some(owner.to_owned()),
                generics: Vec::new(),
                header: v.text(k, close + 1),
                start: v.toks[k].start,
                body,
                is_static: true,
            },
            next,
        ));
    }
    let mut j = k;
    while j < end && j < k + 60 {
        match v.t(j) {
            "<" => j = v.angle_end(j)?,
            "[" => j = v.close(j)?,
            "(" if j > k && v.ident(j - 1) => {
                let close = v.close(j)?;
                let mut params = params(v, j, close);
                let is_static = false;
                params.retain(|p| p.name != "self");
                let (body, next) = body_after(v, close + 1, end);
                return Some((
                    Func {
                        name: v.t(j - 1).to_owned(),
                        name_tok: j - 1,
                        params,
                        ret: v.ty(k, j - 1),
                        generics: Vec::new(),
                        header: v.text(begin, close + 1),
                        start: v.toks[begin].start,
                        body,
                        is_static,
                    },
                    next,
                ));
            }
            "(" => j = v.close(j)?,
            "{" | "}" | ";" | "=" | ":" | "," => return None,
            _ if j > k && v.toks[j].newline => return None,
            _ => {}
        }
        j += 1;
    }
    None
}
