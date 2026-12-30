#![forbid(unsafe_code)]
use lson::Value as V;
use quick_xml::{
    events::{BytesStart, Event},
    Reader,
};
use std::collections::HashMap;
use std::sync::Arc;

const BAD: i64 = -1;
const MISSING: i64 = -2;
const PARSE: i64 = -3;
const CAP: i64 = -6;
const HANDLE: i64 = -7;
const LIMIT: i64 = -9;
const ENCODING: i64 = -10;
const TYPE: i64 = -11;
// Documents have no size, node or handle quota. Nesting stays bounded only
// because parsing, cloning and dropping a tree recurse on the native stack.
const MAX_DEPTH: usize = 128;
const KSON_DEPTH: usize = 48;
type R<T> = Result<T, i64>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Json = 1,
    Toml = 2,
    Kson = 3,
    Xml = 4,
}
impl Format {
    fn from(n: i64) -> R<Self> {
        match n {
            1 => Ok(Self::Json),
            2 => Ok(Self::Toml),
            3 => Ok(Self::Kson),
            4 => Ok(Self::Xml),
            _ => Err(BAD),
        }
    }
}
/// A handle into a shared, immutable tree. Snapshots keep the tree and the
/// child indexes that lead to their node; edits replace the tree.
#[derive(Clone)]
struct Doc {
    format: Format,
    tree: Arc<V>,
    path: Vec<usize>,
    root: bool,
}
fn child(v: &V, i: usize) -> R<&V> {
    match v {
        V::Array(a) => a.get(i).ok_or(MISSING),
        V::Object(a) => a.get(i).map(|(_, c)| c).ok_or(MISSING),
        V::Tagged { payload, .. } if i == 0 => Ok(payload),
        _ => Err(TYPE),
    }
}
impl Doc {
    fn value(&self) -> &V {
        self.path
            .iter()
            .fold(&*self.tree, |v, &i| child(v, i).expect("snapshot path"))
    }
    fn snapshot(&self, path: Vec<usize>) -> Doc {
        Doc {
            format: self.format,
            tree: self.tree.clone(),
            path,
            root: false,
        }
    }
}
#[derive(Default)]
pub(crate) struct FormatsState {
    next: i64,
    docs: HashMap<i64, Doc>,
}

fn range(bank: &[u8], o: i64, l: i64) -> R<std::ops::Range<usize>> {
    let o = usize::try_from(o).map_err(|_| BAD)?;
    let l = usize::try_from(l).map_err(|_| BAD)?;
    let e = o.checked_add(l).filter(|e| *e <= bank.len()).ok_or(BAD)?;
    Ok(o..e)
}
fn text(bank: &[u8], o: i64, l: i64) -> R<&str> {
    std::str::from_utf8(&bank[range(bank, o, l)?]).map_err(|_| ENCODING)
}
fn output(bank: &mut [u8], o: i64, l: i64, bytes: &[u8]) -> R<i64> {
    let r = range(bank, o, l)?;
    if bytes.len() > r.len() {
        return Err(CAP);
    }
    bank[r.start..r.start + bytes.len()].copy_from_slice(bytes);
    Ok(bytes.len() as i64)
}

fn check_depth(v: &V, depth: usize) -> R<()> {
    if depth > MAX_DEPTH {
        return Err(LIMIT);
    }
    match v {
        V::Array(a) => {
            for c in a {
                check_depth(c, depth + 1)?;
            }
        }
        V::Object(a) => {
            for (_, c) in a {
                check_depth(c, depth + 1)?;
            }
        }
        V::Tagged { payload, .. } => check_depth(payload, depth + 1)?,
        _ => {}
    }
    Ok(())
}
fn json_integer_guard(src: &str) -> R<()> {
    let bytes = src.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i = i.saturating_add(2);
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
        } else if bytes[i] == b'-' || bytes[i].is_ascii_digit() {
            let start = i;
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_digit()
                    || matches!(bytes[i], b'.' | b'e' | b'E' | b'+' | b'-'))
            {
                i += 1;
            }
            let token = &src[start..i];
            if !token.contains(['.', 'e', 'E']) && token.parse::<i64>().is_err() {
                return Err(LIMIT);
            }
        } else {
            i += 1;
        }
    }
    Ok(())
}
fn json_in(v: serde_json::Value) -> R<V> {
    use serde_json::Value as J;
    Ok(match v {
        J::Null => V::Null,
        J::Bool(b) => V::Bool(b),
        J::String(s) => V::Str(s),
        J::Number(n) => {
            if let Some(i) = n.as_i64() {
                V::Int(i)
            } else if n.is_u64() {
                return Err(LIMIT);
            } else {
                V::Float(n.as_f64().ok_or(PARSE)?)
            }
        }
        J::Array(a) => V::Array(a.into_iter().map(json_in).collect::<R<_>>()?),
        J::Object(a) => V::Object(
            a.into_iter()
                .map(|(k, v)| Ok((k, json_in(v)?)))
                .collect::<R<_>>()?,
        ),
    })
}
fn json_out(v: &V) -> R<serde_json::Value> {
    use serde_json::Value as J;
    Ok(match v {
        V::Null => J::Null,
        V::Bool(b) => J::Bool(*b),
        V::Str(s) => J::String(s.clone()),
        V::Int(i) => J::Number((*i).into()),
        V::Float(f) => J::Number(serde_json::Number::from_f64(*f).ok_or(TYPE)?),
        V::Object(a) => J::Object(
            a.iter()
                .map(|(k, v)| Ok((k.clone(), json_out(v)?)))
                .collect::<R<_>>()?,
        ),
        V::Array(a) => J::Array(a.iter().map(json_out).collect::<R<_>>()?),
        _ => return Err(TYPE),
    })
}
fn toml_in(v: toml::Value) -> V {
    use toml::Value as T;
    match v {
        T::String(s) => V::Str(s),
        T::Integer(i) => V::Int(i),
        T::Float(f) => V::Float(f),
        T::Boolean(b) => V::Bool(b),
        T::Datetime(d) => V::DateTime(d.to_string()),
        T::Array(a) => V::Array(a.into_iter().map(toml_in).collect()),
        T::Table(a) => V::Object(a.into_iter().map(|(k, v)| (k, toml_in(v))).collect()),
    }
}
fn toml_out(v: &V) -> R<toml::Value> {
    use toml::Value as T;
    Ok(match v {
        V::Str(s) => T::String(s.clone()),
        V::Int(i) => T::Integer(*i),
        V::Float(f) => T::Float(*f),
        V::Bool(b) => T::Boolean(*b),
        V::Date(s) | V::DateTime(s) => T::Datetime(s.parse().map_err(|_| TYPE)?),
        V::Array(a) => T::Array(a.iter().map(toml_out).collect::<R<_>>()?),
        V::Object(a) => T::Table(
            a.iter()
                .map(|(k, v)| Ok((k.clone(), toml_out(v)?)))
                .collect::<R<_>>()?,
        ),
        _ => return Err(TYPE),
    })
}

// Conservative preflight before the upstream KSON recursive parser. No
// directives or reference expansion, and no unbounded indentation nesting.
fn kson_guard(src: &str) -> R<()> {
    let clean = lson::kson::strip_comments(src);
    let mut sections = 0;
    // Reject directives and anchors before the upstream parser can expand
    // them, even for malformed/unbalanced multiline strings.
    for line in clean.lines() {
        let line = line.trim_start();
        if line.starts_with(['@', '&']) {
            return Err(PARSE);
        }
        if line.starts_with('$') {
            sections += 1;
            if sections > KSON_DEPTH {
                return Err(LIMIT);
            }
        }
    }
    let bytes = clean.as_bytes();
    let mut i = 0;
    let mut mode = 0; // unquoted, ordinary string, triple string
    let mut depth = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if mode == 3 {
            if bytes[i..].starts_with(b"\"\"\"") {
                mode = 0;
                i += 3;
            } else {
                i += 1;
            }
            continue;
        }
        if mode == 1 {
            if b == b'\\' {
                i = i.saturating_add(2);
            } else {
                if b == b'"' {
                    mode = 0;
                }
                i += 1;
            }
            continue;
        }
        if bytes[i..].starts_with(b"\"\"\"") {
            mode = 3;
            i += 3;
            continue;
        }
        match b {
            b'"' => mode = 1,
            b'@' | b'&' | b'*' => return Err(PARSE),
            b'[' | b'{' | b'(' => {
                depth += 1;
                if depth > KSON_DEPTH {
                    return Err(LIMIT);
                }
            }
            b']' | b'}' | b')' => depth = depth.saturating_sub(1),
            _ => {}
        }
        i += 1;
    }
    if mode != 0 {
        return Err(PARSE);
    }
    Ok(())
}
fn kson_names(v: &V) -> R<()> {
    match v {
        V::Object(fields) => {
            for (k, v) in fields {
                if k.is_empty()
                    || !k
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                {
                    return Err(TYPE);
                }
                kson_names(v)?;
            }
        }
        V::Array(a) => {
            for v in a {
                kson_names(v)?
            }
        }
        V::Tagged { tag, payload } => {
            if tag.is_empty() || !tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                return Err(TYPE);
            }
            kson_names(payload)?;
        }
        V::Float(f) if !f.is_finite() => return Err(TYPE),
        V::Ref(_) => return Err(TYPE),
        _ => {}
    }
    Ok(())
}

fn xml_name(s: &str) -> bool {
    // Explicit ASCII QName profile. Lexical prefixes are preserved; there
    // is no namespace schema or external resolution.
    let mut parts = s.split(':');
    let valid = |p: &str| {
        let mut b = p.bytes();
        b.next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == b'_')
            && b.all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
    };
    parts.next().is_some_and(valid) && parts.next().is_none_or(valid) && parts.next().is_none()
}
fn xml_chars(s: &str) -> bool {
    s.chars()
        .all(|c| matches!(c as u32,9|10|13|0x20..=0xD7FF|0xE000..=0xFFFD|0x10000..=0x10FFFF))
}
fn xml_start(e: &BytesStart<'_>, reader: &Reader<&[u8]>) -> R<V> {
    let name = std::str::from_utf8(e.name().as_ref())
        .map_err(|_| ENCODING)?
        .to_owned();
    if !xml_name(&name) {
        return Err(PARSE);
    }
    let mut attrs = Vec::new();
    for a in e.attributes() {
        let a = a.map_err(|_| PARSE)?;
        if a.value.contains(&b'<') {
            return Err(PARSE);
        }
        let k = std::str::from_utf8(a.key.as_ref())
            .map_err(|_| ENCODING)?
            .to_owned();
        let val = a
            .decoded_and_normalized_value(quick_xml::XmlVersion::Implicit1_0, reader.decoder())
            .map_err(|_| PARSE)?
            .into_owned();
        if !xml_name(&k) || !xml_chars(&val) {
            return Err(PARSE);
        }
        attrs.push((k, V::Str(val)));
    }
    Ok(V::Object(vec![
        ("name".into(), V::Str(name)),
        ("attributes".into(), V::Object(attrs)),
        ("children".into(), V::Array(Vec::new())),
    ]))
}
fn xml_child(parent: &mut V, child: V) -> R<()> {
    match parent.get_mut("children") {
        Some(V::Array(children)) => {
            if let V::Str(s) = child {
                if let Some(V::Str(prev)) = children.last_mut() {
                    prev.push_str(&s)
                } else {
                    children.push(V::Str(s))
                }
            } else {
                children.push(child)
            }
            Ok(())
        }
        _ => Err(PARSE),
    }
}
fn xml_attach(stack: &mut [V], root: &mut Option<V>, child: V) -> R<()> {
    if let Some(parent) = stack.last_mut() {
        xml_child(parent, child)
    } else if root.is_none() {
        *root = Some(child);
        Ok(())
    } else {
        Err(PARSE)
    }
}
fn xml_text(stack: &mut [V], s: &str) -> R<()> {
    if !xml_chars(s) {
        return Err(PARSE);
    }
    if let Some(parent) = stack.last_mut() {
        xml_child(parent, V::Str(s.to_owned()))
    } else if s.chars().all(|c| matches!(c, ' ' | '\t' | '\r' | '\n')) {
        Ok(())
    } else {
        Err(PARSE)
    }
}
fn xml_in(src: &str) -> R<V> {
    let mut r = Reader::from_str(src);
    r.config_mut().check_comments = true;
    let mut stack = Vec::new();
    let mut root = None;
    let mut count = 0;
    let mut seen_decl = false;
    loop {
        count += 1;
        match r.read_event().map_err(|_| PARSE)? {
            Event::Start(e) => {
                if stack.len() >= MAX_DEPTH / 3 {
                    return Err(LIMIT);
                }
                stack.push(xml_start(&e, &r)?);
            }
            Event::Empty(e) => {
                let c = xml_start(&e, &r)?;
                xml_attach(&mut stack, &mut root, c)?;
            }
            Event::End(_) => {
                let c = stack.pop().ok_or(PARSE)?;
                xml_attach(&mut stack, &mut root, c)?;
            }
            Event::Text(e) => {
                let s = e.decode().map_err(|_| ENCODING)?;
                xml_text(&mut stack, &s)?;
            }
            Event::CData(e) => {
                let s = e.decode().map_err(|_| ENCODING)?;
                xml_text(&mut stack, &s)?;
            }
            Event::GeneralRef(e) => {
                let raw = e.decode().map_err(|_| ENCODING)?;
                let encoded = format!("&{raw};");
                let s = quick_xml::escape::unescape(&encoded).map_err(|_| PARSE)?;
                xml_text(&mut stack, &s)?;
            }
            Event::Decl(e) => {
                if seen_decl || count != 1 || e.version().map_err(|_| PARSE)?.as_ref() != b"1.0" {
                    return Err(PARSE);
                }
                if let Some(enc) = e.encoding() {
                    if !enc
                        .map_err(|_| PARSE)?
                        .as_ref()
                        .eq_ignore_ascii_case(b"utf-8")
                    {
                        return Err(PARSE);
                    }
                }
                seen_decl = true;
            }
            Event::Comment(_) => {}
            Event::DocType(_) | Event::PI(_) => return Err(PARSE),
            Event::Eof => break,
        }
    }
    if !stack.is_empty() {
        return Err(PARSE);
    }
    root.ok_or(PARSE)
}
fn xml_out(v: &V, out: &mut String) -> R<()> {
    let fields = v.as_object().ok_or(TYPE)?;
    if fields.len() != 3 {
        return Err(TYPE);
    }
    let Some(V::Str(name)) = v.get("name") else {
        return Err(TYPE);
    };
    let Some(V::Object(attrs)) = v.get("attributes") else {
        return Err(TYPE);
    };
    let Some(V::Array(children)) = v.get("children") else {
        return Err(TYPE);
    };
    if !xml_name(name) {
        return Err(TYPE);
    }
    out.push('<');
    out.push_str(name);
    for (k, v) in attrs {
        let V::Str(s) = v else { return Err(TYPE) };
        if !xml_name(k) || !xml_chars(s) {
            return Err(TYPE);
        }
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        out.push_str(
            &quick_xml::escape::escape(s)
                .replace('\t', "&#9;")
                .replace('\r', "&#13;")
                .replace('\n', "&#10;"),
        );
        out.push('"');
    }
    if children.is_empty() {
        out.push_str("/>");
        return Ok(());
    }
    out.push('>');
    for child in children {
        if let V::Str(s) = child {
            if !xml_chars(s) {
                return Err(TYPE);
            }
            out.push_str(
                &quick_xml::escape::escape(s)
                    .replace('\t', "&#9;")
                    .replace('\r', "&#13;")
                    .replace('\n', "&#10;"),
            );
        } else {
            xml_out(child, out)?
        }
    }
    out.push_str("</");
    out.push_str(name);
    out.push('>');
    Ok(())
}

fn parse(format: Format, src: &str) -> R<V> {
    let value = match format {
        Format::Json => {
            let parsed = serde_json::from_str(src).map_err(|_| PARSE)?;
            json_integer_guard(src)?;
            json_in(parsed)?
        }
        Format::Toml => toml_in(toml::from_str(src).map_err(|_| PARSE)?),
        Format::Kson => {
            kson_guard(src)?;
            let d = lson::parse_str(src).map_err(|_| PARSE)?;
            if !d.imports.is_empty() || !d.env_decls.is_empty() || !d.anchors.is_empty() {
                return Err(PARSE);
            }
            d.root
        }
        Format::Xml => xml_in(src)?,
    };
    check_depth(&value, 0)?;
    if format == Format::Kson {
        kson_names(&value)?
    }
    Ok(value)
}
fn serialize(format: Format, v: &V) -> R<String> {
    let s = match format {
        Format::Json => serde_json::to_string(&json_out(v)?).map_err(|_| TYPE)?,
        Format::Toml => toml::to_string(&toml_out(v)?).map_err(|_| TYPE)?,
        Format::Kson => {
            if !matches!(v, V::Object(_)) {
                return Err(TYPE);
            }
            kson_names(v)?;
            lson::canonical(v)
        }
        Format::Xml => {
            let mut s = String::new();
            xml_out(v, &mut s)?;
            s
        }
    };
    Ok(s)
}

fn segments(path: &str) -> R<Vec<String>> {
    if path.is_empty() {
        return Ok(Vec::new());
    }
    let path = path.strip_prefix('/').ok_or(BAD)?;
    let mut parts = Vec::new();
    for part in path.split('/') {
        if parts.len() >= MAX_DEPTH {
            return Err(LIMIT);
        }
        let mut s = String::new();
        let mut chars = part.chars();
        while let Some(c) = chars.next() {
            if c == '~' {
                match chars.next() {
                    Some('0') => s.push('~'),
                    Some('1') => s.push('/'),
                    _ => return Err(BAD),
                }
            } else {
                s.push(c)
            }
        }
        parts.push(s);
    }
    Ok(parts)
}
fn index(s: &str) -> R<usize> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) || (s.len() > 1 && s.starts_with('0'))
    {
        return Err(BAD);
    }
    s.parse().map_err(|_| BAD)
}
fn get<'a>(mut v: &'a V, parts: &[String]) -> R<&'a V> {
    for s in parts {
        v = match v {
            V::Object(a) => &a.iter().find(|(k, _)| k == s).ok_or(MISSING)?.1,
            V::Array(a) => a.get(index(s)?).ok_or(MISSING)?,
            V::Tagged { payload, .. } if s == "payload" => payload,
            _ => return Err(TYPE),
        };
    }
    Ok(v)
}
/// Appends the child indexes that lead from `v` to the node at `parts`.
fn locate(mut v: &V, parts: &[String], path: &mut Vec<usize>) -> R<()> {
    for s in parts {
        let i = match v {
            V::Object(a) => a.iter().position(|(k, _)| k == s).ok_or(MISSING)?,
            V::Array(_) => index(s)?,
            V::Tagged { .. } if s == "payload" => 0,
            _ => return Err(TYPE),
        };
        v = child(v, i)?;
        path.push(i);
    }
    Ok(())
}
fn get_mut<'a>(mut v: &'a mut V, parts: &[String]) -> R<&'a mut V> {
    for s in parts {
        v = match v {
            V::Object(a) => &mut a.iter_mut().find(|(k, _)| k == s).ok_or(MISSING)?.1,
            V::Array(a) => a.get_mut(index(s)?).ok_or(MISSING)?,
            V::Tagged { payload, .. } if s == "payload" => payload,
            _ => return Err(TYPE),
        };
    }
    Ok(v)
}
fn set(v: &mut V, parts: &[String], value: V) -> R<()> {
    let Some((tail, parent)) = parts.split_last() else {
        *v = value;
        return Ok(());
    };
    match get_mut(v, parent)? {
        V::Object(a) => {
            if let Some((_, item)) = a.iter_mut().find(|(k, _)| k == tail) {
                *item = value
            } else {
                a.push((tail.clone(), value))
            };
            Ok(())
        }
        V::Array(a) => {
            if tail == "-" {
                a.push(value)
            } else {
                *a.get_mut(index(tail)?).ok_or(MISSING)? = value
            };
            Ok(())
        }
        V::Tagged { payload, .. } if tail == "payload" => {
            **payload = value;
            Ok(())
        }
        _ => Err(TYPE),
    }
}
fn remove(v: &mut V, parts: &[String]) -> R<()> {
    let (tail, parent) = parts.split_last().ok_or(BAD)?;
    match get_mut(v, parent)? {
        V::Object(a) => {
            let i = a.iter().position(|(k, _)| k == tail).ok_or(MISSING)?;
            a.remove(i);
            Ok(())
        }
        V::Array(a) => {
            let i = index(tail)?;
            if i >= a.len() {
                return Err(MISSING);
            }
            a.remove(i);
            Ok(())
        }
        _ => Err(TYPE),
    }
}
fn kind(v: &V) -> i64 {
    match v {
        V::Null => 0,
        V::Bool(_) => 1,
        V::Int(_) => 2,
        V::Float(_) => 3,
        V::Str(_) => 4,
        V::Array(_) => 5,
        V::Object(_) => 6,
        V::Bytes(_) => 7,
        V::Date(_) => 8,
        V::DateTime(_) => 9,
        V::Tagged { .. } => 10,
        V::Ref(_) => 11,
    }
}
fn scalar(v: &V) -> R<Vec<u8>> {
    Ok(match v {
        V::Null => b"null".to_vec(),
        V::Bool(b) => b.to_string().into_bytes(),
        V::Int(i) => i.to_string().into_bytes(),
        V::Float(f) => f.to_string().into_bytes(),
        V::Str(s) | V::Date(s) | V::DateTime(s) | V::Ref(s) => s.as_bytes().to_vec(),
        V::Bytes(b) => b.clone(),
        V::Tagged { tag, .. } => tag.as_bytes().to_vec(),
        _ => return Err(TYPE),
    })
}
impl FormatsState {
    fn insert(&mut self, format: Format, value: V, root: bool) -> R<i64> {
        check_depth(&value, 0)?;
        self.keep(Doc {
            format,
            tree: Arc::new(value),
            path: Vec::new(),
            root,
        })
    }
    fn keep(&mut self, doc: Doc) -> R<i64> {
        self.next = self.next.checked_add(1).ok_or(LIMIT)?;
        self.docs.insert(self.next, doc);
        Ok(self.next)
    }
    fn doc(&self, h: i64) -> R<&Doc> {
        self.docs.get(&h).ok_or(HANDLE)
    }
    fn edit(&mut self, h: i64, edit: impl FnOnce(&mut V) -> R<()>) -> R<i64> {
        let old = self.doc(h)?;
        let mut value = old.value().clone();
        edit(&mut value)?;
        check_depth(&value, 0)?;
        if old.root {
            serialize(old.format, &value)?;
        }
        let doc = Doc {
            format: old.format,
            tree: Arc::new(value),
            path: Vec::new(),
            root: old.root,
        };
        self.docs.insert(h, doc);
        Ok(0)
    }
    pub(crate) fn invoke(
        &mut self,
        op: i64,
        args: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        if !(880..=895).contains(&op) {
            return Err(format!("unknown document operation {op}"));
        }
        Ok(self.dispatch(op, args, bank).unwrap_or_else(|e| e))
    }
    fn dispatch(&mut self, op: i64, [a, b, c, d]: [i64; 4], bank: &mut [u8]) -> R<i64> {
        match op {
            880 => {
                if d != 0 {
                    return Err(BAD);
                }
                let f = Format::from(a)?;
                let value = parse(f, text(bank, b, c)?)?;
                self.insert(f, value, true)
            }
            881 => {
                if d != 0 {
                    return Err(BAD);
                }
                let doc = self.doc(a)?;
                output(bank, b, c, serialize(doc.format, doc.value())?.as_bytes())
            }
            882 => {
                if [b, c, d] != [0; 3] {
                    return Err(BAD);
                }
                self.docs.remove(&a).ok_or(HANDLE)?;
                Ok(0)
            }
            883 => {
                if d != 0 {
                    return Err(BAD);
                }
                let doc = self.doc(a)?;
                let p = segments(text(bank, b, c)?)?;
                let mut path = doc.path.clone();
                locate(doc.value(), &p, &mut path)?;
                let snapshot = doc.snapshot(path);
                self.keep(snapshot)
            }
            884 => {
                if [b, c, d] != [0; 3] {
                    return Err(BAD);
                }
                Ok(kind(self.doc(a)?.value()))
            }
            885 => {
                if [b, c, d] != [0; 3] {
                    return Err(BAD);
                }
                Ok(match self.doc(a)?.value() {
                    V::Array(a) => a.len(),
                    V::Object(a) => a.len(),
                    V::Tagged { .. } => 1,
                    _ => return Err(TYPE),
                } as i64)
            }
            886 => {
                if c != 0 || d != 0 {
                    return Err(BAD);
                }
                let i = usize::try_from(b).map_err(|_| BAD)?;
                let doc = self.doc(a)?;
                child(doc.value(), i)?;
                let mut path = doc.path.clone();
                path.push(i);
                let snapshot = doc.snapshot(path);
                self.keep(snapshot)
            }
            887 => {
                let doc = self.doc(a)?;
                let i = usize::try_from(b).map_err(|_| BAD)?;
                let key = match doc.value() {
                    V::Object(a) => a.get(i).ok_or(MISSING)?.0.clone(),
                    V::Array(a) if i < a.len() => i.to_string(),
                    V::Array(_) => return Err(MISSING),
                    V::Tagged { .. } if i == 0 => "payload".into(),
                    _ => return Err(TYPE),
                };
                output(bank, c, d, key.as_bytes())
            }
            888 => {
                if d != 0 {
                    return Err(BAD);
                }
                output(bank, b, c, &scalar(self.doc(a)?.value())?)
            }
            889 => {
                let p = segments(text(bank, b, c)?)?;
                let v = self.doc(d)?.value().clone();
                self.edit(a, |root| set(root, &p, v))
            }
            890 => {
                if d != 0 {
                    return Err(BAD);
                }
                let p = segments(text(bank, b, c)?)?;
                self.edit(a, |root| remove(root, &p))
            }
            891 => {
                let p = segments(text(bank, b, c)?)?;
                let v = self.doc(d)?.value().clone();
                self.edit(a, |root| match get_mut(root, &p)? {
                    V::Array(a) => {
                        a.push(v);
                        Ok(())
                    }
                    _ => Err(TYPE),
                })
            }
            892 => {
                if [b, c, d] != [0; 3] {
                    return Err(BAD);
                }
                Ok(self.doc(a)?.format as i64)
            }
            893 => {
                if d != 0 {
                    return Err(BAD);
                }
                let p = segments(text(bank, b, c)?)?;
                match get(self.doc(a)?.value(), &p) {
                    Ok(_) => Ok(1),
                    Err(MISSING) => Ok(0),
                    Err(e) => Err(e),
                }
            }
            894 => {
                if d != 0 {
                    return Err(BAD);
                }
                let V::Int(i) = self.doc(a)?.value() else {
                    return Err(TYPE);
                };
                output(bank, b, c, &i.to_le_bytes())
            }
            // One read of a node: the path arrives after a 16-byte head, which then holds
            // the kind and a number, followed by the scalar bytes.
            895 => {
                let area = range(bank, b, d)?;
                let size = usize::try_from(c).map_err(|_| BAD)?;
                if area.len() < 16 || size > area.len() - 16 {
                    return Err(BAD);
                }
                let at = area.start;
                let p = segments(
                    std::str::from_utf8(&bank[at + 16..at + 16 + size]).map_err(|_| ENCODING)?,
                )?;
                let node = get(self.doc(a)?.value(), &p)?;
                let (number, bytes) = match node {
                    V::Int(i) => (*i, i.to_string().into_bytes()),
                    V::Bool(v) => (i64::from(*v), scalar(node)?),
                    V::Array(v) => (v.len() as i64, Vec::new()),
                    V::Object(v) => (v.len() as i64, Vec::new()),
                    V::Tagged { .. } => (1, scalar(node)?),
                    _ => (0, scalar(node)?),
                };
                bank[at..at + 8].copy_from_slice(&kind(node).to_le_bytes());
                bank[at + 8..at + 16].copy_from_slice(&number.to_le_bytes());
                if bytes.len() > area.len() - 16 {
                    return Err(CAP);
                }
                bank[at + 16..at + 16 + bytes.len()].copy_from_slice(&bytes);
                Ok(bytes.len() as i64)
            }
            _ => Err(BAD),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn put(bank: &mut [u8], at: usize, s: &str) -> i64 {
        bank[at..at + s.len()].copy_from_slice(s.as_bytes());
        s.len() as i64
    }
    fn call(s: &mut FormatsState, bank: &mut [u8], op: i64, args: [i64; 4]) -> i64 {
        s.invoke(op, args, bank).unwrap()
    }
    #[test]
    fn one_call_reads_kind_number_and_text() {
        let mut s = FormatsState::default();
        let mut bank = vec![0; 1024];
        let n = put(
            &mut bank,
            0,
            r#"{"name":"Ana","n":-7,"on":true,"list":[1,2,3]}"#,
        );
        let doc = call(&mut s, &mut bank, 880, [1, 0, n, 0]);
        let word =
            |bank: &[u8], at: usize| i64::from_le_bytes(bank[at..at + 8].try_into().unwrap());
        let mut read = |bank: &mut Vec<u8>, path: &str, cap: i64| {
            let len = put(bank, 528, path);
            call(&mut s, bank, 895, [doc, 512, len, cap])
        };
        assert_eq!(read(&mut bank, "/name", 64), 3);
        assert_eq!((word(&bank, 512), &bank[528..531]), (4, &b"Ana"[..]));
        assert_eq!(read(&mut bank, "/n", 64), 2);
        assert_eq!((word(&bank, 512), word(&bank, 520)), (2, -7));
        assert_eq!(read(&mut bank, "/on", 64), 4);
        assert_eq!((word(&bank, 512), word(&bank, 520)), (1, 1));
        assert_eq!(read(&mut bank, "/list", 64), 0);
        assert_eq!((word(&bank, 512), word(&bank, 520)), (5, 3));
        assert_eq!(read(&mut bank, "/none", 64), MISSING);
        assert_eq!(read(&mut bank, "/on", 19), CAP);
        assert_eq!(call(&mut s, &mut bank, 895, [doc, 512, 100, 64]), BAD);
    }
    #[test]
    fn json_pointer_edit_snapshot_and_limits() {
        let mut s = FormatsState::default();
        let mut bank = vec![0; 4096];
        let n = put(&mut bank, 0, r#"{"a/b":{"~x":[1,2]},"nil":null}"#);
        let doc = call(&mut s, &mut bank, 880, [1, 0, n, 0]);
        assert!(doc > 0);
        let path = put(&mut bank, 128, "/a~1b/~0x/0");
        let snapshot = call(&mut s, &mut bank, 883, [doc, 128, path, 0]);
        assert!(snapshot > 0);
        let n = put(&mut bank, 0, "-42");
        let new = call(&mut s, &mut bank, 880, [1, 0, n, 0]);
        assert!(new > 0);
        assert_eq!(call(&mut s, &mut bank, 889, [doc, 128, path, new]), 0);
        assert_eq!(call(&mut s, &mut bank, 894, [snapshot, 1024, 8, 0]), 8);
        assert_eq!(i64::from_le_bytes(bank[1024..1032].try_into().unwrap()), 1);
        let after = call(&mut s, &mut bank, 883, [doc, 128, path, 0]);
        assert_eq!(call(&mut s, &mut bank, 894, [after, 1024, 8, 0]), 8);
        assert_eq!(
            i64::from_le_bytes(bank[1024..1032].try_into().unwrap()),
            -42
        );
        let n = call(&mut s, &mut bank, 881, [doc, 2048, 1024, 0]);
        assert_eq!(
            std::str::from_utf8(&bank[2048..2048 + n as usize]).unwrap(),
            r#"{"a/b":{"~x":[-42,2]},"nil":null}"#
        );
        assert_eq!(call(&mut s, &mut bank, 881, [doc, 2048, 1, 0]), CAP);
        assert_eq!(call(&mut s, &mut bank, 882, [doc, 0, 0, 0]), 0);
        assert_eq!(call(&mut s, &mut bank, 884, [doc, 0, 0, 0]), HANDLE);
        assert_eq!(call(&mut s, &mut bank, 880, [1, -1, 1, 0]), BAD);
        assert!(s.invoke(899, [0; 4], &mut bank).is_err());
    }

    #[test]
    fn snapshots_share_their_tree_until_edited() {
        let mut s = FormatsState::default();
        let mut bank = vec![0; 4096];
        let n = put(&mut bank, 0, r#"{"items":[{"id":1},{"id":2}]}"#);
        let doc = call(&mut s, &mut bank, 880, [1, 0, n, 0]);
        let p = put(&mut bank, 128, "/items");
        let items = call(&mut s, &mut bank, 883, [doc, 128, p, 0]);
        let second = call(&mut s, &mut bank, 886, [items, 1, 0, 0]);
        assert!(Arc::ptr_eq(
            &s.doc(doc).unwrap().tree,
            &s.doc(second).unwrap().tree
        ));
        assert_eq!(call(&mut s, &mut bank, 885, [items, 0, 0, 0]), 2);
        let q = put(&mut bank, 256, "/id");
        assert_eq!(call(&mut s, &mut bank, 890, [second, 256, q, 0]), 0);
        assert_eq!(call(&mut s, &mut bank, 885, [second, 0, 0, 0]), 0);
        let again = call(&mut s, &mut bank, 886, [items, 1, 0, 0]);
        assert_eq!(call(&mut s, &mut bank, 885, [again, 0, 0, 0]), 1);
        assert_eq!(call(&mut s, &mut bank, 882, [doc, 0, 0, 0]), 0);
        assert_eq!(call(&mut s, &mut bank, 885, [items, 0, 0, 0]), 2);
        let bad = put(&mut bank, 512, "/9");
        assert_eq!(call(&mut s, &mut bank, 883, [items, 512, bad, 0]), MISSING);
    }

    #[test]
    fn toml_kson_and_xml_real_roundtrips() {
        let fixtures = [
            (
                Format::Toml,
                "port = 8080\nwhen = 1979-05-27T07:32:00Z\n[server]\nname = \"ada\"\n",
            ),
            (
                Format::Kson,
                "port = 8080\nblob = b\"00ff\"\n$server\n    name = \"ada\"\n",
            ),
            (
                Format::Xml,
                r#"<?xml version="1.0"?><root id="a&amp;b"><child>hello&#33;</child><![CDATA[<tag>]]></root>"#,
            ),
        ];
        for (f, src) in fixtures {
            let v = parse(f, src).unwrap();
            let serialized = serialize(f, &v).unwrap();
            let actual = parse(f, &serialized).unwrap();
            if f == Format::Kson {
                assert_eq!(
                    lson::value::sort_value(&actual),
                    lson::value::sort_value(&v),
                    "{serialized}"
                );
            } else {
                assert_eq!(actual, v, "{serialized}");
            }
        }
        let v = parse(Format::Xml, fixtures[2].1).unwrap();
        assert_eq!(
            get(&v, &segments("/attributes/id").unwrap()).unwrap(),
            &V::Str("a&b".into())
        );
        assert_eq!(
            get(&v, &segments("/children/0/children/0").unwrap()).unwrap(),
            &V::Str("hello!".into())
        );
        let v = parse(Format::Kson, fixtures[1].1).unwrap();
        assert_eq!(
            get(&v, &segments("/blob").unwrap()).unwrap(),
            &V::Bytes(vec![0, 255])
        );
    }
    #[test]
    fn malformed_and_unsafe_input_rejected() {
        for input in [
            "<!DOCTYPE root SYSTEM \"file:///etc/passwd\"><root/>",
            "<root>&unknown;</root>",
            "<root><child></root>",
            "<root/><root/>",
            "<root id=\"x\" id=\"y\"/>",
            "<root>&#0;</root>",
        ] {
            assert!(parse(Format::Xml, input).is_err(), "{input}");
        }
        for input in [
            "@import(\"other.kson\")\nx=1",
            "@env(SECRET)\nx=1",
            "&a=1\nb=*a",
        ] {
            assert!(parse(Format::Kson, input).is_err(), "{input}");
        }
        assert!(parse(
            Format::Kson,
            &format!("x={}1{}", "[".repeat(100), "]".repeat(100))
        )
        .is_err());
        assert!(parse(
            Format::Kson,
            "note = \"\"\"\nquote: \"\n\"\"\"\n&anchor=1\nref=*anchor"
        )
        .is_err());
        assert!(parse(Format::Json, "{bad}").is_err());
        assert_eq!(parse(Format::Json, "18446744073709551616"), Err(LIMIT));
        assert!(parse(Format::Toml, "[bad").is_err());
    }

    #[test]
    fn large_documents_and_many_handles() {
        let mut state = FormatsState::default();
        let items = vec!["1"; 200_000].join(",");
        let text = "x".repeat(1024 * 1024);
        let source = format!(r#"{{"items":[{items}],"text":"{text}"}}"#);
        let value = parse(Format::Json, &source).unwrap();
        assert_eq!(serialize(Format::Json, &value).unwrap(), source);
        let doc = state.insert(Format::Json, value, true).unwrap();
        assert!(doc > 0);
        for _ in 0..1000 {
            assert!(state.insert(Format::Json, V::Int(1), true).is_ok());
        }
        let key = "k".repeat(8192);
        assert_eq!(segments(&format!("/{key}")).unwrap(), [key]);
    }

    #[test]
    fn incompatible_xml_edit_is_transactional() {
        let mut state = FormatsState::default();
        let doc = state
            .insert(Format::Xml, parse(Format::Xml, "<root/>").unwrap(), true)
            .unwrap();
        assert_eq!(
            state.edit(doc, |v| set(
                v,
                &segments("/name")?,
                V::Str("bad name".into())
            )),
            Err(TYPE)
        );
        assert_eq!(
            serialize(Format::Xml, state.doc(doc).unwrap().value()).unwrap(),
            "<root/>"
        );
    }
}
