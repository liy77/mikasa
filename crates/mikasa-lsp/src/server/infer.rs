//! Type inference over the token outline: chained calls, closures, patterns
//! and the members of classes, structs and enums.

use super::*;
use crate::builtin_methods::{self as bm, Method};
use crate::outline::{Func, Kind, Outline, TypeDecl, View};
use std::cell::Cell;

pub fn split_top(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    let bytes = text.as_bytes();
    for (i, &c) in bytes.iter().enumerate() {
        match c {
            b'<' | b'(' | b'[' => depth += 1,
            b'>' if i > 0 && bytes[i - 1] == b'-' => {}
            b'>' | b')' | b']' => depth -= 1,
            b',' if depth == 0 => {
                out.push(text[start..i].trim().to_owned());
                start = i + 1;
            }
            _ => {}
        }
    }
    if !text[start..].trim().is_empty() {
        out.push(text[start..].trim().to_owned());
    }
    out
}

fn strip_ref(ty: &str) -> &str {
    let mut t = ty.trim();
    loop {
        let next = t.trim_start_matches(['&', '*']).trim_start();
        let next = next
            .strip_prefix("mut ")
            .or_else(|| next.strip_prefix("const "))
            .or_else(|| next.strip_prefix("dyn "))
            .or_else(|| next.strip_prefix("impl "))
            .unwrap_or(next)
            .trim_start();
        if next == t {
            return t;
        }
        t = next;
    }
}

fn deref(ty: &str) -> String {
    let t = ty.trim();
    match t.strip_prefix('&') {
        Some(rest) => rest
            .trim_start()
            .strip_prefix("mut ")
            .unwrap_or(rest)
            .trim()
            .to_owned(),
        None => t.to_owned(),
    }
}

fn reference(ty: &str) -> String {
    format!("&{ty}")
}

/// Head name and generic arguments of a type.
fn parts(ty: &str) -> (String, Vec<String>) {
    let t = strip_ref(ty);
    if let Some(inner) = t.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
        let elem = inner.split(';').next().unwrap_or(inner).trim();
        return ("Slice".into(), vec![elem.to_owned()]);
    }
    if t.starts_with('(') {
        return ("()".into(), tuple(t).unwrap_or_default());
    }
    let (head, args) = match (t.find('<'), t.rfind('>')) {
        (Some(a), Some(b)) if b > a => (&t[..a], split_top(&t[a + 1..b])),
        _ => (t, Vec::new()),
    };
    let head = head.rsplit("::").next().unwrap_or(head).trim();
    (head.to_owned(), args)
}

fn tuple(ty: &str) -> Option<Vec<String>> {
    let t = strip_ref(ty);
    let inner = t.strip_prefix('(')?.strip_suffix(')')?;
    Some(split_top(inner))
}

fn head(ty: &str) -> String {
    parts(ty).0
}

fn arg(ty: &str, i: usize) -> String {
    parts(ty).1.get(i).cloned().unwrap_or_else(|| "_".into())
}

fn known(ty: &str) -> bool {
    !ty.is_empty() && ty != "_" && !ty.contains("<_,") && ty != "void" && ty != "()"
}

fn or_unknown(ty: Option<String>) -> String {
    ty.unwrap_or_else(|| "_".into())
}

fn is_number(h: &str) -> bool {
    matches!(
        h,
        "int"
            | "float"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "f32"
            | "f64"
    )
}

fn is_text(h: &str) -> bool {
    matches!(h, "str" | "String" | "string")
}

fn is_list(h: &str) -> bool {
    matches!(h, "Vec" | "Slice" | "VecDeque" | "Array" | "List")
}

fn is_map(h: &str) -> bool {
    matches!(h, "HashMap" | "BTreeMap" | "IndexMap" | "DashMap")
}

fn is_set(h: &str) -> bool {
    matches!(h, "HashSet" | "BTreeSet" | "IndexSet")
}

fn is_json(ty: &str) -> bool {
    matches!(strip_ref(ty), "json" | "JsonValue")
}

/// The element produced by iterating `ty`.
fn element(ty: &str) -> Option<String> {
    let borrowed = ty.trim_start().starts_with('&');
    let (h, a) = parts(ty);
    let first = a.first().cloned().unwrap_or_else(|| "_".into());
    let wrap = |t: String| if borrowed { reference(&t) } else { t };
    Some(match h.as_str() {
        "Iter" | "Range" | "RangeInclusive" => first,
        h if is_list(h) || is_set(h) => wrap(first),
        h if is_map(h) => format!("({}, {})", wrap(first), wrap(arg(ty, 1))),
        "Option" => wrap(first),
        "json" | "JsonValue" => "json".into(),
        _ => return None,
    })
}

fn inside(ty: &str) -> String {
    let (h, a) = parts(ty);
    match h.as_str() {
        "Option" | "Result" | "Iter" => a.first().cloned().unwrap_or_else(|| "_".into()),
        h if is_list(h) || is_set(h) => element(ty).unwrap_or_else(|| "_".into()),
        _ => "_".into(),
    }
}

fn substitute(ty: &str, map: &[(String, String)]) -> String {
    if map.is_empty() {
        return ty.to_owned();
    }
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            match map.iter().find(|(k, _)| k == word) {
                Some((_, v)) => out.push_str(v),
                None => out.push_str(word),
            }
            word.clear();
        }
    };
    for c in ty.chars() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// `fn(A, B) -> C`
fn fn_type(params: &[String], ret: &str) -> String {
    format!("fn({}) -> {ret}", params.join(", "))
}

fn fn_parts(ty: &str) -> Option<(Vec<String>, String)> {
    let t = strip_ref(ty);
    let t = if head(t) == "Box" || head(t) == "Arc" || head(t) == "Rc" {
        return fn_parts(&arg(t, 0));
    } else {
        t
    };
    let rest = ["fn(", "Fn(", "FnMut(", "FnOnce("]
        .iter()
        .find_map(|p| t.strip_prefix(p))?;
    let mut depth = 1;
    for (i, c) in rest.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    let params = split_top(&rest[..i]);
                    let ret = rest[i + 1..]
                        .trim()
                        .strip_prefix("->")
                        .map_or("void".to_owned(), |r| r.trim().to_owned());
                    return Some((params, ret));
                }
            }
            _ => {}
        }
    }
    None
}

#[derive(Clone, Debug)]
pub struct Binding {
    pub name: String,
    pub ty: Option<String>,
    pub at: usize,
    pub kind: locals::LocalKind,
}

/// What a member access resolved to.
#[derive(Clone, Debug)]
pub enum Member {
    Builtin {
        signature: String,
        doc: &'static str,
        receiver: String,
    },
    Method {
        owner: String,
        signature: String,
        comment: Option<String>,
    },
    Field {
        owner: String,
        name: String,
        ty: String,
        comment: Option<String>,
    },
    Managed {
        owner: String,
    },
    Path {
        markdown: String,
    },
}

pub struct Engine<'a> {
    doc: &'a Document,
    o: &'a Outline,
    v: View<'a>,
    pub scope: Vec<Binding>,
    cursor: usize,
    /// Member under the cursor.
    pub member: Option<Member>,
    pub receiver: Option<String>,
    target: Option<usize>,
    owner: Option<String>,
    depth: Cell<u32>,
    rust_numbers: bool,
    expect: Option<String>,
    hints: Option<Hints>,
}

struct Hints {
    start: usize,
    end: usize,
    found: Vec<(usize, String)>,
}

fn outline_of(doc: &Document) -> &Outline {
    doc.outline.get_or_init(|| Outline::new(doc.source()))
}

/// A local module reachable by `name::`.
fn module_named(doc: &Document, name: &str) -> Option<Arc<Document>> {
    for imp in doc.imports() {
        if imp.module.starts_with('@') {
            continue;
        }
        if imp.named {
            if let Some(export) = imp.export_for_local(name) {
                let spelling = if imp.module == "crate" {
                    format!("crate::{export}")
                } else if imp.module.starts_with("crate::") {
                    format!("{}::{export}", imp.module)
                } else {
                    continue;
                };
                if let Some(m) = crate_module(doc, &spelling) {
                    return Some(m);
                }
            }
        } else if module_alias(imp) == Some(name) {
            if let Some(m) = doc.local_module(&imp.module) {
                return Some(m);
            }
        }
    }
    None
}

/// The name a module import binds: `safety` in `import safety from "./safety.mika"`.
fn module_alias(imp: &imports::ImportRef) -> Option<&str> {
    if imp.glob {
        return None;
    }
    if imp.named {
        let (_, local, _) = imp
            .local_bindings()
            .find(|(export, _, _)| *export == "self")?;
        if local != "self" {
            return Some(local);
        }
    } else if let Some((alias, _)) = imp.names.first() {
        return Some(alias);
    }
    imp.module
        .trim_matches(['"', '\''])
        .rsplit(['/', ':'])
        .next()
        .map(|s| s.trim_start_matches('@').trim_end_matches(".mika"))
}

/// The built-in library reachable by `name.`.
fn library_named<'d>(doc: &'d Document, name: &str) -> Option<&'d str> {
    doc.imports()
        .iter()
        .find(|imp| imp.module.starts_with('@') && module_alias(imp) == Some(name))
        .map(|imp| imp.module.as_str())
        .filter(|m| builtin_catalog::get(m).is_some())
}

/// The return type of a built-in library symbol.
fn library_return(module: &str, symbol: &builtin_catalog::Symbol) -> Option<String> {
    let sig = symbol.signature.as_str();
    let rt = if symbol.rust {
        sig.rsplit_once("->")
            .map(|(_, rt)| rt.split(" where ").next().unwrap_or(rt).trim().to_owned())
    } else {
        let declared = sig.find("func ").and_then(|at| {
            let rest = &sig[at + 5..];
            let open = rest.find('(')?;
            let before = rest[..open].trim();
            let before = before
                .strip_suffix(symbol.name.as_str())
                .or_else(|| before.rsplit_once(' ').map(|(t, _)| t))?
                .trim();
            (!before.is_empty()).then(|| before.to_owned())
        });
        declared.or_else(|| {
            library_info::index(module)
                .get(&symbol.name)?
                .return_type
                .clone()
        })
    };
    rt
}

fn crate_module(doc: &Document, spelling: &str) -> Option<Arc<Document>> {
    if let Some(m) = doc.local_module(spelling) {
        return Some(m);
    }
    doc.memo_module(&format!("\0{spelling}"), || {
        find_crate_module(doc, spelling)
    })
}

fn find_crate_module(doc: &Document, spelling: &str) -> Option<Arc<Document>> {
    let dir = doc_dir(doc)?;
    let path: Vec<&str> = spelling.strip_prefix("crate::")?.split("::").collect();
    let first = *path.first()?;
    if !path
        .iter()
        .all(|p| !p.is_empty() && p.chars().all(|c| c.is_alphanumeric() || c == '_'))
    {
        return None;
    }
    let root = dir
        .ancestors()
        .find(|p| p.join("properties.kson").is_file())?;
    let mut candidates = vec![
        dir.join(format!("{first}.mika")),
        dir.join(first).join("mod.mika"),
    ];
    if let Ok(props) = std::fs::read_to_string(root.join("properties.kson")) {
        let main = props
            .lines()
            .filter_map(|l| l.split_once('='))
            .find(|(k, _)| k.trim() == "main")
            .map(|(_, v)| v.trim().trim_matches(['"', '\'']).to_owned());
        if let Some(main) = main {
            let main = root.join(main);
            if let Ok(text) = std::fs::read_to_string(&main) {
                let lines: Vec<&str> = text.lines().collect();
                for (i, line) in lines.iter().enumerate() {
                    let decl = line.trim().trim_start_matches("pub ");
                    if decl.trim_end_matches(';') == format!("mod {first}") {
                        let base = main.parent()?;
                        let attr = i.checked_sub(1).and_then(|p| {
                            let l = lines[p].trim();
                            l.starts_with("#[path")
                                .then(|| l.split('"').nth(1))
                                .flatten()
                        });
                        candidates.insert(
                            0,
                            base.join(attr.map_or(format!("{first}.mika"), str::to_owned)),
                        );
                    }
                }
            }
        }
    }
    let mut found = candidates.into_iter().find(|p| p.is_file())?;
    for next in &path[1..] {
        let base = if found.file_stem()? == "mod" {
            found.parent()?.to_path_buf()
        } else {
            found.with_extension("")
        };
        found = [
            base.join(format!("{next}.mika")),
            base.join(next).join("mod.mika"),
        ]
        .into_iter()
        .find(|p| p.is_file())?;
    }
    let canon = found.canonicalize().ok()?;
    if !canon.starts_with(root.canonicalize().ok()?) {
        return None;
    }
    let path = canon.to_string_lossy();
    let plain = path
        .strip_prefix(r"\\?\")
        .map_or(canon.clone(), std::path::PathBuf::from);
    doc.module_file(&plain)
}

fn imported_module(doc: &Document, name: &str) -> Option<(String, Arc<Document>)> {
    for imp in doc.imports() {
        if imp.module.starts_with('@') {
            continue;
        }
        let export = if imp.named {
            match imp.export_for_local(name) {
                Some(e) => e.to_owned(),
                None => continue,
            }
        } else if imp.glob {
            name.to_owned()
        } else {
            continue;
        };
        let module = if imp.module.starts_with("crate::") {
            crate_module(doc, &imp.module)
        } else {
            doc.local_module(&imp.module)
        };
        if let Some(m) = module {
            let o = outline_of(&m);
            if o.funcs.contains_key(&export)
                || o.types.get(&export).is_some_and(|t| t.declared)
                || o.globals.contains_key(&export)
                || o.aliases.contains_key(&export)
            {
                return Some((export, m));
            }
        }
    }
    None
}

/// The document declaring type `name`.
fn type_home(doc: &Document, name: &str) -> Option<(String, Option<Arc<Document>>)> {
    if outline_of(doc).types.get(name).is_some_and(|t| t.declared) {
        return Some((name.to_owned(), None));
    }
    if !name.starts_with(char::is_uppercase) {
        return None;
    }
    let home = doc.memo_module(&format!("\0type\0{name}"), || {
        find_type_home(doc, name).map(|(_, m)| m)
    })?;
    let export = if outline_of(&home)
        .types
        .get(name)
        .is_some_and(|t| t.declared)
    {
        name.to_owned()
    } else {
        imported_module(doc, name)?.0
    };
    Some((export, Some(home)))
}

fn find_type_home(doc: &Document, name: &str) -> Option<(String, Arc<Document>)> {
    if let Some((export, m)) = imported_module(doc, name) {
        if outline_of(&m)
            .types
            .get(&export)
            .is_some_and(|t| t.declared)
        {
            return Some((export, m));
        }
    }
    for imp in doc.imports() {
        if imp.module.starts_with('@') {
            continue;
        }
        let mut mods = Vec::new();
        if imp.module == "crate" {
            for (e, _, _) in imp.local_bindings() {
                mods.extend(crate_module(doc, &format!("crate::{e}")));
            }
        } else if imp.module.starts_with("crate::") {
            mods.extend(crate_module(doc, &imp.module));
        } else {
            mods.extend(doc.local_module(&imp.module));
        }
        for m in mods {
            if outline_of(&m).types.get(name).is_some_and(|t| t.declared) {
                return Some((name.to_owned(), m));
            }
        }
    }
    None
}

fn func_signature(f: &Func, map: &[(String, String)]) -> String {
    if map.is_empty() {
        return f.header.clone();
    }
    let params: Vec<String> = f
        .params
        .iter()
        .map(|p| match &p.ty {
            Some(t) => format!("{}: {}", p.name, substitute(t, map)),
            None => p.name.clone(),
        })
        .collect();
    let ret = f
        .ret
        .as_deref()
        .map(|r| substitute(r, map))
        .unwrap_or_default();
    format!(
        "func {}{}({})",
        if ret.is_empty() {
            String::new()
        } else {
            ret + " "
        },
        f.name,
        params.join(", ")
    )
}

fn with_comment(code: &str, comment: Option<String>) -> String {
    let mut out = format!("```mikasa\n{code}\n```");
    if let Some(c) = comment {
        out.push_str("\n\n");
        out.push_str(&c);
    }
    out
}

fn type_markdown(doc: &Document, t: &TypeDecl) -> String {
    let generics = if t.generics.is_empty() {
        String::new()
    } else {
        format!("<{}>", t.generics.join(", "))
    };
    let mut out = format!("{} {}{generics} {{\n", t.kind, t.name);
    for f in t.fields.iter().take(40) {
        out.push_str(&format!("    {}: {}\n", f.name, f.ty));
    }
    for v in t.variants.iter().take(40) {
        out.push_str(&format!("    {}\n", v.text));
    }
    for m in t.methods.iter().take(40) {
        out.push_str(&format!("    {}\n", m.header));
    }
    out.push('}');
    with_comment(&out, library_info::declaration_comment(doc.source(), t.at))
}

fn func_markdown(doc: &Document, f: &Func) -> String {
    with_comment(
        &f.header,
        library_info::declaration_comment(doc.source(), f.start),
    )
}

pub fn declaration_in(doc: &Document, name: &str) -> Option<String> {
    let o = outline_of(doc);
    if let Some(f) = o.funcs.get(name) {
        return Some(func_markdown(doc, f));
    }
    if let Some(t) = o.types.get(name).filter(|t| t.declared) {
        return Some(type_markdown(doc, t));
    }
    if let Some(g) = o.globals.get(name) {
        let text = if g.ty.is_some() {
            g.text.clone()
        } else {
            let e = Engine::new(doc, usize::MAX);
            format!("{}: {}", g.text, or_unknown(e.eval(g.value.0, g.value.1)))
        };
        return Some(with_comment(
            &text,
            library_info::declaration_comment(doc.source(), g.at),
        ));
    }
    o.aliases
        .get(name)
        .map(|t| with_comment(&format!("type {name} = {t}"), None))
}

impl<'a> Engine<'a> {
    fn new(doc: &'a Document, cursor: usize) -> Self {
        let o = outline_of(doc);
        let src = doc.source();
        let rust_numbers = o.rust_numbers;
        Engine {
            doc,
            o,
            v: o.view(src),
            scope: Vec::new(),
            cursor,
            member: None,
            receiver: None,
            target: None,
            owner: None,
            depth: Cell::new(0),
            rust_numbers,
            expect: None,
            hints: None,
        }
    }

    fn index_ty(&self) -> &'static str {
        if self.rust_numbers {
            "usize"
        } else {
            "int"
        }
    }

    fn alias(&self, ty: String) -> String {
        let h = head(&ty);
        if let Some(t) = self.o.aliases.get(&h) {
            if t != &h && !t.contains(&h) {
                return substitute(&ty, &[(h, t.clone())]);
            }
        }
        if h == "Self" {
            if let Some(owner) = &self.owner {
                return substitute(&ty, &[("Self".into(), owner.clone())]);
            }
        }
        ty
    }

    fn bind(&mut self, name: &str, ty: Option<String>, at: usize, kind: locals::LocalKind) {
        if name == "_" || name.is_empty() {
            return;
        }
        let ty = ty
            .map(|t| self.alias(t))
            .filter(|t| t != "_" && !t.is_empty() && t != "void");
        self.scope.push(Binding {
            name: name.to_owned(),
            ty,
            at,
            kind,
        });
    }

    fn hint_from(&mut self, from: usize) {
        let Some(h) = &mut self.hints else { return };
        for b in &self.scope[from..] {
            let Some(ty) = &b.ty else { continue };
            if b.at < h.start || b.at > h.end || b.name.starts_with('_') {
                continue;
            }
            let partial = ty.contains("<_,")
                || ty.contains("<_>")
                || ty.contains(", _>")
                || ty.contains("(_,")
                || ty.contains(", _)")
                || ty.contains("&_")
                || ty.ends_with("-> _");
            if !partial {
                h.found.push((b.at + b.name.len(), ty.clone()));
            }
        }
    }

    fn lookup(&self, name: &str) -> Option<&Binding> {
        self.scope.iter().rev().find(|b| b.name == name)
    }

    fn contains(&self, a: usize, b: usize) -> bool {
        if let Some(h) = &self.hints {
            return a < b
                && b <= self.v.toks.len()
                && self.v.toks[a].start <= h.end
                && h.start <= self.v.toks[b - 1].end;
        }
        self.here(a, b)
    }

    fn here(&self, a: usize, b: usize) -> bool {
        a < b
            && b <= self.v.toks.len()
            && self.v.toks[a].start <= self.cursor
            && self.cursor <= self.v.toks[b - 1].end
    }

    // ---- patterns ----

    fn pattern(&mut self, a: usize, b: usize, ty: Option<String>, kind: locals::LocalKind) {
        let v = self.v;
        let mut a = a;
        let mut ty = ty;
        while a < b && matches!(v.t(a), "&" | "&&" | "mut" | "ref") {
            match v.t(a) {
                "&" => ty = ty.map(|t| deref(&t)),
                "&&" => ty = ty.map(|t| deref(&deref(&t))),
                "ref" => ty = ty.map(|t| reference(&t)),
                _ => {}
            }
            a += 1;
        }
        if a >= b {
            return;
        }
        // Alternatives.
        let mut k = a;
        while k < b {
            if matches!(v.t(k), "(" | "[" | "{") {
                k = v.close(k).unwrap_or(k);
            } else if v.is(k, "|") {
                return self.pattern(a, k, ty, kind);
            }
            k += 1;
        }
        let ty = ty.map(|t| self.alias(t));
        if v.is(a, "(") {
            let Some(c) = v.close(a) else { return };
            let items = v.split(a + 1, c, false);
            let borrowed = ty.as_deref().is_some_and(|t| t.starts_with('&'));
            let tys = ty.as_deref().and_then(tuple).unwrap_or_default();
            for (i, (x, y)) in items.into_iter().enumerate() {
                let t = tys
                    .get(i)
                    .cloned()
                    .map(|t| if borrowed { reference(&t) } else { t });
                self.pattern(x, y, t, kind);
            }
            return;
        }
        if v.is(a, "[") {
            let Some(c) = v.close(a) else { return };
            let elem = ty.as_deref().and_then(element);
            for (x, y) in v.split(a + 1, c, false) {
                self.pattern(x, y, elem.clone(), kind);
            }
            return;
        }
        if !v.ident(a) {
            return;
        }
        let mut k = a;
        while v.is(k + 1, "::") && v.ident(k + 2) {
            k += 2;
        }
        let name = v.t(k);
        let next = k + 1;
        if v.is(next, "@") {
            self.bind(name, ty.clone(), v.toks[k].start, kind);
            return self.pattern(next + 1, b, ty, kind);
        }
        if next < b && v.is(next, "(") {
            let Some(c) = v.close(next) else { return };
            let items = v.split(next + 1, c, false);
            let borrowed = ty.as_deref().is_some_and(|t| t.starts_with('&'));
            let wrap = |t: String| if borrowed { reference(&t) } else { t };
            let tys: Vec<String> = match (name, ty.as_deref()) {
                ("Some" | "Ok", Some(t)) => vec![arg(t, 0)],
                ("Err", Some(t)) => vec![arg(t, 1)],
                (_, Some(t)) => {
                    let owner = if k > a {
                        v.t(k - 2).to_owned()
                    } else {
                        head(t)
                    };
                    self.with_type(&owner, |_, d| {
                        d.variants
                            .iter()
                            .find(|x| x.name == name)
                            .map(|x| x.fields.clone())
                    })
                    .flatten()
                    .unwrap_or_default()
                }
                _ => Vec::new(),
            };
            for (i, (x, y)) in items.into_iter().enumerate() {
                self.pattern(x, y, tys.get(i).cloned().map(wrap), kind);
            }
            return;
        }
        if next < b && v.is(next, "{") {
            let Some(c) = v.close(next) else { return };
            let owner = if k > a {
                v.t(k - 2).to_owned()
            } else {
                name.to_owned()
            };
            for (x, y) in v.split(next + 1, c, false) {
                if !v.ident(x) {
                    continue;
                }
                let field = v.t(x);
                let ft = self
                    .with_type(&owner, |_, d| {
                        d.variants
                            .iter()
                            .find(|var| var.name == name)
                            .and_then(|var| var.named.iter().find(|f| f.name == field))
                            .or_else(|| d.fields.iter().find(|f| f.name == field))
                            .map(|f| f.ty.clone())
                    })
                    .flatten();
                if v.is(x + 1, ":") {
                    self.pattern(x + 2, y, ft, kind);
                } else {
                    self.pattern(x, y, ft, kind);
                }
            }
            return;
        }
        if k == a && !name.starts_with(char::is_uppercase) && !matches!(name, "true" | "false") {
            self.bind(name, ty, v.toks[a].start, kind);
        }
    }

    // ---- declarations ----

    fn with_type<R>(&self, name: &str, f: impl FnOnce(&Document, &TypeDecl) -> R) -> Option<R> {
        let name = if name == "Self" {
            self.owner.as_deref()?
        } else {
            name
        };
        let (export, home) = type_home(self.doc, name)?;
        let home = home.as_deref().unwrap_or(self.doc);
        let decl = outline_of(home).types.get(&export)?;
        Some(f(home, decl))
    }

    fn type_map(&self, ty: &str) -> Vec<(String, String)> {
        let (h, args) = parts(ty);
        let mut map = vec![("Self".to_owned(), strip_ref(ty).to_owned())];
        if let Some(generics) = self.with_type(&h, |_, d| d.generics.clone()) {
            for (g, a) in generics.into_iter().zip(args) {
                map.push((g, a));
            }
        }
        map
    }

    fn field_of(&self, ty: &str, field: &str) -> Option<(String, Option<String>)> {
        if let Some(items) = tuple(ty) {
            let i: usize = field.parse().ok()?;
            return items.get(i).map(|t| (t.clone(), None));
        }
        let h = head(ty);
        if matches!(h.as_str(), "Box" | "Rc" | "Arc") {
            return self.field_of(&arg(ty, 0), field);
        }
        let map = self.type_map(ty);
        if let Some(found) = self
            .with_type(&h, |d, t| {
                t.fields.iter().find(|f| f.name == field).map(|f| {
                    (
                        substitute(&f.ty, &map),
                        library_info::declaration_comment(d.source(), f.at),
                    )
                })
            })
            .flatten()
        {
            return Some(found);
        }
        if !h.starts_with(char::is_uppercase) || builtin_table(ty).is_some() {
            return None;
        }
        let f = fields_of(self.doc, &h)
            .into_iter()
            .find(|f| f.name == field)?;
        Some((f.type_name?, None))
    }

    fn method_of(&self, ty: &str, name: &str) -> Option<(Func, Option<String>)> {
        let h = head(ty);
        let found = self
            .with_type(&h, |d, t| {
                t.methods.iter().find(|m| m.name == name).map(|m| {
                    (
                        m.clone(),
                        library_info::declaration_comment(d.source(), m.start),
                    )
                })
            })
            .flatten();
        if found.is_some() {
            return found;
        }
        // An impl in this file for a type declared elsewhere.
        self.o
            .types
            .get(&h)?
            .methods
            .iter()
            .find(|m| m.name == name)
            .map(|m| {
                (
                    m.clone(),
                    library_info::declaration_comment(self.doc.source(), m.start),
                )
            })
    }

    fn function(&self, name: &str) -> Option<Func> {
        if let Some(f) = self.o.funcs.get(name) {
            return Some(f.clone());
        }
        let (export, m) = imported_module(self.doc, name)?;
        outline_of(&m).funcs.get(&export).cloned()
    }

    fn function_return(&self, name: &str) -> Option<String> {
        if let Some(f) = self.function(name) {
            return f.ret;
        }
        if let Some((module, symbol)) = imported_symbol(self.doc, name, doc_dir(self.doc)) {
            let rt = locals::Types::function(&FileTypes(self.doc), name)
                .or_else(|| library_return(module, symbol))?;
            return Some(self.spell(if rt == "JsonValue" && !self.rust_numbers {
                "json".into()
            } else {
                rt
            }));
        }
        None
    }

    fn spell(&self, ty: String) -> String {
        ty
    }

    // ---- statements ----

    fn run(&mut self) {
        let v = self.v;
        let body = self
            .o
            .bodies
            .iter()
            .filter(|(a, b, _, _)| v.toks[*a].start <= self.cursor && self.cursor <= v.toks[*b].end)
            .min_by_key(|(a, b, _, _)| b - a)
            .cloned();
        let Some((open, close, owner, name)) = body else {
            // A parameter in a function header.
            let header = self
                .o
                .funcs
                .values()
                .map(|f| (None, f))
                .chain(
                    self.o
                        .types
                        .values()
                        .flat_map(|t| t.methods.iter().map(move |m| (Some(t.name.clone()), m))),
                )
                .find(|(_, f)| {
                    f.params
                        .iter()
                        .any(|p| p.at <= self.cursor && self.cursor <= p.at + p.name.len())
                })
                .map(|(o, f)| (o, f.clone()));
            if let Some((owner, f)) = header {
                self.owner = owner;
                self.bind_params(&f);
                return;
            }
            // A `requires` or `ensures` clause before a body.
            if let Some(i) = token_at(self.o, self.cursor) {
                let mut k = i;
                while k > 0 && !v.is(k, "{") && i - k < 400 {
                    if matches!(v.t(k), ")" | "]" | "}") {
                        k = v.open(k).unwrap_or(k);
                    }
                    k -= 1;
                }
                if v.is(k, "{")
                    && k > 0
                    && matches!(v.t(k - 1), "requires" | "ensures" | "ghost" | "invariant")
                {
                    let next = self
                        .o
                        .bodies
                        .iter()
                        .filter(|b| b.0 > k)
                        .min_by_key(|b| b.0)
                        .cloned();
                    if let Some((open, close, owner, name)) = next {
                        self.owner = owner.clone();
                        let func = match &owner {
                            Some(o) => self
                                .o
                                .types
                                .get(o)
                                .and_then(|t| {
                                    t.methods.iter().find(|m| m.body == Some((open, close)))
                                })
                                .cloned(),
                            None => self.o.funcs.get(&name).cloned(),
                        };
                        if let Some(f) = func {
                            self.bind_params(&f);
                            if v.is(k - 1, "ensures") {
                                self.bind(
                                    "result",
                                    f.ret.clone(),
                                    v.toks[k - 1].start,
                                    locals::LocalKind::Binding,
                                );
                            }
                            self.eval_m(k + 1, v.close(k).unwrap_or(k + 1));
                            return;
                        }
                    }
                }
            }
            self.block(0, v.toks.len());
            return;
        };
        self.owner = owner.clone();
        let func = match &owner {
            Some(o) => self
                .o
                .types
                .get(o)
                .and_then(|t| t.methods.iter().find(|m| m.body == Some((open, close))))
                .cloned(),
            None => self.o.funcs.get(&name).cloned(),
        };
        if let Some(f) = func {
            self.bind_params(&f);
        }
        self.block(open + 1, close);
    }

    fn bind_params(&mut self, f: &Func) {
        if let Some(owner) = self.owner.clone() {
            self.bind("self", Some(owner), f.start, locals::LocalKind::Binding);
        }
        for p in &f.params {
            if p.name == "self" {
                if let Some(s) = self.scope.iter_mut().rev().find(|b| b.name == "self") {
                    s.at = p.at;
                }
                continue;
            }
            let ty = p.ty.clone();
            if p.name.starts_with('(') {
                let i = self.v.toks.partition_point(|t| t.start < p.at);
                if let Some(c) = self.v.close(i) {
                    self.pattern(i, c + 1, ty, locals::LocalKind::Parameter);
                }
                continue;
            }
            self.bind(&p.name, ty, p.at, locals::LocalKind::Parameter);
        }
    }

    /// Walk statements in `a..b`; returns the type of the trailing expression.
    fn block(&mut self, a: usize, b: usize) -> Option<String> {
        let v = self.v;
        let mut i = a;
        let mut last = None;
        let stop_at_cursor = self.cursor != usize::MAX && self.here(a, b);
        while i < b {
            if matches!(v.t(i), ";" | ",") {
                i += 1;
                continue;
            }
            if stop_at_cursor && v.toks[i].start > self.cursor {
                break;
            }
            let (next, ty) = self.statement(i, b);
            last = ty;
            i = next.max(i + 1);
        }
        last
    }

    fn scoped(&mut self, a: usize, b: usize) -> Option<String> {
        let mark = self.scope.len();
        let ty = self.block(a, b);
        if !self.here(a, b) {
            self.scope.truncate(mark);
        }
        ty
    }

    fn body_open(&self, from: usize, limit: usize) -> Option<usize> {
        let v = self.v;
        let mut k = from;
        while k < limit {
            match v.t(k) {
                "{" => return Some(k),
                "(" | "[" => k = v.close(k)?,
                ";" | "}" => return None,
                _ => {}
            }
            k += 1;
        }
        None
    }

    fn statement(&mut self, i: usize, limit: usize) -> (usize, Option<String>) {
        let v = self.v;
        let s = v.t(i);
        match s {
            "#" if v.is(i + 1, "[") => return (v.close(i + 1).map_or(i + 1, |c| c + 1), None),
            "pub" | "private" | "unsafe" | "async"
                if matches!(
                    v.t(i + 1),
                    "func"
                        | "fn"
                        | "struct"
                        | "enum"
                        | "class"
                        | "impl"
                        | "const"
                        | "mod"
                        | "type"
                        | "use"
                        | "("
                ) =>
            {
                let k = if v.is(i + 1, "(") {
                    v.close(i + 1).map_or(i + 1, |c| c + 1)
                } else {
                    i + 1
                };
                return self.statement(k, limit);
            }
            "func" | "fn" | "struct" | "class" | "enum" | "impl" | "trait" | "interface"
            | "mod"
                if v.ident(i + 1) || v.is(i + 1, "<") =>
            {
                let mut k = i + 1;
                while k < limit {
                    match v.t(k) {
                        "{" if !matches!(
                            v.t(k - 1),
                            "requires" | "ensures" | "ghost" | "invariant"
                        ) =>
                        {
                            return (v.close(k).map_or(limit, |c| c + 1), None);
                        }
                        "(" | "[" | "{" => k = v.close(k).unwrap_or(k),
                        ";" => return (k + 1, None),
                        _ if k > i + 1 && v.toks[k].newline && matches!(s, "mod" | "struct") => {
                            return (k, None)
                        }
                        _ => {}
                    }
                    k += 1;
                }
                return (limit, None);
            }
            "import" | "use" | "type" | "extern" => {
                let end = v.stmt_end(i, limit);
                return (end, None);
            }
            "const" | "static" if v.ident(i + 1) => {
                let name = if v.is(i + 1, "mut") { i + 2 } else { i + 1 };
                let end = v.binding_end(i, name + 1, limit);
                if self.contains(i, end) {
                    if let Some(eq) = (name + 1..end).find(|&j| v.is(j, "=")) {
                        self.eval_m(eq + 1, end);
                    }
                }
                return (end, None);
            }
            "if" | "while" | "guard" => return self.conditional(i, limit),
            "for" => {
                let Some(open) = self.body_open(i + 1, limit) else {
                    return (v.stmt_end(i, limit), None);
                };
                let close = v.close(open).unwrap_or(limit);
                let Some(kw) = (i + 1..open).find(|&k| v.is(k, "in")) else {
                    return (close + 1, None);
                };
                let iter = self.eval_m(kw + 1, open);
                if self.contains(i, kw) || self.contains(open, close + 1) {
                    let mark = self.scope.len();
                    let elem = iter.as_deref().and_then(element);
                    self.pattern(i + 1, kw, elem, locals::LocalKind::Binding);
                    self.hint_from(mark);
                    self.block(open + 1, close);
                    if !self.here(i, close + 1) {
                        self.scope.truncate(mark);
                    }
                }
                return (close + 1, None);
            }
            "loop" | "unsafe" | "defer" | "repeat" if v.is(i + 1, "{") => {
                let close = v.close(i + 1).unwrap_or(limit);
                let ty = self.scoped(i + 2, close);
                return (close + 1, ty);
            }
            "{" => {
                let close = v.close(i).unwrap_or(limit);
                let ty = self.scoped(i + 1, close);
                return (close + 1, ty);
            }
            "return" | "yield" | "break" => {
                let end = if i + 1 < limit
                    && !v.toks[i + 1].newline
                    && !matches!(v.t(i + 1), ";" | "}")
                {
                    v.stmt_end(i + 1, limit)
                } else {
                    i + 1
                };
                if self.contains(i + 1, end) {
                    self.eval_m(i + 1, end);
                }
                return (end, None);
            }
            _ => {}
        }
        let mut k = i;
        let mut kind = locals::LocalKind::Binding;
        let mut declared = false;
        if matches!(s, "let" | "var" | "mut") {
            declared = true;
            k += 1;
            if s == "mut" || v.is(k, "mut") {
                kind = locals::LocalKind::Mutable;
                if v.is(k, "mut") {
                    k += 1;
                }
            }
        }
        let pat_end = if v.is(k, "(") {
            v.close(k).map_or(k + 1, |c| c + 1)
        } else if declared && v.ident(k) && v.t(k).starts_with(char::is_uppercase) {
            let mut j = k;
            while v.is(j + 1, "::") && v.ident(j + 2) {
                j += 2;
            }
            if matches!(v.t(j + 1), "(" | "{") {
                v.close(j + 1).map_or(j + 1, |c| c + 1)
            } else {
                j + 1
            }
        } else {
            k + 1
        };
        let end = if v.ident(k) || v.is(k, "(") {
            v.binding_end(i, pat_end, limit)
        } else {
            v.stmt_end(i, limit)
        };
        let eq = {
            let mut j = pat_end;
            let mut found = None;
            while j < end {
                match v.t(j) {
                    "=" => {
                        found = Some(j);
                        break;
                    }
                    "(" | "[" | "{" => j = v.close(j).unwrap_or(j),
                    _ => {}
                }
                j += 1;
            }
            found
        };
        let annotated = v.is(pat_end, ":");
        let is_binding = declared
            || (v.ident(k) && (v.is(pat_end, "=") || (annotated && eq.is_some())))
            || (v.is(k, "(") && v.is(pat_end, "="));
        if is_binding && (v.ident(k) || v.is(k, "(")) {
            let annotation = if annotated {
                v.ty(pat_end + 1, eq.unwrap_or(end))
            } else {
                None
            };
            let value = match eq {
                Some(eq) => {
                    let mut stop = end;
                    // `let Some(x) = y else { ... }`
                    let mut j = eq + 1;
                    while j < end {
                        if v.is(j, "else") && v.is(j + 1, "{") {
                            stop = j;
                            break;
                        }
                        if matches!(v.t(j), "(" | "[" | "{") {
                            j = v.close(j).unwrap_or(j);
                        }
                        j += 1;
                    }
                    let inside_value = self.here(eq + 1, stop);
                    if annotation.is_some() && !self.contains(eq + 1, stop) {
                        None
                    } else if v.ident(k) && self.is_closure(eq + 1, stop) {
                        let expected = self.closure_arguments(v.t(k), stop, limit);
                        let t = self
                            .closure(eq + 1, stop, &expected)
                            .map(|(p, r)| fn_type(&p, &r));
                        if inside_value {
                            return (end, None);
                        }
                        t
                    } else {
                        self.expect = annotation.clone();
                        let t = self.eval_m(eq + 1, stop);
                        self.expect = None;
                        if inside_value {
                            return (end, None);
                        }
                        t
                    }
                }
                None => None,
            };
            let ty = annotation.or(value);
            if !declared && v.ident(k) {
                let name = v.t(k);
                if self.lookup(name).is_none()
                    && self
                        .o
                        .globals
                        .get(name)
                        .is_some_and(|g| g.at != v.toks[k].start)
                {
                    return (end, None);
                }
                if let Some(existing) = self.scope.iter_mut().rev().find(|b| b.name == name) {
                    if existing.ty.is_none() {
                        existing.ty = ty;
                    }
                    return (end, None);
                }
            }
            let before = self.scope.len();
            self.pattern(k, pat_end, ty, kind);
            if !annotated {
                self.hint_from(before);
            }
            return (end, None);
        }
        if let Some(eq) = eq {
            if self.contains(i, end) {
                self.eval_m(i, eq);
                self.eval_m(eq + 1, end);
            }
            return (end, None);
        }
        let ty = if end >= limit || self.contains(i, end) {
            self.eval_m(i, end)
        } else {
            None
        };
        (end, ty)
    }

    fn conditional(&mut self, i: usize, limit: usize) -> (usize, Option<String>) {
        let v = self.v;
        let kw = v.t(i);
        let Some(open) = self.body_open(i + 1, limit) else {
            return (v.stmt_end(i, limit), None);
        };
        let close = v.close(open).unwrap_or(limit);
        let mark = self.scope.len();
        let mut c = i + 1;
        while c < open {
            if v.is(c, "let") {
                let Some(eq) = (c + 1..open).find(|&k| v.is(k, "=")) else {
                    break;
                };
                let mut stop = eq + 1;
                while stop < open && !v.is(stop, "&&") {
                    if matches!(v.t(stop), "(" | "[" | "{") {
                        stop = v.close(stop).unwrap_or(stop);
                    }
                    stop += 1;
                }
                let ty = self.eval_m(eq + 1, stop);
                let before = self.scope.len();
                self.pattern(c + 1, eq, ty, locals::LocalKind::Binding);
                self.hint_from(before);
                c = stop + 1;
            } else {
                let mut stop = c;
                while stop < open && !(v.is(stop, "&&") && v.is(stop + 1, "let")) {
                    if matches!(v.t(stop), "(" | "[" | "{") {
                        stop = v.close(stop).unwrap_or(stop);
                    }
                    stop += 1;
                }
                if self.contains(c, stop) {
                    self.eval_m(c, stop);
                }
                c = stop + 1;
            }
        }
        if kw == "guard" {
            if self.here(open, close + 1) {
                self.scope.truncate(mark);
                self.block(open + 1, close);
            } else if self.hints.is_some() {
                let kept = self.scope.split_off(mark);
                self.scoped(open + 1, close);
                self.scope.extend(kept);
            }
            return (close + 1, None);
        }
        let ty =
            if self.contains(i, close + 1) || (self.cursor == usize::MAX && self.hints.is_none()) {
                self.block(open + 1, close)
            } else {
                None
            };
        if !self.here(i, close + 1) {
            self.scope.truncate(mark);
        }
        let mut next = close + 1;
        let mut result = ty;
        if v.is(next, "else") {
            if v.is(next + 1, "if") {
                let (n, t) = self.conditional(next + 1, limit);
                next = n;
                result = result.or(t);
            } else if v.is(next + 1, "{") {
                let end = v.close(next + 1).unwrap_or(limit);
                if self.contains(next + 1, end + 1)
                    || (result.is_none() && self.cursor == usize::MAX)
                {
                    let t = self.scoped(next + 2, end);
                    result = result.or(t);
                }
                next = end + 1;
            }
        }
        (next, result)
    }

    // ---- expressions ----

    fn eval(&self, a: usize, b: usize) -> Option<String> {
        let mut e = Engine::new(self.doc, usize::MAX);
        e.scope = self.scope.clone();
        e.owner = self.owner.clone();
        e.depth.set(self.depth.get() + 1);
        e.eval_m(a, b)
    }

    fn eval_m(&mut self, a: usize, b: usize) -> Option<String> {
        if a >= b || b > self.v.toks.len() || self.depth.get() > 40 {
            return None;
        }
        self.depth.set(self.depth.get() + 1);
        let r = self.expr(a, b);
        self.depth.set(self.depth.get() - 1);
        r
    }

    fn expr(&mut self, a: usize, b: usize) -> Option<String> {
        let v = self.v;
        let s = v.t(a);
        if s == "move" || s == "async" {
            return self.expr(a + 1, b);
        }
        if (s == "|" || s == "||") && v.closure_bar(a, b).is_some() {
            return self.closure(a, b, &[]).map(|(p, r)| fn_type(&p, &r));
        }
        if s == "if" {
            let saved = self.cursor;
            if !self.here(a, b) {
                self.cursor = usize::MAX;
            }
            let (_, t) = self.conditional(a, b);
            self.cursor = saved;
            if t.is_none() && self.hints.is_some() {
                return self.eval(a, b);
            }
            return t;
        }
        if s == "match" {
            return self.match_expr(a, b);
        }
        if s == "return" || s == "break" {
            self.eval_m(a + 1, b);
            return None;
        }
        // Top-level operators.
        let mut k = a;
        let mut ops: Vec<usize> = Vec::new();
        while k < b {
            let t = v.t(k);
            match t {
                "(" | "[" | "{" => k = v.close(k).unwrap_or(k),
                "::" if v.is(k + 1, "<") => k = v.angle_end(k + 1).unwrap_or(k),
                "|" | "||" if k > a && v.closure_start(k) => break,
                "as" => {
                    let mut end = k + 1;
                    while end < b && matches!(v.t(end), "&" | "*" | "mut" | "const" | "dyn") {
                        end += 1;
                    }
                    if matches!(v.t(end), "(" | "[") {
                        end = v.close(end).map_or(b, |c| c + 1);
                    } else {
                        end += 1;
                        while v.is(end, "::") && v.ident(end + 1) {
                            end += 2;
                        }
                        if let Some(c) = v.angle_end(end) {
                            end = c + 1;
                        }
                    }
                    let end = end.min(b);
                    if self.contains(a, k) {
                        self.eval_m(a, k);
                    }
                    if end < b {
                        let op = v.t(end);
                        if self.contains(end + 1, b) {
                            self.eval_m(end + 1, b);
                        }
                        if matches!(op, "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||") {
                            return Some("bool".into());
                        }
                    }
                    return v.ty(k + 1, end);
                }
                "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "|=" | "&=" => {
                    if self.contains(a, b) {
                        self.eval_m(a, k);
                        self.eval_m(k + 1, b);
                    }
                    return None;
                }
                "?" if k + 1 < b
                    && (k + 1..b).any(|j| v.is(j, ":"))
                    && !matches!(v.t(k + 1), "." | "?." | "?" | ")" | "]" | "," | ";") =>
                {
                    ops.push(k)
                }
                "?" => {}
                _ if k > a
                    && v.kind(k) == Kind::Punct
                    && is_binary(t)
                    && (!is_binary(v.t(k - 1)) || v.is(k - 1, "?")) =>
                {
                    ops.push(k)
                }
                _ => {}
            }
            k += 1;
        }
        if let Some(&first) = ops.first() {
            let has = |set: &[&str]| ops.iter().any(|&o| set.contains(&v.t(o)));
            let rest = |me: &mut Self| {
                if me.contains(first, b) {
                    for (n, &o) in ops.iter().enumerate() {
                        let stop = ops.get(n + 1).copied().unwrap_or(b);
                        if me.contains(o + 1, stop) {
                            me.eval_m(o + 1, stop);
                        }
                    }
                }
            };
            let left = self.eval_m(a, first);
            rest(self);
            if let Some(&q) = ops.iter().find(|&&o| v.is(o, "?")) {
                let colon = ops
                    .iter()
                    .find(|&&o| o > q && v.is(o, ":"))
                    .copied()
                    .unwrap_or(b);
                let yes = self.eval_m(q + 1, colon);
                let vague =
                    |t: &str| t == "Vec" || t == "_" || t.contains("<_") || t.contains(", _>");
                if yes.as_deref().is_none_or(vague) && colon < b {
                    if let Some(no) = self.eval(colon + 1, b).filter(|t| !vague(t)) {
                        return Some(no);
                    }
                }
                return yes;
            }
            if has(&["==", "!=", "<", ">", "<=", ">=", "&&", "||"]) {
                return Some("bool".into());
            }
            if has(&["..", "..="]) {
                return Some(format!("Range<{}>", or_unknown(left)));
            }
            if let Some(&q) = ops.iter().find(|&&o| v.is(o, "??")) {
                return left
                    .map(|l| arg(&l, 0))
                    .filter(|t| t != "_")
                    .or_else(|| self.eval_m(q + 1, b));
            }
            return left;
        }
        match s {
            "!" => {
                self.eval_m(a + 1, b);
                return Some("bool".into());
            }
            "-" => return self.eval_m(a + 1, b),
            "*" => return self.eval_m(a + 1, b).map(|t| deref(&t)),
            "&" => {
                if v.is(a + 1, "mut") {
                    return self.eval_m(a + 2, b).map(|t| format!("&mut {t}"));
                }
                return self.eval_m(a + 1, b).map(|t| reference(&t));
            }
            "await" => return self.eval_m(a + 1, b),
            _ => {}
        }
        self.chain(a, b)
    }

    fn match_expr(&mut self, a: usize, b: usize) -> Option<String> {
        let v = self.v;
        let open = self.body_open(a + 1, b)?;
        let close = v.close(open)?;
        let subject = self.eval_m(a + 1, open);
        let mut k = open + 1;
        let mut result = None;
        while k < close {
            let Some(arrow) = (k..close).find(|&j| v.is(j, "=>")) else {
                break;
            };
            let guard = (k..arrow).find(|&j| v.is(j, "if")).unwrap_or(arrow);
            let body = arrow + 1;
            let end = if v.is(body, "{") {
                v.close(body).map_or(close, |c| c + 1)
            } else {
                v.stmt_end(body, close)
            };
            let here = self.contains(k, end);
            if here || result.is_none() {
                let mark = self.scope.len();
                self.pattern(k, guard, subject.clone(), locals::LocalKind::Binding);
                self.hint_from(mark);
                if guard < arrow && self.contains(guard, arrow) {
                    self.eval_m(guard + 1, arrow);
                }
                let t = self.eval_m(body, end);
                if result.is_none() {
                    result = t.filter(|t| known(t));
                }
                if !self.here(k, end) {
                    self.scope.truncate(mark);
                }
            }
            k = end.max(k + 1);
            if v.is(k, ",") {
                k += 1;
            }
        }
        result
    }

    fn closure(
        &mut self,
        a: usize,
        b: usize,
        expected: &[String],
    ) -> Option<(Vec<String>, String)> {
        let v = self.v;
        let mut a = a;
        if v.is(a, "move") {
            a += 1;
        }
        let bar = v.closure_bar(a, b)?;
        let mark = self.scope.len();
        let mut params = Vec::new();
        if bar > a {
            for (n, (x, y)) in v.split(a + 1, bar, true).into_iter().enumerate() {
                let mut colon = x;
                while colon < y && !v.is(colon, ":") {
                    if matches!(v.t(colon), "(" | "[") {
                        colon = v.close(colon).unwrap_or(colon);
                    }
                    colon += 1;
                }
                let ty = if colon < y {
                    v.ty(colon + 1, y)
                } else {
                    expected.get(n).cloned()
                };
                params.push(or_unknown(ty.clone()));
                let before = self.scope.len();
                self.pattern(x, colon.min(y), ty, locals::LocalKind::Parameter);
                if colon >= y {
                    self.hint_from(before);
                }
            }
        }
        let mut body = bar + 1;
        let mut ret = None;
        if v.is(body, "->") {
            let open = self.body_open(body + 1, b)?;
            ret = v.ty(body + 1, open);
            body = open;
        }
        let value = if v.is(body, "{") && v.close(body) == Some(b - 1) {
            self.block(body + 1, b - 1)
        } else {
            self.eval_m(body, b)
        };
        if !self.here(a, b) {
            self.scope.truncate(mark);
        }
        Some((params, or_unknown(ret.or(value))))
    }

    /// The argument types of the first call to a local closure after its binding.
    fn closure_arguments(&self, name: &str, from: usize, limit: usize) -> Vec<String> {
        let v = self.v;
        let Some(at) = (from..limit).find(|&j| {
            v.is(j, name) && v.is(j + 1, "(") && !matches!(v.t(j - 1), "." | "::" | "?.")
        }) else {
            return Vec::new();
        };
        let Some(close) = v.close(at + 1) else {
            return Vec::new();
        };
        v.split(at + 2, close, false)
            .into_iter()
            .map(|(x, y)| or_unknown(self.eval(x, y)))
            .collect()
    }

    fn is_closure(&self, a: usize, b: usize) -> bool {
        let a = if self.v.is(a, "move") { a + 1 } else { a };
        a < b && matches!(self.v.t(a), "|" | "||") && self.v.closure_bar(a, b).is_some()
    }

    fn args(&mut self, open: usize, close: usize) {
        if self.contains(open + 1, close) {
            for (x, y) in self.v.split(open + 1, close, false) {
                if self.contains(x, y) {
                    self.eval_m(x, y);
                }
            }
        }
    }

    fn call_func(
        &mut self,
        f: &Func,
        map: &[(String, String)],
        open: usize,
        close: usize,
        turbofish: &[String],
    ) -> Option<String> {
        let args = self.v.split(open + 1, close, false);
        let mut map = map.to_vec();
        let params: Vec<_> = f.params.iter().filter(|p| p.name != "self").collect();
        for (n, g) in f.generics.iter().enumerate() {
            if let Some(t) = turbofish.get(n) {
                map.push((g.clone(), t.clone()));
            } else if let Some((i, _)) = params
                .iter()
                .enumerate()
                .find(|(_, p)| p.ty.as_deref() == Some(g))
            {
                if let Some(&(x, y)) = args.get(i) {
                    if let Some(t) = self.eval(x, y) {
                        map.push((g.clone(), t));
                    }
                }
            }
        }
        for (n, &(x, y)) in args.iter().enumerate() {
            if !self.contains(x, y) {
                continue;
            }
            let expected = params
                .get(n)
                .and_then(|p| p.ty.as_deref())
                .and_then(fn_parts);
            match expected {
                Some((ps, _)) if self.is_closure(x, y) => {
                    let ps: Vec<String> = ps.iter().map(|p| substitute(p, &map)).collect();
                    self.closure(x, y, &ps);
                }
                _ => {
                    self.eval_m(x, y);
                }
            }
        }
        f.ret.as_deref().map(|r| substitute(r, &map))
    }

    fn chain(&mut self, a: usize, b: usize) -> Option<String> {
        let v = self.v;
        let (mut ty, mut k) = self.primary(a, b);
        while k < b {
            match v.t(k) {
                "." | "?." => {
                    let optional = v.is(k, "?.") && !self.rust_numbers;
                    if v.is(k, "?.") && !optional {
                        ty = ty.map(|t| arg(&t, 0));
                    }
                    let name_at = k + 1;
                    let name = v.t(name_at);
                    if name == "await" {
                        k += 2;
                        continue;
                    }
                    let mut after = name_at + 1;
                    let mut turbofish = Vec::new();
                    if v.is(after, "::") && v.is(after + 1, "<") {
                        if let Some(c) = v.angle_end(after + 1) {
                            turbofish = v
                                .split(after + 2, c, true)
                                .into_iter()
                                .filter_map(|(x, y)| v.ty(x, y))
                                .collect();
                            after = c + 1;
                        }
                    }
                    let call = (v.is(after, "(") && after < b)
                        .then(|| v.close(after))
                        .flatten();
                    let recv = ty.take().map(|t| self.alias(t));
                    let recv = if optional {
                        recv.map(|r| arg(&r, 0))
                    } else {
                        recv
                    };
                    let hit = self.target == Some(name_at);
                    if hit {
                        self.receiver = recv.clone();
                    }
                    let out = match call {
                        Some(c) => {
                            let r = self.method(recv.as_deref(), name, after, c, &turbofish, hit);
                            k = c + 1;
                            r
                        }
                        None => {
                            k = after;
                            let found = recv.as_deref().and_then(|r| self.field_of(r, name));
                            if hit {
                                if let (Some(r), Some((t, comment))) = (&recv, &found) {
                                    self.member = Some(Member::Field {
                                        owner: head(r),
                                        name: name.to_owned(),
                                        ty: t.clone(),
                                        comment: comment.clone(),
                                    });
                                }
                            }
                            found.map(|f| f.0)
                        }
                    };
                    ty = if optional {
                        out.map(|o| format!("Option<{o}>"))
                    } else {
                        out
                    };
                }
                "?" => {
                    ty = ty.map(|t| arg(&t, 0));
                    k += 1;
                }
                "[" => {
                    let Some(c) = v.close(k) else { break };
                    self.args(k, c);
                    let range = (k + 1..c).any(|j| matches!(v.t(j), ".." | "..="));
                    ty = ty.and_then(|t| {
                        let h = head(&t);
                        if is_json(&t) {
                            Some("json".into())
                        } else if range {
                            Some(if is_text(&h) {
                                "str".into()
                            } else {
                                format!("[{}]", arg(&t, 0))
                            })
                        } else if is_map(&h) {
                            Some(arg(&t, 1))
                        } else if is_list(&h) {
                            Some(arg(&t, 0))
                        } else if strip_ref(&t) == "serde_json::Value" {
                            Some("serde_json::Value".into())
                        } else {
                            None
                        }
                    });
                    k = c + 1;
                }
                "(" => {
                    let Some(c) = v.close(k) else { break };
                    self.args(k, c);
                    ty = ty.as_deref().and_then(fn_parts).map(|(_, r)| r);
                    k = c + 1;
                }
                _ => break,
            }
        }
        ty
    }

    fn primary(&mut self, a: usize, b: usize) -> (Option<String>, usize) {
        let v = self.v;
        let s = v.t(a);
        match v.kind(a) {
            Kind::Number => {
                let suffix = [
                    "usize", "isize", "u8", "u16", "u32", "u64", "u128", "i8", "i16", "i32", "i64",
                    "i128", "f32", "f64",
                ]
                .into_iter()
                .find(|x| s.ends_with(x) && !s.starts_with("0x"));
                let t = suffix.map(str::to_owned).unwrap_or_else(|| {
                    if s.contains('.') {
                        if self.rust_numbers { "f64" } else { "float" }.into()
                    } else if self.rust_numbers {
                        "i64".into()
                    } else {
                        "int".into()
                    }
                });
                return (Some(t), a + 1);
            }
            Kind::Str => {
                let t = if s.starts_with('b') {
                    "&[u8]"
                } else if self.rust_numbers {
                    "&str"
                } else {
                    "String"
                };
                return (Some(t.into()), a + 1);
            }
            Kind::Char => {
                return (
                    Some(if s.starts_with('b') { "u8" } else { "char" }.into()),
                    a + 1,
                )
            }
            _ => {}
        }
        match s {
            "true" | "false" => return (Some("bool".into()), a + 1),
            "(" => {
                let Some(c) = v.close(a) else {
                    return (None, b);
                };
                let items = v.split(a + 1, c, false);
                if items.len() == 1 && !v.is(c - 1, ",") {
                    return (self.eval_m(a + 1, c), c + 1);
                }
                let tys: Vec<String> = items
                    .into_iter()
                    .map(|(x, y)| or_unknown(self.eval_m(x, y)))
                    .collect();
                return (Some(format!("({})", tys.join(", "))), c + 1);
            }
            "[" => {
                let Some(c) = v.close(a) else {
                    return (None, b);
                };
                let items = v.split(a + 1, c, false);
                let Some(&(x, y)) = items.first() else {
                    return (Some("Vec".into()), c + 1);
                };
                let semi = (x..y).find(|&j| v.is(j, ";"));
                let elem = self.eval_m(x, semi.unwrap_or(y));
                for &(p, q) in &items[1..] {
                    if self.contains(p, q) {
                        self.eval_m(p, q);
                    }
                }
                let t = match elem {
                    Some(e) if self.rust_numbers => format!(
                        "[{e}; {}]",
                        if let Some(semi) = semi {
                            v.text(semi + 1, c)
                        } else {
                            items.len().to_string()
                        }
                    ),
                    Some(e) => format!("Vec<{e}>"),
                    None => "Vec".into(),
                };
                return (Some(t), c + 1);
            }
            "{" => {
                let Some(c) = v.close(a) else {
                    return (None, b);
                };
                return (self.scoped(a + 1, c), c + 1);
            }
            _ => {}
        }
        if !v.ident(a) {
            return (None, b);
        }
        // Path.
        let mut segs = vec![a];
        let mut k = a + 1;
        let mut turbofish = Vec::new();
        while v.is(k, "::") && k < b {
            if v.is(k + 1, "<") {
                let Some(c) = v.angle_end(k + 1) else { break };
                turbofish = v
                    .split(k + 2, c, true)
                    .into_iter()
                    .filter_map(|(x, y)| v.ty(x, y))
                    .collect();
                k = c + 1;
            } else if v.ident(k + 1) {
                segs.push(k + 1);
                k += 2;
            } else {
                break;
            }
        }
        let last = *segs.last().unwrap();
        let name = v.t(last);
        if v.is(k, "!") && matches!(v.t(k + 1), "(" | "[" | "{") {
            let Some(c) = v.close(k + 1) else {
                return (None, b);
            };
            let items = v.split(k + 2, c, false);
            for &(x, y) in &items {
                if self.contains(x, y) {
                    self.eval_m(x, y);
                }
            }
            let t = match name {
                "format" => Some(self.spell("String".into())),
                "include_str" => Some(if self.rust_numbers {
                    "&str".into()
                } else {
                    self.spell("String".into())
                }),
                "matches" => Some("bool".into()),
                "vec" => {
                    let e = items.first().and_then(|&(x, y)| {
                        let semi = (x..y).find(|&j| v.is(j, ";")).unwrap_or(y);
                        self.eval(x, semi)
                    });
                    Some(e.map_or("Vec".into(), |e| format!("Vec<{e}>")))
                }
                "json" => Some("serde_json::Value".into()),
                _ => None,
            };
            return (t, c + 1);
        }
        let call = (v.is(k, "(") && k < b).then(|| v.close(k)).flatten();
        let end = call.map_or(k, |c| c + 1);
        if segs.len() > 1 {
            let t = self.path(&segs, call.map(|c| (k, c)), &turbofish);
            if call.is_none() && v.is(k, "{") && name.starts_with(char::is_uppercase) {
                if let Some(c) = v.close(k) {
                    self.struct_fields(k, c);
                    return (t, c + 1);
                }
            }
            return (t, end);
        }
        if let Some(c) = call {
            let args = v.split(k + 1, c, false);
            let first = |me: &mut Self| args.first().and_then(|&(x, y)| me.eval_m(x, y));
            let t = match name {
                "Some" => Some(format!("Option<{}>", or_unknown(first(self)))),
                "Ok" => Some(format!("Result<{}, _>", or_unknown(first(self)))),
                "Err" => Some(format!("Result<_, {}>", or_unknown(first(self)))),
                _ => {
                    if let Some(local) = self.lookup(name).and_then(|l| l.ty.clone()) {
                        self.args(k, c);
                        fn_parts(&local).map(|(_, r)| r)
                    } else if let Some(f) = self.function(name) {
                        self.call_func(&f, &[], k, c, &turbofish)
                    } else if let Some((owner, f)) = self
                        .owner
                        .clone()
                        .and_then(|o| self.method_of(&o, name).map(|(f, _)| (o, f)))
                    {
                        let map = self.type_map(&owner);
                        self.call_func(&f, &map, k, c, &turbofish)
                    } else {
                        self.args(k, c);
                        self.function_return(name).or_else(|| {
                            (name.starts_with(char::is_uppercase)
                                && (self.with_type(name, |_, _| ()).is_some()
                                    || imported_managed_class(self.doc, name).is_some()))
                            .then(|| name.to_owned())
                        })
                    }
                }
            };
            return (t, end);
        }
        if name == "json"
            && k < b
            && (v.is(k, "{")
                || (v.is(k, "[")
                    && self.lookup(name).is_none()
                    && !self.o.globals.contains_key(name)))
        {
            if let Some(c) = v.close(k) {
                self.struct_fields(k, c);
                return (Some("json".into()), c + 1);
            }
        }
        if v.is(k, "{") && k < b && name.starts_with(char::is_uppercase) {
            if let Some(c) = v.close(k) {
                self.struct_fields(k, c);
                return (Some(self.alias(name.to_owned())), c + 1);
            }
        }
        if let Some(l) = self.lookup(name) {
            return (l.ty.clone(), k);
        }
        if let Some(owner) = self.owner.clone() {
            if let Some((t, _)) = self.field_of(&owner, name) {
                return (Some(t), k);
            }
        }
        if name == "None" {
            return (Some("Option<_>".into()), k);
        }
        if let Some(g) = self.o.globals.get(name) {
            let t = g.ty.clone().or_else(|| {
                let mut e = Engine::new(self.doc, usize::MAX);
                e.depth.set(self.depth.get() + 5);
                e.eval_m(g.value.0, g.value.1)
            });
            return (t, k);
        }
        if let Some((export, m)) = imported_module(self.doc, name) {
            if let Some(g) = outline_of(&m).globals.get(&export) {
                let t =
                    g.ty.clone()
                        .or_else(|| Engine::new(&m, usize::MAX).eval_m(g.value.0, g.value.1));
                return (t, k);
            }
        }
        if let Some(f) = self.function(name) {
            let ps: Vec<String> = f.params.iter().map(|p| or_unknown(p.ty.clone())).collect();
            return (Some(fn_type(&ps, f.ret.as_deref().unwrap_or("void"))), k);
        }
        (None, k)
    }

    fn struct_fields(&mut self, open: usize, close: usize) {
        if !self.contains(open + 1, close) {
            return;
        }
        let v = self.v;
        for (x, y) in v.split(open + 1, close, false) {
            if self.contains(x, y) {
                if v.is(x + 1, ":") {
                    self.eval_m(x + 2, y);
                } else {
                    self.eval_m(x, y);
                }
            }
        }
    }

    fn path(
        &mut self,
        segs: &[usize],
        call: Option<(usize, usize)>,
        turbofish: &[String],
    ) -> Option<String> {
        let v = self.v;
        let names: Vec<&str> = segs.iter().map(|&i| v.t(i)).collect();
        let n = names.len();
        let last = names[n - 1];
        let owner_raw = names[n - 2];
        let hit = self.target == Some(segs[n - 1]);
        let owner = if owner_raw == "Self" {
            self.owner.clone().unwrap_or_default()
        } else {
            owner_raw.to_owned()
        };
        if hit {
            self.receiver = Some(owner.clone());
        }
        let full = names.join("::");

        // library::item
        if n == 2 {
            if let Some(module) = library_named(self.doc, owner_raw) {
                if let Some(found) = self.library_member(module, last, call, hit) {
                    return found;
                }
            }
        }
        if n == 3 && names[1].starts_with(char::is_uppercase) {
            if let Some(module) = library_named(self.doc, names[0]) {
                if let Some(class) = library_info::class_of(module, owner_raw) {
                    if let Some(m) = class.methods.get(last) {
                        if hit {
                            self.member = Some(Member::Path {
                                markdown: managed_method_markdown(module, owner_raw, m),
                            });
                        }
                        if let Some((x, y)) = call {
                            self.args(x, y);
                        }
                        return m.return_type.as_ref().map(|r| {
                            if r == "Self" {
                                owner_raw.to_owned()
                            } else {
                                r.clone()
                            }
                        });
                    }
                }
            }
        }

        // module::item
        if owner_raw.starts_with(char::is_lowercase) {
            let module = if names[0] == "crate" {
                crate_module(self.doc, &names[..n - 1].join("::"))
            } else if n == 2 {
                module_named(self.doc, owner_raw)
            } else {
                None
            };
            if let Some(m) = module {
                let o = outline_of(&m);
                if hit {
                    self.member =
                        declaration_in(&m, last).map(|markdown| Member::Path { markdown });
                }
                if let Some(f) = o.funcs.get(last).cloned() {
                    return match call {
                        Some((x, y)) => self.call_func(&f, &[], x, y, turbofish),
                        None => Some(fn_type(
                            &f.params
                                .iter()
                                .map(|p| or_unknown(p.ty.clone()))
                                .collect::<Vec<_>>(),
                            f.ret.as_deref().unwrap_or("void"),
                        )),
                    };
                }
                if let Some(g) = o.globals.get(last) {
                    return g
                        .ty
                        .clone()
                        .or_else(|| Engine::new(&m, usize::MAX).eval_m(g.value.0, g.value.1));
                }
                if o.types.contains_key(last) {
                    return Some(last.to_owned());
                }
            }
            if let Some((x, y)) = call {
                self.args(x, y);
            }
            return match full.as_str() {
                "std::mem::take" | "mem::take" => call
                    .and_then(|(x, y)| self.eval(x + 1, y))
                    .map(|t| deref(&t)),
                "serde_json::from_str" | "serde_json::from_slice" | "serde_json::from_value" => {
                    let t = turbofish.first().cloned().or_else(|| {
                        self.expect.as_deref().map(|e| {
                            if matches!(head(e).as_str(), "Option" | "Result") {
                                arg(e, 0)
                            } else {
                                e.to_owned()
                            }
                        })
                    });
                    Some(format!(
                        "Result<{}, serde_json::Error>",
                        t.unwrap_or_else(|| "serde_json::Value".into())
                    ))
                }
                "serde_json::to_string" | "serde_json::to_string_pretty" => {
                    Some("Result<String, serde_json::Error>".into())
                }
                "serde_json::to_value" => {
                    Some("Result<serde_json::Value, serde_json::Error>".into())
                }
                "std::fs::read_to_string" | "fs::read_to_string" => {
                    Some("Result<String, _>".into())
                }
                "std::fs::read" | "fs::read" => Some("Result<Vec<u8>, _>".into()),
                _ => None,
            };
        }

        // Type::member
        if let Some((module, class)) = has_managed_import(self.doc)
            .then(|| imported_managed_class(self.doc, &owner))
            .flatten()
        {
            if let Some(m) = class.methods.get(last) {
                if hit {
                    self.member = Some(Member::Path {
                        markdown: managed_method_markdown(
                            module,
                            canonical_managed_type(module, class, &owner),
                            m,
                        ),
                    });
                }
                if let Some((x, y)) = call {
                    self.args(x, y);
                }
                return m.return_type.as_ref().map(|r| {
                    if r == "Self" {
                        owner.clone()
                    } else {
                        r.clone()
                    }
                });
            }
        }
        if let Some((f, comment)) = self.method_of(&owner, last) {
            let map = vec![("Self".to_owned(), owner.clone())];
            if hit {
                self.member = Some(Member::Method {
                    owner: owner.clone(),
                    signature: func_signature(&f, &map),
                    comment,
                });
            }
            return match call {
                Some((x, y)) => self.call_func(&f, &map, x, y, turbofish),
                None => None,
            };
        }
        if let Some(Some(var)) = self.with_type(&owner, |_, d| {
            d.variants.iter().find(|x| x.name == last).cloned()
        }) {
            if hit {
                self.member = Some(Member::Path {
                    markdown: format!(
                        "```mikasa\n{owner}::{}\n```\n\nVariant of `{owner}`.",
                        var.text
                    ),
                });
            }
            if let Some((x, y)) = call {
                self.args(x, y);
            }
            return Some(owner);
        }
        let args = call
            .map(|(x, y)| v.split(x + 1, y, false))
            .unwrap_or_default();
        let first = args.first().and_then(|&(x, y)| self.eval(x, y));
        if let Some((x, y)) = call {
            self.args(x, y);
        }
        let generic = |h: &str| {
            if turbofish.is_empty() {
                h.to_owned()
            } else {
                format!("{h}<{}>", turbofish.join(", "))
            }
        };
        let t = match (owner.as_str(), last) {
            ("String", "new" | "from" | "with_capacity" | "from_utf8_lossy") => {
                Some("String".into())
            }
            ("String", "from_utf8") => Some("Result<String, _>".into()),
            ("Vec", "new" | "with_capacity") => Some(generic("Vec")),
            ("Vec", "from") => Some(first.map_or("Vec".into(), |f| format!("Vec<{}>", arg(&f, 0)))),
            (h, "new" | "with_capacity") if is_map(h) || is_set(h) || is_list(h) => {
                Some(generic(h))
            }
            ("Box" | "Rc" | "Arc" | "Mutex" | "RwLock" | "RefCell" | "Cell", "new") => {
                Some(format!("{owner}<{}>", or_unknown(first)))
            }
            ("Option", "Some") => Some(format!("Option<{}>", or_unknown(first))),
            ("Option", "None") => Some("Option<_>".into()),
            ("PathBuf" | "Path", "new" | "from") => Some(owner.clone()),
            ("Instant" | "SystemTime", "now") => Some(owner.clone()),
            ("Duration", l) if l.starts_with("from_") => Some("Duration".into()),
            (h, "parse" | "from_str") if is_number(h) || h == "bool" || h == "char" => {
                Some(format!("Result<{h}, _>"))
            }
            (
                h,
                "from" | "default" | "MAX" | "MIN" | "EPSILON" | "INFINITY" | "NAN"
                | "NEG_INFINITY",
            ) if is_number(h) => Some(h.into()),
            (h, "try_from") if is_number(h) => Some(format!("Result<{h}, _>")),
            ("char", "from_u32" | "from_digit") => Some("Option<char>".into()),
            (h, "new") if h.starts_with("Atomic") => Some(h.into()),
            (h, "default" | "new") if self.with_type(h, |_, _| ()).is_some() => Some(h.into()),
            (h, "new") if call.is_some() => Some(h.into()),
            _ => None,
        };
        if hit && self.member.is_none() {
            if let Some(t) = &t {
                self.member = Some(Member::Path {
                    markdown: format!("```mikasa\n{t} {owner}::{last}\n```"),
                });
            }
        }
        t
    }

    /// A member of a built-in library reached through its module alias.
    fn library_member(
        &mut self,
        module: &str,
        name: &str,
        call: Option<(usize, usize)>,
        hit: bool,
    ) -> Option<Option<String>> {
        let symbol = builtin_catalog::get(module)?.symbols.get(name)?;
        if hit {
            self.member = Some(Member::Path {
                markdown: symbol_markdown(module, symbol),
            });
        }
        let ret = library_return(module, symbol).map(|t| {
            self.spell(if t == "JsonValue" && !self.rust_numbers {
                "json".into()
            } else {
                t
            })
        });
        let Some((x, y)) = call else {
            return Some(match &symbol.params {
                Some(params) => Some(fn_type(
                    &params
                        .iter()
                        .map(|p| or_unknown(p.type_name.clone()))
                        .collect::<Vec<_>>(),
                    ret.as_deref().unwrap_or("void"),
                )),
                None if name.starts_with(char::is_uppercase) => Some(name.to_owned()),
                None => ret,
            });
        };
        self.args(x, y);
        Some(ret.or_else(|| {
            (symbol.params.is_none() && name.starts_with(char::is_uppercase))
                .then(|| name.to_owned())
        }))
    }

    fn method(
        &mut self,
        recv: Option<&str>,
        name: &str,
        open: usize,
        close: usize,
        turbofish: &[String],
        hit: bool,
    ) -> Option<String> {
        let Some(recv) = recv else {
            self.args(open, close);
            return None;
        };
        let h = head(recv);
        if matches!(h.as_str(), "Box" | "Rc" | "Arc") && !matches!(name, "clone") {
            return self.method(Some(&arg(recv, 0)), name, open, close, turbofish, hit);
        }
        if h == "Cow" && name != "clone" && name != "into_owned" {
            let inner = parts(recv).1.last().cloned().unwrap_or_default();
            return self.method(Some(&inner), name, open, close, turbofish, hit);
        }
        if h == "Cow" && name == "into_owned" {
            let inner = parts(recv).1.last().cloned().unwrap_or_default();
            return Some(if inner == "str" {
                "String".into()
            } else if inner.starts_with('[') {
                format!("Vec<{}>", arg(&inner, 0))
            } else {
                inner
            });
        }
        if let Some((_, class)) = (h.starts_with(char::is_uppercase)
            && has_managed_import(self.doc))
        .then(|| related_managed_class(self.doc, &h))
        .flatten()
        {
            if let Some(m) = class.methods.get(name) {
                if hit {
                    self.member = Some(Member::Managed { owner: h.clone() });
                }
                self.args(open, close);
                return m
                    .return_type
                    .as_ref()
                    .map(|r| if r == "Self" { h.clone() } else { r.clone() });
            }
        }
        if let Some((f, comment)) = self.method_of(recv, name) {
            let map = self.type_map(recv);
            if hit {
                self.member = Some(Member::Method {
                    owner: h.clone(),
                    signature: func_signature(&f, &map),
                    comment,
                });
            }
            return self.call_func(&f, &map, open, close, turbofish);
        }
        let user = self.with_type(&h, |_, _| ()).is_some();
        let table = if user { None } else { self.table(recv) };
        let native = if user {
            &[][..]
        } else {
            self.native_table(recv)
        };
        let common = bm::COMMON;
        let found = native
            .iter()
            .find(|m| m.name == name)
            .or_else(|| table.and_then(|t| t.iter().find(|m| m.name == name)))
            .or_else(|| {
                common
                    .iter()
                    .find(|m| m.name == name)
                    .filter(|_| table.is_some() || user)
            });
        let Some(m) = found else {
            self.args(open, close);
            if user {
                return locals::Types::method(&FileTypes(self.doc), &h, name);
            }
            let std = stdlib_methods::methods_for(&h)
                .iter()
                .find(|m| m.label == name)?;
            if hit {
                self.member = Some(Member::Builtin {
                    signature: std.signature(Some(&h)),
                    doc: std.doc,
                    receiver: recv.to_owned(),
                });
            }
            return std
                .return_type(strip_ref(recv))
                .filter(|r| r != "T" && r != "V");
        };
        let (ret, signature) = self.apply_builtin(recv, m, open, close, turbofish);
        if hit {
            self.member = Some(Member::Builtin {
                signature,
                doc: m.doc,
                receiver: recv.to_owned(),
            });
        }
        Some(ret)
    }

    fn table(&self, recv: &str) -> Option<&'static [Method]> {
        if self.rust_numbers && is_json(recv) {
            return Some(bm::JSON);
        }
        builtin_table(recv)
    }

    fn native_table(&self, recv: &str) -> &'static [Method] {
        if self.rust_numbers {
            return &[];
        }
        let h = head(recv);
        if is_text(&h) {
            bm::NATIVE_TEXT
        } else if is_list(&h) {
            bm::NATIVE_VEC
        } else if h == "int" {
            bm::NATIVE_NUMBER
        } else {
            &[]
        }
    }

    fn apply_builtin(
        &mut self,
        recv: &str,
        m: &Method,
        open: usize,
        close: usize,
        turbofish: &[String],
    ) -> (String, String) {
        let h = head(recv);
        let elem = if let Some(rest) = h.strip_prefix("Atomic") {
            match rest {
                "Bool" => "bool".to_owned(),
                "Usize" => "usize".into(),
                "Isize" => "isize".into(),
                other => other.to_lowercase(),
            }
        } else {
            arg(recv, 0)
        };
        let args = self.v.split(open + 1, close, false);
        let mut f = "_".to_owned();
        let mut g = "_".to_owned();
        let idx = self.index_ty();
        let fill = |s: &str, f: &str, g: &str| -> String {
            let derefed = {
                let e = strip_ref(&elem);
                if e == "String" {
                    "&str".to_owned()
                } else if head(e) == "Vec" {
                    format!("&[{}]", arg(e, 0))
                } else {
                    format!("&{e}")
                }
            };
            let pairs = [
                ("$F0", f.to_owned()),
                ("$S", strip_ref(recv).to_owned()),
                ("$T", elem.clone()),
                ("$R", reference(&elem)),
                ("$K", arg(recv, 0)),
                ("$V", arg(recv, 1)),
                ("$E", arg(recv, 1)),
                ("$F", f.to_owned()),
                ("$G", g.to_owned()),
                ("$I", idx.to_owned()),
                ("$C", deref(&elem)),
                ("$D", derefed),
            ];
            let mut out = s.to_owned();
            for (k, val) in pairs {
                out = out.replace(k, &val);
            }
            out
        };
        let closure_at = args.iter().rposition(|&(x, y)| self.is_closure(x, y));
        let folds = m.closure.starts_with("$F0");
        if folds {
            f = or_unknown(args.first().and_then(|&(x, y)| self.eval(x, y)));
        }
        let expected = if m.closure.is_empty() {
            Vec::new()
        } else {
            split_top(&fill(m.closure, &f, &g))
        };
        for (n, &(x, y)) in args.iter().enumerate() {
            if Some(n) == closure_at {
                let want = m.ret.contains("$F") || m.ret.contains("$G");
                if want || self.contains(x, y) {
                    if let Some((_, r)) = self.closure(x, y, &expected) {
                        if !folds {
                            f = r;
                        }
                    }
                }
            } else if self.contains(x, y) {
                self.eval_m(x, y);
            }
        }
        if closure_at.is_none() && (m.ret.contains("$F") || m.ret.contains("$G")) && !folds {
            if let Some(&(x, y)) = args.last() {
                if let Some((_, r)) = self.eval(x, y).as_deref().and_then(fn_parts) {
                    f = r;
                }
            }
        }
        if m.ret.contains("$G") {
            g = match m.name {
                "flatten" => inside(&elem),
                "concat" if is_text(&head(&elem)) => "str".into(),
                "concat" => format!("Vec<{}>", inside(&elem)),
                "zip" => args
                    .first()
                    .and_then(|&(x, y)| self.eval(x, y))
                    .map_or("_".into(), |t| inside(&t)),
                "ok_or" | "then_some" => {
                    or_unknown(args.first().and_then(|&(x, y)| self.eval(x, y)))
                }
                "parse" => turbofish
                    .first()
                    .cloned()
                    .or_else(|| {
                        self.expect.as_deref().map(|e| {
                            if matches!(head(e).as_str(), "Option" | "Result") {
                                arg(e, 0)
                            } else {
                                e.to_owned()
                            }
                        })
                    })
                    .unwrap_or_else(|| "_".into()),
                _ => inside(&f),
            };
        }
        let mut ret = self.spell(fill(m.ret, &f, &g));
        if m.name == "collect" && h == "Iter" {
            if let Some(t) = turbofish.first() {
                ret = if t.contains('_') || !t.contains('<') && t != "String" {
                    format!("{}<{elem}>", head(t))
                } else {
                    t.clone()
                };
                if t == "String" {
                    ret = t.clone();
                }
            } else if let Some(e) = self.expect.as_deref() {
                if is_list(&head(e)) || is_set(&head(e)) || is_map(&head(e)) || head(e) == "String"
                {
                    ret = e.to_owned();
                }
            } else if head(&elem) == "Result" {
                ret = format!("Result<Vec<{}>, {}>", arg(&elem, 0), arg(&elem, 1));
            } else if head(&elem) == "Option" {
                ret = format!("Option<Vec<{}>>", arg(&elem, 0));
            } else if elem == "char" {
                ret = "String".into();
            }
        }
        if matches!(m.name, "unsigned_abs" | "abs_diff") {
            ret = match h.as_str() {
                "i8" => "u8".into(),
                "i16" => "u16".into(),
                "i32" => "u32".into(),
                "i64" => "u64".into(),
                "i128" => "u128".into(),
                "isize" => "usize".into(),
                _ => ret,
            };
        }
        if m.name == "sum" || m.name == "product" {
            if let Some(t) = turbofish.first() {
                ret = t.clone();
            }
        }
        let params = self.spell(fill(m.params, &f, &g));
        let params =
            if expected.is_empty() || (is_text(&h) && closure_at.is_none() && !args.is_empty()) {
                params
            } else {
                let out = match m.name {
                    "filter" | "any" | "all" | "find" | "position" | "rposition" | "retain"
                    | "skip_while" | "take_while" | "partition" | "is_some_and" | "is_none_or"
                    | "is_ok_and" => "bool".to_owned(),
                    _ if is_text(&h) => "bool".into(),
                    "for_each" | "inspect" | "and_modify" => "void".into(),
                    _ => f.clone(),
                };
                let sig = fn_type(&expected, &out);
                let label = if is_text(&h) { "pattern" } else { "f" };
                split_top(&params)
                    .into_iter()
                    .map(|p| if p == label { format!("{p}: {sig}") } else { p })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
        let signature = format!("{ret} {}({params})", m.name);
        (ret, signature)
    }
}

fn is_binary(t: &str) -> bool {
    matches!(
        t,
        "+" | "-"
            | "*"
            | "/"
            | "%"
            | "=="
            | "!="
            | "<"
            | ">"
            | "<="
            | ">="
            | "&&"
            | "||"
            | ".."
            | "..="
            | "??"
            | "?"
            | ":"
            | "|"
            | "&"
            | "^"
    )
}

pub fn builtin_table(ty: &str) -> Option<&'static [Method]> {
    let raw = strip_ref(ty);
    if raw == "serde_json::Value" {
        return Some(bm::JSON);
    }
    if raw.starts_with("serde_json::Map") {
        return Some(bm::MAP);
    }
    if is_json(raw) {
        return Some(&[]);
    }
    let h = head(ty);
    Some(match h.as_str() {
        "Iter" | "Range" | "RangeInclusive" => bm::ITER,
        h if is_list(h) => bm::VEC,
        h if is_text(h) => bm::TEXT,
        "Option" => bm::OPTION,
        "Result" => bm::RESULT,
        h if is_map(h) => bm::MAP,
        h if is_set(h) => bm::SET,
        "Entry" => bm::ENTRY,
        "char" => bm::CHAR,
        "bool" => bm::BOOL,
        h if is_number(h) => bm::NUMBER,
        "Mutex" | "RwLock" | "RefCell" | "Cell" => bm::LOCK,
        h if h.starts_with("Atomic") => bm::ATOMIC,
        "Path" | "PathBuf" => bm::PATH,
        "Instant" | "Duration" => bm::TIME,
        _ => return None,
    })
}

fn token_at(o: &Outline, byte: usize) -> Option<usize> {
    let i = o.toks.partition_point(|t| t.end <= byte);
    if o.toks.get(i).is_some_and(|t| t.start <= byte) {
        return Some(i);
    }
    (i > 0 && o.toks[i - 1].end == byte).then(|| i - 1)
}

pub fn short_type(ty: &str) -> String {
    if ty.chars().count() <= 32 {
        return ty.to_owned();
    }
    let cut: String = ty.chars().take(30).collect();
    format!("{cut}…")
}

/// Inferred types of bindings between two byte offsets.
pub fn type_hints(doc: &Document, start: usize, end: usize) -> Vec<(usize, String)> {
    let mut e = Engine::new(doc, usize::MAX);
    e.hints = Some(Hints {
        start,
        end,
        found: Vec::new(),
    });
    let v = e.v;
    let o = e.o;
    let mut bodies: Vec<_> = o
        .bodies
        .iter()
        .filter(|(a, b, ..)| v.toks[*a].start <= end && start <= v.toks[*b].end)
        .cloned()
        .collect();
    bodies.sort_by_key(|b| b.0);
    for (open, close, owner, name) in bodies {
        e.scope.clear();
        e.owner = owner.clone();
        let func = match &owner {
            Some(o) => {
                e.o.types
                    .get(o)
                    .and_then(|t| t.methods.iter().find(|m| m.body == Some((open, close))))
                    .cloned()
            }
            None => e.o.funcs.get(&name).cloned(),
        };
        if let Some(f) = func {
            e.bind_params(&f);
        }
        e.block(open + 1, close);
    }
    e.scope.clear();
    e.owner = None;
    e.block(0, v.toks.len());
    let mut found = e.hints.take().map(|h| h.found).unwrap_or_default();
    found.sort();
    found.dedup_by_key(|h| h.0);
    found
}

pub fn analyze(doc: &Document, byte: usize) -> Engine<'_> {
    let mut e = Engine::new(doc, byte);
    if let Some(i) = token_at(e.o, byte) {
        if e.v.ident(i) && i > 0 && matches!(e.v.t(i - 1), "." | "?." | "::") {
            e.target = Some(i);
        }
    }
    e.run();
    e
}

/// The receiver type before the `.` that precedes `byte`.
pub fn receiver_before(doc: &Document, byte: usize) -> Option<String> {
    let o = outline_of(doc);
    let v = o.view(doc.source());
    let mut i = o.toks.partition_point(|t| t.end <= byte);
    if v.is(i, ".") || v.is(i, "..") || v.is(i, "..=") {
        return None;
    }
    if i > 0 && v.ident(i - 1) && o.toks[i - 1].end == byte {
        i -= 1;
    } else if (v.ident(i) && o.toks[i].start < byte) || (i > 0 && matches!(v.t(i - 1), "." | "?."))
    {
    } else {
        return None;
    }
    let dot = i.checked_sub(1)?;
    if !matches!(v.t(dot), "." | "?.") || dot == 0 {
        return None;
    }
    // Walk back to the start of the chain.
    let mut start = dot;
    while start > 0 {
        let p = start - 1;
        match v.t(p) {
            ")" | "]" => {
                start = v.open(p)?;
                if start > 0 && v.is(start - 1, ">") {
                    let mut depth = 0;
                    let mut j = start - 1;
                    loop {
                        match v.t(j) {
                            ">" => depth += 1,
                            "<" => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        j = j.checked_sub(1)?;
                    }
                    if j > 0 && v.is(j - 1, "::") {
                        start = j - 1;
                    }
                }
                if start > 0 && v.is(start - 1, "!") {
                    start -= 1;
                }
                if start > 0
                    && v.ident(start - 1)
                    && !matches!(
                        v.t(start - 1),
                        "return" | "in" | "if" | "while" | "match" | "else"
                    )
                {
                    continue;
                }
                if start > 0 && matches!(v.t(start - 1), ")" | "]" | "?" | "?.") {
                    continue;
                }
                break;
            }
            "?" | "?." => start = p,
            _ if v.ident(p) || matches!(v.kind(p), Kind::Str | Kind::Number | Kind::Char) => {
                start = p;
                if start > 0 && matches!(v.t(start - 1), "." | "?." | "::") {
                    start -= 1;
                    continue;
                }
                break;
            }
            _ => break,
        }
    }
    let mut e = Engine::new(doc, o.toks[start].start);
    e.run();
    e.cursor = usize::MAX;
    let t = e.chain(start, dot)?;
    Some(if v.is(dot, "?.") {
        arg(&t, 0)
    } else {
        e.alias(t)
    })
}

/// The declaration of a class, struct or enum member named at `byte`.
pub fn member_declaration_at(doc: &Document, byte: usize) -> Option<String> {
    let o = outline_of(doc);
    let i = token_at(o, byte)?;
    let at = o.toks[i].start;
    for t in o.types.values() {
        if let Some(m) = t.methods.iter().find(|m| m.name_tok == i) {
            if let Some(Hover {
                contents: HoverContents::Markup(c),
                ..
            }) = class_hover(doc, &t.name, &m.name)
            {
                return Some(c.value);
            }
            return member_markdown(
                doc,
                &Member::Method {
                    owner: t.name.clone(),
                    signature: m.header.clone(),
                    comment: library_info::declaration_comment(doc.source(), m.start),
                },
                &m.name,
            );
        }
        if let Some(f) = t
            .fields
            .iter()
            .find(|f| f.at == at && o.view(doc.source()).is(i, &f.name))
        {
            return member_markdown(
                doc,
                &Member::Field {
                    owner: t.name.clone(),
                    name: f.name.clone(),
                    ty: f.ty.clone(),
                    comment: library_info::declaration_comment(doc.source(), f.at),
                },
                &f.name,
            );
        }
        if let Some(var) = t.variants.iter().find(|x| x.at == at) {
            return Some(format!(
                "```mikasa\n{}::{}\n```\n\nVariant of `{}`.",
                t.name, var.text, t.name
            ));
        }
    }
    // A field named in a struct literal.
    let v = o.view(doc.source());
    if v.ident(i) && v.is(i + 1, ":") && i > 0 && matches!(v.t(i - 1), "{" | ",") {
        let mut k = i;
        let open = loop {
            k = k.checked_sub(1)?;
            match v.t(k) {
                "{" => break k,
                ")" | "]" | "}" => k = v.open(k)?,
                ";" | "(" | "[" => return None,
                _ => {}
            }
        };
        let name = v.t(open.checked_sub(1)?);
        if !name.starts_with(char::is_uppercase) {
            return None;
        }
        let e = if name == "Self" {
            analyze(doc, byte)
        } else {
            Engine::new(doc, usize::MAX)
        };
        let owner = e.alias(name.to_owned());
        let (ty, comment) = e
            .with_type(&owner, |_, _| ())
            .and_then(|_| e.field_of(&owner, v.t(i)))?;
        return member_markdown(
            doc,
            &Member::Field {
                owner,
                name: v.t(i).to_owned(),
                ty,
                comment,
            },
            v.t(i),
        );
    }
    None
}

pub fn locals_of(e: &Engine) -> Vec<locals::Local> {
    let mut out: Vec<locals::Local> = Vec::new();
    for b in &e.scope {
        out.retain(|l| l.name != b.name);
        out.push(locals::Local {
            name: b.name.clone(),
            ty: b.ty.clone(),
            span: Span::new(b.at as u32, (b.at + b.name.len()) as u32),
            kind: b.kind,
        });
    }
    out
}

pub fn member_markdown(doc: &Document, member: &Member, word: &str) -> Option<String> {
    Some(match member {
        Member::Builtin {
            signature,
            doc: note,
            receiver,
        } => format!("```mikasa\n{signature}\n```\n\n{note}\n\nOn `{receiver}`."),
        Member::Method {
            owner,
            signature,
            comment,
            ..
        } => {
            let mut s = with_comment(signature, comment.clone());
            s.push_str(&format!("\n\nMethod on `{owner}`."));
            s
        }
        Member::Field {
            owner,
            name,
            ty,
            comment,
        } => {
            let mut s = with_comment(&format!("{name}: {ty}"), comment.clone());
            s.push_str(&format!("\n\nField on `{owner}`."));
            s
        }
        Member::Managed { owner } => {
            let (module, class) = related_managed_class(doc, owner)?;
            managed_method_markdown(
                module,
                canonical_managed_type(module, class, owner),
                class.methods.get(word)?,
            )
        }
        Member::Path { markdown } => markdown.clone(),
    })
}

/// Declaration under the cursor that the older outline may not know.
pub fn declaration_markdown_at(doc: &Document, byte: usize, word: &str) -> Option<String> {
    if word == "Self" {
        let e = analyze(doc, byte);
        let owner = e.owner.clone().or_else(|| {
            let o = outline_of(doc);
            let i = token_at(o, byte)?;
            o.bodies
                .iter()
                .filter(|(a, _, own, _)| own.is_some() && *a > i)
                .min_by_key(|(a, ..)| *a)
                .and_then(|b| b.2.clone())
        })?;
        return declaration_in(doc, &owner);
    }
    if let Some(m) = declaration_in(doc, word) {
        return Some(m);
    }
    let (export, m) = imported_module(doc, word)?;
    declaration_in(&m, &export)
}

pub fn is_access(doc: &Document, byte: usize) -> bool {
    let o = outline_of(doc);
    let v = o.view(doc.source());
    token_at(o, byte)
        .is_some_and(|i| i > 0 && v.ident(i) && matches!(v.t(i - 1), "." | "?." | "::"))
}

pub fn completions(doc: &Document, ty: &str) -> Option<Vec<CompletionItem>> {
    let e = Engine::new(doc, usize::MAX);
    let h = head(ty);
    if let Some((module, class)) = related_managed_class(doc, &h) {
        let export = canonical_managed_type(module, class, &h);
        return Some(
            class
                .methods
                .values()
                .filter(|m| !m.is_static)
                .map(|m| managed_method_completion(module, export, m))
                .collect(),
        );
    }
    if let Some(items) = e.with_type(ty_owner(&h, ty).as_str(), |d, t| {
        let map = e.type_map(ty);
        let mut items: Vec<CompletionItem> = t
            .fields
            .iter()
            .map(|f| CompletionItem {
                label: f.name.clone(),
                kind: Some(CompletionItemKind::FIELD),
                detail: Some(substitute(&f.ty, &map)),
                ..Default::default()
            })
            .collect();
        for m in t.methods.iter().filter(|m| !m.is_static) {
            let sig = func_signature(m, &map);
            let params: Vec<String> = m
                .params
                .iter()
                .filter(|p| p.name != "self")
                .enumerate()
                .map(|(i, p)| format!("${{{}:{}}}", i + 1, p.name))
                .collect();
            let mut item = CompletionItem {
                label: m.name.clone(),
                kind: Some(CompletionItemKind::METHOD),
                detail: Some(sig.clone()),
                insert_text: Some(format!("{}({})", m.name, params.join(", "))),
                insert_text_format: Some(InsertTextFormat::SNIPPET),
                documentation: Some(Documentation::MarkupContent(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: func_markdown(d, m),
                })),
                ..Default::default()
            };
            if let Some(note) = mikasa_syntax::deprecated::member_note(d.source(), &t.name, &m.name)
            {
                mark_deprecated_completion(&mut item, &note);
            }
            items.push(item);
        }
        items
    }) {
        if !items.is_empty() {
            return Some(items);
        }
    }
    let ty_inner;
    let ty = if matches!(h.as_str(), "Box" | "Rc" | "Arc") {
        ty_inner = arg(ty, 0);
        ty_inner.as_str()
    } else {
        ty
    };
    let h = head(ty);
    let table = e.table(ty)?;
    let mut e = e;
    let mut items = Vec::new();
    let native = e.native_table(ty);
    for m in native.iter().chain(
        table
            .iter()
            .filter(|m| !native.iter().any(|n| n.name == m.name)),
    ) {
        let (_, sig) = e.apply_builtin(ty, m, 0, 0, &[]);
        let params: Vec<String> = split_top(m.params)
            .iter()
            .enumerate()
            .map(|(i, p)| format!("${{{}:{}}}", i + 1, p.split(':').next().unwrap_or(p).trim()))
            .collect();
        items.push(CompletionItem {
            label: m.name.into(),
            kind: Some(CompletionItemKind::METHOD),
            detail: Some(sig.clone()),
            insert_text: Some(format!("{}({})", m.name, params.join(", "))),
            insert_text_format: Some(InsertTextFormat::SNIPPET),
            documentation: Some(Documentation::MarkupContent(MarkupContent {
                kind: MarkupKind::Markdown,
                value: format!("```mikasa\n{sig}\n```\n\n{}", m.doc),
            })),
            ..Default::default()
        });
    }
    for m in std_methods(ty) {
        if !items.iter().any(|i| i.label == m.label) {
            items.push(std_method_to_completion(m, Some(&h)));
        }
    }
    Some(items)
}

fn ty_owner(h: &str, ty: &str) -> String {
    if matches!(h, "Box" | "Rc" | "Arc") {
        head(&arg(ty, 0))
    } else {
        h.to_owned()
    }
}

pub fn module_completions(doc: &Document, byte: usize) -> Option<Vec<CompletionItem>> {
    let before = doc
        .source()
        .get(..byte)?
        .trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');
    let owner = before.strip_suffix('.')?;
    let start = owner
        .trim_end_matches(|c: char| c.is_alphanumeric() || c == '_')
        .len();
    let name = &owner[start..];
    let ahead = &owner[..start];
    if !name.starts_with(char::is_lowercase)
        || ahead.ends_with("::")
        || ahead.ends_with('.')
        || ahead.ends_with('@')
    {
        return None;
    }
    if library_named(doc, name).is_none() && module_named(doc, name).is_none() {
        return None;
    }
    use mikasa_syntax::module_access::{accesses, module_names, Word};
    let o = outline_of(doc);
    let dot = o.toks.iter().position(|t| t.start == owner.len())?;
    let mut words: Vec<Word> = o
        .toks
        .iter()
        .map(|t| Word {
            text: &doc.source()[t.start..t.end],
            newline: t.newline,
            literal: matches!(
                t.kind,
                crate::outline::Kind::Str
                    | crate::outline::Kind::Char
                    | crate::outline::Kind::Number
            ),
        })
        .collect();
    let names = module_names(&words);
    // A dot still waiting for its member.
    let placeholder = Word {
        text: "member",
        newline: false,
        literal: false,
    };
    if words.get(dot + 1).is_some_and(|w| !w.newline) {
        words[dot + 1] = placeholder;
    } else {
        words.insert(dot + 1, placeholder);
    }
    if !accesses(&words, &names).iter().any(|a| a.separator == dot) {
        return None;
    }
    static_completions(doc, name)
}

/// The signature and parameters of the call named `word` ending at `end`.
pub fn call_signature(doc: &Document, end: usize, word: &str) -> Option<(String, Vec<String>)> {
    let at = end.checked_sub(word.len())?;
    let e = analyze(doc, at);
    let markdown = member_markdown(doc, e.member.as_ref()?, word)?;
    let line = markdown
        .lines()
        .find(|l| l.contains(&format!("{word}(")))?
        .trim()
        .to_owned();
    let open = line.find(&format!("{word}("))? + word.len();
    let close = line.rfind(')').filter(|&c| c > open)?;
    let params = split_top(&line[open + 1..close])
        .into_iter()
        .filter(|p| {
            !p.is_empty() && !matches!(p.as_str(), "self" | "&self" | "&mut self" | "mut self")
        })
        .collect();
    Some((line, params))
}

pub fn static_completions(doc: &Document, ty: &str) -> Option<Vec<CompletionItem>> {
    if let Some(module) = library_named(doc, ty) {
        let lib = builtin_catalog::get(module)?;
        let items: Vec<CompletionItem> = lib
            .symbols
            .values()
            .filter(|s| !s.name.starts_with('_'))
            .map(|s| CompletionItem {
                label: s.name.clone(),
                kind: Some(if s.params.is_some() {
                    CompletionItemKind::FUNCTION
                } else {
                    CompletionItemKind::STRUCT
                }),
                detail: Some(s.signature.clone()),
                documentation: Some(Documentation::MarkupContent(MarkupContent {
                    kind: MarkupKind::Markdown,
                    value: symbol_markdown(module, s),
                })),
                ..Default::default()
            })
            .collect();
        return (!items.is_empty()).then_some(items);
    }
    if ty.starts_with(char::is_lowercase) {
        let m = module_named(doc, ty)?;
        let o = outline_of(&m);
        let mut items: Vec<CompletionItem> = o
            .funcs
            .values()
            .map(|f| CompletionItem {
                label: f.name.clone(),
                kind: Some(CompletionItemKind::FUNCTION),
                detail: Some(f.header.clone()),
                ..Default::default()
            })
            .collect();
        items.extend(
            o.types
                .values()
                .filter(|t| t.declared)
                .map(|t| CompletionItem {
                    label: t.name.clone(),
                    kind: Some(CompletionItemKind::STRUCT),
                    detail: Some(format!("{} {}", t.kind, t.name)),
                    ..Default::default()
                }),
        );
        items.extend(o.globals.iter().map(|(n, g)| CompletionItem {
            label: n.clone(),
            kind: Some(CompletionItemKind::CONSTANT),
            detail: Some(g.text.clone()),
            ..Default::default()
        }));
        items.sort_by(|a, b| a.label.cmp(&b.label));
        return (!items.is_empty()).then_some(items);
    }
    let e = Engine::new(doc, usize::MAX);
    let items = e.with_type(ty, |_, t| {
        let mut items: Vec<CompletionItem> = t
            .variants
            .iter()
            .map(|x| CompletionItem {
                label: x.name.clone(),
                kind: Some(CompletionItemKind::ENUM_MEMBER),
                detail: Some(format!("{}::{}", t.name, x.text)),
                ..Default::default()
            })
            .collect();
        for m in t.methods.iter().filter(|m| m.is_static) {
            items.push(CompletionItem {
                label: m.name.clone(),
                kind: Some(CompletionItemKind::FUNCTION),
                detail: Some(m.header.clone()),
                ..Default::default()
            });
        }
        items
    })?;
    (!items.is_empty()).then_some(items)
}

pub fn definition_at(doc: &Document, uri: &Url, byte: usize, word: &str) -> Option<Location> {
    let e = analyze(doc, byte);
    let owner = match e.member? {
        Member::Method { owner, .. } | Member::Field { owner, .. } => owner,
        Member::Managed { owner } => {
            let (module, class) = related_managed_class(doc, &owner)?;
            return library_location(
                module,
                canonical_managed_type(module, class, &owner),
                Some(word),
            );
        }
        Member::Path { .. } => {
            let v = e.v;
            let i = token_at(e.o, byte)?;
            let prev = v.t(i.checked_sub(2)?);
            if let Some(module) = library_named(doc, prev) {
                return library_location(module, word, None);
            }
            let m = module_named(doc, prev)?;
            let o = outline_of(&m);
            let at = o
                .funcs
                .get(word)
                .map(|f| v_start(o, f.name_tok))
                .or_else(|| o.types.get(word).map(|t| t.at))?;
            return Some(Location {
                uri: document_uri(&m)?,
                range: m.span_to_range(Span::new(at as u32, (at + word.len()) as u32)),
            });
        }
        Member::Builtin { .. } => return None,
    };
    let (export, home) = type_home(doc, &owner)?;
    let home_doc = home.as_deref().unwrap_or(doc);
    let o = outline_of(home_doc);
    let t = o.types.get(&export)?;
    let at = t
        .methods
        .iter()
        .find(|m| m.name == word)
        .map(|m| v_start(o, m.name_tok))
        .or_else(|| t.fields.iter().find(|f| f.name == word).map(|f| f.at))?;
    let target = if home.is_some() {
        document_uri(home_doc)?
    } else {
        uri.clone()
    };
    Some(Location {
        uri: target,
        range: home_doc.span_to_range(Span::new(at as u32, (at + word.len()) as u32)),
    })
}

fn v_start(o: &Outline, i: usize) -> usize {
    o.toks[i].start
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hover(src: &str, needle: &str) -> String {
        let doc = Document::new(src.to_owned(), 1);
        let at = src.find(needle).unwrap();
        let e = analyze(&doc, at);
        let word: String = needle
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if let Some(m) = &e.member {
            return member_markdown(&doc, m, &word).unwrap();
        }
        e.lookup(&word)
            .and_then(|b| b.ty.clone())
            .unwrap_or_default()
    }

    #[test]
    fn follows_chains_and_closures() {
        let src = "struct User {\n    name: String,\n    id: usize,\n}\nimpl User {\n    func User me(&self) { return self.clone() }\n}\nfunc void main(users: Vec<User>) {\n    names = users.iter().filter(|u| u.name.len() > 0).map(|u| u.name.clone()).collect()\n    first = users[0].me().name\n}\n";
        assert_eq!(hover(src, "u| u.name.len"), "&&User");
        assert_eq!(hover(src, "names"), "Vec<String>");
        assert_eq!(hover(src, "first"), "String");
        assert!(hover(src, "me().name").contains("Method on `User`"));
        assert!(hover(src, "filter").contains("fn(&&User) -> bool"));
    }

    #[test]
    fn follows_library_aliases() {
        let src = "import js from @json\nimport fs from @fs\nfunc void main() {\n    data = js.parse(fs.read(\"a.json\"))\n    text = fs.read(\"b\")\n    out = js.stringify(data)\n}\n";
        assert_eq!(hover(src, "data"), "json");
        assert_eq!(hover(src, "text"), "String");
        assert_eq!(hover(src, "out"), "String");
        assert!(hover(src, "parse").contains("parse"));
        let doc = Document::new(src.to_owned(), 1);
        let items = static_completions(&doc, "js").unwrap();
        assert!(items.iter().any(|i| i.label == "parse"));
        let named =
            "import { parse } from @json\nfunc void main() {\n    data = parse(\"[]\")\n}\n";
        assert_eq!(hover(named, "data"), "json");
    }

    #[test]
    fn follows_library_values() {
        let src = "import fs from @fs\nimport js from @json\nfunc Vec<string> tidy(entries: Vec<string>) {\n    return entries\n}\nfunc Vec<string> list() {\n    data = js.parse(fs.read(\"a.json\"))\n    count = js.len_at(data, \"\")\n    words = js.is_array(data) ? tidy([js.at_str(data, \"0\")]) : []\n    total = [1, 2].map(|sound| sound as float).sum()\n    return words\n}\n";
        assert_eq!(hover(src, "data"), "json");
        assert_eq!(hover(src, "words"), "Vec<string>");
        assert_eq!(hover(src, "total"), "float");
        assert!(hover(src, "count").contains("i64") || hover(src, "count") == "int");
        assert!(hover(src, "parse").contains("parse"));
    }

    #[test]
    fn hints_closure_parameters() {
        let src = "func void main(xs: Vec<int>) {\n    ys = xs.map(|x| x + 1)\n}\n";
        let doc = Document::new(src.to_owned(), 1);
        let hints = type_hints(&doc, 0, src.len());
        assert!(
            hints
                .iter()
                .any(|(at, t)| *at == src.find("|x|").unwrap() + 2 && t == "int"),
            "{hints:?}"
        );
        assert!(hints.iter().any(|(_, t)| t == "Vec<int>"), "{hints:?}");
    }

    #[test]
    fn follows_annotations_local_closures_and_continued_lines() {
        let src = "import { Window } from @uikit\nimport js from @json\nfunc bool main(b: Window) {\n    exact: Vec<string> = [\"a\"]\n    found = exact.first()\n    pick = b.set_named_i32(\"x\", 1)\n    size = |letter| letter.len()\n    data = js.parse(\"{}\")\n    return pick == size(\"a\")\n        || pick == \"b\".byte_len()\n}\n";
        assert!(hover(src, "found").starts_with("Option<"));
        assert_eq!(hover(src, "pick"), "int");
        assert_eq!(hover(src, "letter|"), "String");
        assert!(hover(src, "byte_len()\n}").contains("byte_len"));
        let doc = Document::new(src.to_owned(), 1);
        let end = src.find("parse(").unwrap() + 5;
        let (label, params) = call_signature(&doc, end, "parse").unwrap();
        assert!(label.contains("parse"), "{label}");
        assert_eq!(params.len(), 1);
    }
}
