//! Rewrites forms the shared AST parser does not carry into ones it does.

use std::path::Path;

#[derive(Clone, Debug)]
struct T {
    s: usize,
    e: usize,
    k: K,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum K {
    Word,
    Str,
    Char,
    Raw,
    Num,
    Punct,
    Attr,
}

fn lex(src: &str) -> Vec<T> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let st = i;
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
            i = src[i + 2..].find("*/").map_or(b.len(), |e| i + 4 + e);
            continue;
        }
        let k = if c == b'"' {
            i = string_end(b, i);
            K::Str
        } else if c == b'r'
            && matches!(b.get(i + 1), Some(b'"' | b'#'))
            && raw_end(src, i).is_some()
        {
            i = raw_end(src, i).unwrap();
            K::Raw
        } else if c == b'\'' && char_end(src, i).is_some() {
            i = char_end(src, i).unwrap();
            K::Char
        } else if c == b'#' && (b.get(i + 1) == Some(&b'[') || src[i..].starts_with("#![")) {
            let mut d = 0;
            while i < b.len() {
                match b[i] {
                    b'[' => d += 1,
                    b']' => {
                        d -= 1;
                        if d == 0 {
                            i += 1;
                            break;
                        }
                    }
                    b'"' => {
                        i = string_end(b, i);
                        continue;
                    }
                    _ => {}
                }
                i += 1;
            }
            K::Attr
        } else if c.is_ascii_alphabetic() || c == b'_' || c >= 0x80 {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] >= 0x80) {
                i += 1;
            }
            K::Word
        } else if c.is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            K::Num
        } else {
            i += if src[i..].starts_with("::")
                || src[i..].starts_with("->")
                || src[i..].starts_with("=>")
            {
                2
            } else {
                1
            };
            K::Punct
        };
        out.push(T { s: st, e: i, k });
    }
    out
}

fn string_end(b: &[u8], mut i: usize) -> usize {
    i += 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return i + 1,
            b'$' if b.get(i + 1) == Some(&b'{') => {
                let mut d = 0;
                i += 1;
                while i < b.len() {
                    match b[i] {
                        b'{' => d += 1,
                        b'}' => {
                            d -= 1;
                            if d == 0 {
                                break;
                            }
                        }
                        b'"' => {
                            i = string_end(b, i);
                            continue;
                        }
                        _ => {}
                    }
                    i += 1;
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    b.len()
}

fn raw_end(src: &str, i: usize) -> Option<usize> {
    let b = src.as_bytes();
    let mut j = i + 1;
    while b.get(j) == Some(&b'#') {
        j += 1;
    }
    if b.get(j) != Some(&b'"') {
        return None;
    }
    let close = format!("\"{}", "#".repeat(j - i - 1));
    src[j + 1..].find(&close).map(|e| j + 1 + e + close.len())
}

fn char_end(src: &str, i: usize) -> Option<usize> {
    let rest = &src[i + 1..];
    let mut it = rest.char_indices();
    let (_, c) = it.next()?;
    if c == '\\' {
        let end = rest[2..].find('\'')? + 2;
        return (end <= 10).then_some(i + 1 + end + 1);
    }
    let (j, q) = it.next()?;
    (q == '\'' && c != '\'').then_some(i + 1 + j + 1)
}

pub fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            '\n' => o += "\\n",
            '\r' => o += "\\r",
            '\t' => o += "\\t",
            '$' => o += "\\x24",
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

struct P<'a> {
    src: &'a str,
    t: Vec<T>,
    dir: &'a Path,
}

impl P<'_> {
    fn x(&self, i: usize) -> &str {
        self.t.get(i).map_or("", |t| &self.src[t.s..t.e])
    }
    fn close(&self, i: usize) -> usize {
        let mut d = 0;
        for j in i..self.t.len() {
            match self.x(j) {
                "(" | "[" | "{" => d += 1,
                ")" | "]" | "}" => {
                    d -= 1;
                    if d == 0 {
                        return j;
                    }
                }
                _ => {}
            }
        }
        self.t.len() - 1
    }
    fn text(&self, from: usize, to: usize) -> String {
        if from >= to {
            return String::new();
        }
        self.src[self.t[from].s..self.t[to - 1].e].to_owned()
    }

    fn rewrite(&self, from: usize, to: usize, out: &mut String) -> Result<(), String> {
        let mut i = from;
        let mut last = if from < to { self.t[from].s } else { 0 };
        if from == 0 {
            last = 0;
        }
        let mut class_depth: Option<i32> = None;
        let mut depth = 0;
        while i < to {
            let t = self.t[i].clone();
            let w = self.x(i);
            out.push_str(&self.src[last..t.s]);
            last = t.e;
            match t.k {
                K::Attr => {
                    let body = w.trim_start_matches("#[").trim_start();
                    if body.starts_with("link") {
                        out.push_str(w);
                    } else {
                        out.push_str(&"\n".repeat(w.matches('\n').count()));
                    }
                }
                K::Char => {
                    let inner = &w[1..w.len() - 1];
                    let inner = match inner {
                        "\\'" => "'".to_owned(),
                        "\"" => "\\\"".to_owned(),
                        "$" => "\\x24".to_owned(),
                        o => o.to_owned(),
                    };
                    out.push_str(&format!("\"{inner}\""));
                }
                K::Raw => {
                    let q = w.find('"').unwrap();
                    let hashes = q - 1;
                    out.push_str(&quote(&w[q + 1..w.len() - 1 - hashes]));
                }
                K::Str => out.push_str(&self.interp(w)?),
                K::Word
                    if w == "json" && self.x(i + 1) == "{" && (i == 0 || self.x(i - 1) != ".") =>
                {
                    let c = self.close(i + 1);
                    self.object(i + 1, c, out)?;
                    last = self.t[c].e;
                    i = c + 1;
                    continue;
                }
                K::Word
                    if w == "json"
                        && self.x(i + 1) == "["
                        && (i == 0 || !matches!(self.x(i - 1), "." | "@" | "::")) =>
                {
                    let c = self.close(i + 1);
                    out.push_str("__json_array(");
                    self.json_value(i + 1, c + 1, out)?;
                    out.push(')');
                    last = self.t[c].e;
                    i = c + 1;
                    continue;
                }
                K::Word if w == "json" && i > 0 && self.type_position(i) => {
                    out.push_str("JsonValue");
                }
                K::Word if w == "include_str" && matches!(self.x(i + 1), "!" | "(") => {
                    let o = if self.x(i + 1) == "!" { i + 2 } else { i + 1 };
                    let lit = self.x(o + 1);
                    let rel = lit.trim_matches('"');
                    let p = self.dir.join(rel);
                    let body = std::fs::read_to_string(&p)
                        .map_err(|e| format!("include_str {}: {e}", p.display()))?;
                    out.push_str(&quote(&body));
                    let c = self.close(o);
                    last = self.t[c].e;
                    i = c + 1;
                    continue;
                }
                K::Word
                    if class_depth == Some(depth)
                        && self.x(i + 1) == ":"
                        && self.observed(i).is_some() =>
                {
                    let open = self.observed(i).unwrap();
                    let close = self.close(open);
                    let ty = self.text(i + 2, open);
                    let (mut will, mut did) = (String::new(), String::new());
                    let mut j = open + 1;
                    while j < close {
                        let which = self.x(j);
                        if self.x(j + 1) != "{" {
                            return Err(format!("expected will_set or did_set after {w}"));
                        }
                        let end = self.close(j + 1);
                        let mut body = String::new();
                        self.rewrite(j + 2, end, &mut body)?;
                        match which {
                            "will_set" | "willSet" => will = body,
                            "did_set" | "didSet" => did = body,
                            _ => return Err(format!("unknown observer {which}")),
                        }
                        j = end + 1;
                    }
                    out.push_str(&format!(
                        "__{w}: {ty}\n{ty} {w}() {{ return self.__{w} }}\nvoid set_{w}(mut self, new_value: {ty}) {{\n{will}\nold_value = self.__{w}\nself.__{w} = new_value\n{did}\n}}"
                    ));
                    last = self.t[close].e;
                    i = close + 1;
                    continue;
                }
                K::Word if w == "class" => {
                    class_depth = Some(depth + 1);
                    out.push_str(w);
                    // Type parameters of `class Pair<A, B>` are erased.
                    if self.x(i + 2) == "<" {
                        let mut j = i + 3;
                        while j < to && !matches!(self.x(j), ">" | "{") {
                            j += 1;
                        }
                        if self.x(j) == ">" {
                            out.push_str(&format!(" {}", self.x(i + 1)));
                            last = self.t[j].e;
                            i = j + 1;
                            continue;
                        }
                    }
                }
                K::Word if w == "static" && class_depth == Some(depth) => {
                    // static Ret name(
                    let mut j = i + 1;
                    while j < to && self.x(j) != "(" {
                        j += 1;
                    }
                    let name = j - 1;
                    self.rewrite(i + 1, name, out)?;
                    out.push_str(&format!(" __static_{}", self.x(name)));
                    last = self.t[name].e;
                    i = j;
                    continue;
                }
                K::Word
                    if (w == "Fn" || w == "fn" || w == "FnMut" || w == "FnOnce")
                        && self.x(i + 1) == "("
                        && i > 0
                        && matches!(self.x(i - 1), ":" | "<" | "," | "func") =>
                {
                    let mut c = self.close(i + 1);
                    if self.x(c + 1) == "->" {
                        c += 2;
                        if self.x(c) == "(" {
                            c = self.close(c);
                        } else if self.x(c + 1) == "<" {
                            let mut d = 0;
                            c += 1;
                            loop {
                                match self.x(c) {
                                    "<" => d += 1,
                                    ">" => d -= 1,
                                    _ => {}
                                }
                                if d == 0 {
                                    break;
                                }
                                c += 1;
                            }
                        }
                    }
                    out.push_str("Closure");
                    last = self.t[c].e;
                    i = c + 1;
                    continue;
                }
                K::Word
                    if w == "vec"
                        && self.x(i + 1) == "!"
                        && self.x(i + 2) == "["
                        && self.top_level(i + 2, ";").is_some() =>
                {
                    let c = self.close(i + 2);
                    let mid = self.top_level(i + 2, ";").unwrap();
                    out.push_str("__filled(");
                    self.rewrite(i + 3, mid, out)?;
                    out.push_str(", ");
                    self.rewrite(mid + 1, c, out)?;
                    out.push(')');
                    last = self.t[c].e;
                    i = c + 1;
                    continue;
                }
                K::Word
                    if w == "format"
                        && self.x(i + 1) == "!"
                        && self.x(i + 2) == "("
                        && self.t.get(i + 3).is_some_and(|t| t.k == K::Str) =>
                {
                    let c = self.close(i + 2);
                    self.format(i + 3, c, out)?;
                    last = self.t[c].e;
                    i = c + 1;
                    continue;
                }
                K::Punct if w == "|" && i > from && self.closure_params(i, to).is_some() => {
                    let (end, names, binds) = self.closure_params(i, to).unwrap();
                    let mut stop = end + 1;
                    let mut d = 0;
                    while stop < to {
                        match self.x(stop) {
                            "(" | "[" | "{" => d += 1,
                            ")" | "]" | "}" => {
                                if d == 0 {
                                    break;
                                }
                                d -= 1;
                                if d == 0 && self.x(end + 1) == "{" && self.x(stop) == "}" {
                                    stop += 1;
                                    break;
                                }
                            }
                            "," | ";" if d == 0 => break,
                            _ if d == 0
                                && stop > end + 1
                                && self.src[self.t[stop - 1].e..self.t[stop].s].contains('\n') =>
                            {
                                break
                            }
                            _ => {}
                        }
                        stop += 1;
                    }
                    out.push_str(&format!("|{}| ", names.join(", ")));
                    let mut body = String::new();
                    self.rewrite(end + 1, stop, &mut body)?;
                    if binds.is_empty() {
                        out.push_str(&body);
                    } else {
                        out.push_str(&format!("{{ {}; {body} }}", binds.join("; ")));
                    }
                    last = self.t[stop - 1].e;
                    i = stop;
                    continue;
                }
                K::Punct => {
                    if matches!(w, "*" | "(") && i > from && self.opens_statement(i, to) {
                        out.push_str("; ");
                    }
                    match w {
                        "{" => depth += 1,
                        "}" => {
                            if class_depth == Some(depth) {
                                class_depth = None;
                            }
                            depth -= 1;
                        }
                        _ => {}
                    }
                    out.push_str(w);
                }
                _ => out.push_str(w),
            }
            i += 1;
        }
        if to == self.t.len() && from == 0 {
            out.push_str(&self.src[last..]);
        }
        Ok(())
    }

    /// Whether a `*` or `(` at the start of a line begins a new statement
    /// instead of continuing the previous one.
    fn opens_statement(&self, i: usize, to: usize) -> bool {
        let prev = &self.t[i - 1];
        if !self.src[prev.e..self.t[i].s].contains('\n') {
            return false;
        }
        let ends = match prev.k {
            K::Punct => matches!(self.x(i - 1), ")" | "]" | "?"),
            K::Attr => false,
            _ => !matches!(
                self.x(i - 1),
                "return" | "in" | "if" | "while" | "match" | "else"
            ),
        };
        if !ends {
            return false;
        }
        if self.x(i) == "*" {
            // `*held = value`
            let mut j = i + 1;
            while j + 1 < to && !self.src[self.t[j - 1].e..self.t[j].s].contains('\n') {
                if self.x(j) == "="
                    && self.x(j + 1) != "="
                    && !matches!(self.x(j - 1), "=" | "!" | "<" | ">")
                {
                    return true;
                }
                j += 1;
            }
            return false;
        }
        // `(a, b) = value`
        let c = self.close(i);
        c + 2 < to && self.x(c + 1) == "=" && self.x(c + 2) != "="
    }

    /// Typed or tuple parameters of a closure, rewritten as plain names.
    fn closure_params(&self, i: usize, to: usize) -> Option<(usize, Vec<String>, Vec<String>)> {
        if !matches!(
            self.x(i - 1),
            "(" | "," | "=" | "move" | "return" | "[" | "=>"
        ) {
            return None;
        }
        let mut end = i + 1;
        let mut special = false;
        while end < to && self.x(end) != "|" {
            match self.x(end) {
                ":" | "(" => special = true,
                ";" | "{" | "}" | "=" => return None,
                _ => {}
            }
            end += 1;
        }
        if !special || end + 1 >= to {
            return None;
        }
        let (mut names, mut binds) = (Vec::new(), Vec::new());
        let mut j = i + 1;
        while j < end {
            while matches!(self.x(j), "&" | "mut") {
                j += 1;
            }
            if self.x(j) == "(" {
                let c = self.close(j);
                let n = format!("__arg{}", names.len());
                let inner: Vec<&str> = (j + 1..c)
                    .map(|k| self.x(k))
                    .filter(|s| !matches!(*s, "&" | "mut"))
                    .collect();
                binds.push(format!("({}) = {n}", inner.concat()));
                names.push(n);
                j = c + 1;
            } else {
                names.push(self.x(j).to_owned());
                j += 1;
            }
            let mut d = 0;
            while j < end && !(d == 0 && self.x(j) == ",") {
                match self.x(j) {
                    "<" | "(" | "[" => d += 1,
                    ">" | ")" | "]" => d -= 1,
                    _ => {}
                }
                j += 1;
            }
            j += 1;
        }
        Some((end, names, binds))
    }

    /// The brace of `field: T { will_set { .. } did_set { .. } }`.
    fn observed(&self, i: usize) -> Option<usize> {
        let mut j = i + 2;
        while j < self.t.len() && !matches!(self.x(j), "{" | "}" | "(" | ";" | ",") {
            if self.src[self.t[j - 1].e..self.t[j].s].contains('\n') {
                return None;
            }
            j += 1;
        }
        (self.x(j) == "{" && matches!(self.x(j + 1), "will_set" | "did_set" | "willSet" | "didSet"))
            .then_some(j)
    }

    fn top_level(&self, open: usize, what: &str) -> Option<usize> {
        let c = self.close(open);
        let mut j = open + 1;
        while j < c {
            match self.x(j) {
                "(" | "[" | "{" => j = self.close(j),
                x if x == what => return Some(j),
                _ => {}
            }
            j += 1;
        }
        None
    }

    fn type_position(&self, i: usize) -> bool {
        let (prev, next) = (self.x(i - 1), self.x(i + 1));
        if matches!(next, "(" | "::" | "." | "=" | "from") {
            return false;
        }
        match prev {
            ":" | "<" | "->" | "&" | "func" | "static" | "as" | "mut" => true,
            "," | "(" | "[" => matches!(next, ">" | ")" | "]" | ",") && self.in_type(i),
            _ => self.t.get(i + 1).is_some_and(|t| t.k == K::Word) && self.x(i + 2) == "(",
        }
    }

    /// Whether a list element sits inside generic arguments or a tuple type.
    fn in_type(&self, i: usize) -> bool {
        let mut d = 0;
        let mut j = i;
        while j > 0 {
            j -= 1;
            match self.x(j) {
                ">" | ")" | "]" => d += 1,
                "<" | "(" | "[" if d == 0 => {
                    let before = if j > 0 { self.x(j - 1) } else { "" };
                    return self.x(j) == "<" || matches!(before, ":" | "->" | "func" | "<" | "&");
                }
                "<" | "(" | "[" => d -= 1,
                "{" | "}" | ";" | "=" => return false,
                _ => {}
            }
        }
        false
    }

    fn interp(&self, w: &str) -> Result<String, String> {
        if !w.contains("${") {
            return Ok(w.to_owned());
        }
        let b = w.as_bytes();
        let mut o = String::new();
        let mut i = 0;
        let mut last = 0;
        while i < b.len() {
            if b[i] == b'\\' {
                i += 2;
                continue;
            }
            if b[i] == b'$' && b.get(i + 1) == Some(&b'{') {
                let st = i + 2;
                let mut d = 1;
                let mut j = st;
                while j < b.len() && d > 0 {
                    match b[j] {
                        b'{' => d += 1,
                        b'}' => d -= 1,
                        b'"' => {
                            j = string_end(b, j);
                            continue;
                        }
                        _ => {}
                    }
                    j += 1;
                }
                o.push_str(&w[last..st]);
                o.push_str(&prepare(&w[st..j - 1], self.dir)?);
                last = j - 1;
                i = j;
                continue;
            }
            i += 1;
        }
        o.push_str(&w[last..]);
        Ok(o)
    }

    fn object(&self, o: usize, c: usize, out: &mut String) -> Result<(), String> {
        out.push_str("__json_object(");
        let mut i = o + 1;
        let mut first = true;
        while i < c {
            if self.x(i) == "," {
                i += 1;
                continue;
            }
            if !first {
                out.push_str(", ");
            }
            first = false;
            let key = self.x(i);
            if self.t[i].k == K::Str {
                out.push_str(key);
            } else {
                out.push_str(&quote(key));
            }
            if self.x(i + 1) != ":" {
                return Err(format!("json literal: expected ':' after {key}"));
            }
            out.push_str(", ");
            let st = i + 2;
            let mut j = st;
            while j < c && self.x(j) != "," {
                if matches!(self.x(j), "(" | "[" | "{") {
                    j = self.close(j);
                }
                j += 1;
            }
            self.json_value(st, j, out)?;
            i = j;
        }
        out.push(')');
        Ok(())
    }

    fn json_value(&self, st: usize, end: usize, out: &mut String) -> Result<(), String> {
        match self.x(st) {
            "{" if self.close(st) == end - 1 => self.object(st, end - 1, out),
            "[" if self.close(st) == end - 1 => {
                out.push('[');
                let mut i = st + 1;
                let c = end - 1;
                let mut first = true;
                while i < c {
                    if self.x(i) == "," {
                        i += 1;
                        continue;
                    }
                    if !first {
                        out.push_str(", ");
                    }
                    first = false;
                    let s0 = i;
                    while i < c && self.x(i) != "," {
                        if matches!(self.x(i), "(" | "[" | "{") {
                            i = self.close(i);
                        }
                        i += 1;
                    }
                    self.json_value(s0, i, out)?;
                }
                out.push(']');
                Ok(())
            }
            _ => self.rewrite(st, end, out),
        }
    }

    /// Turns `{name}` captures of format! into positional arguments.
    fn format(&self, lit: usize, c: usize, out: &mut String) -> Result<(), String> {
        let text = self.x(lit);
        let mut args: Vec<String> = Vec::new();
        let mut i = lit + 1;
        while i < c {
            if self.x(i) == "," {
                i += 1;
                continue;
            }
            let st = i;
            while i < c && self.x(i) != "," {
                if matches!(self.x(i), "(" | "[" | "{") {
                    i = self.close(i);
                }
                i += 1;
            }
            let mut s = String::new();
            self.rewrite(st, i, &mut s)?;
            args.push(s);
        }
        let mut f = String::new();
        let cs: Vec<char> = text.chars().collect();
        let mut k = 0;
        let mut next = 0;
        let mut extra = Vec::new();
        while k < cs.len() {
            if cs[k] == '{' {
                if cs.get(k + 1) == Some(&'{') {
                    f.push_str("{{");
                    k += 2;
                    continue;
                }
                if let Some(e) = cs[k..].iter().position(|c| *c == '}') {
                    let inner: String = cs[k + 1..k + e].iter().collect();
                    let (name, spec) = match inner.split_once(':') {
                        Some((a, b)) => (a.to_owned(), format!(":{b}")),
                        None => (inner.clone(), String::new()),
                    };
                    if name.is_empty() {
                        f.push_str(&format!("{{{next}{spec}}}"));
                        next += 1;
                    } else if name.chars().all(|c| c.is_ascii_digit()) {
                        f.push_str(&format!("{{{name}{spec}}}"));
                    } else if name.chars().all(|c| c.is_alphanumeric() || c == '_') {
                        f.push_str(&format!("{{{}{spec}}}", args.len() + extra.len()));
                        extra.push(name);
                    } else {
                        f.push_str(&format!("{{{inner}}}"));
                    }
                    k += e + 1;
                    continue;
                }
            }
            f.push(cs[k]);
            k += 1;
        }
        args.extend(extra);
        out.push_str(&format!("format({f}"));
        for a in args {
            out.push_str(", ");
            out.push_str(&a);
        }
        out.push(')');
        let _ = self.text(lit, lit);
        Ok(())
    }
}

pub fn prepare(src: &str, dir: &Path) -> Result<String, String> {
    let p = P {
        src,
        t: lex(src),
        dir,
    };
    let mut out = String::with_capacity(src.len());
    p.rewrite(0, p.t.len(), &mut out)?;
    Ok(out)
}
