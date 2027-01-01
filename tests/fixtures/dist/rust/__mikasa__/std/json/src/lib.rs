#![allow(dead_code, unused_imports, unused_mut, unused_variables, clippy::all)]
#[allow(dead_code)]
pub trait __MikasaVecExt<T: Clone> {
    fn map<U, F: FnMut(T) -> U>(&self, f: F) -> Vec<U>;
    fn filter<F: FnMut(T) -> bool>(&self, f: F) -> Vec<T>;
    fn find<F: FnMut(T) -> bool>(&self, f: F) -> Option<T>;
    fn any<F: FnMut(T) -> bool>(&self, f: F) -> bool;
    fn all<F: FnMut(T) -> bool>(&self, f: F) -> bool;
    fn for_each<F: FnMut(T)>(&self, f: F);
    fn reduce<U, F: FnMut(U, T) -> U>(&self, init: U, f: F) -> U;
    fn reversed(&self) -> Vec<T>;
    fn sorted(&self) -> Vec<T>
    where
        T: PartialOrd;
    /// Display-friendly list text for `$vec` / `${vec.show()}` interpolation.
    fn show(&self) -> String
    where
        T: std::fmt::Display;
}
impl<T: Clone> __MikasaVecExt<T> for [T] {
    fn map<U, F: FnMut(T) -> U>(&self, mut f: F) -> Vec<U> {
        self.iter().cloned().map(|x| f(x)).collect()
    }
    fn filter<F: FnMut(T) -> bool>(&self, mut f: F) -> Vec<T> {
        self.iter().cloned().filter(|x| f(x.clone())).collect()
    }
    fn find<F: FnMut(T) -> bool>(&self, mut f: F) -> Option<T> {
        self.iter().cloned().find(|x| f(x.clone()))
    }
    fn any<F: FnMut(T) -> bool>(&self, mut f: F) -> bool {
        self.iter().cloned().any(|x| f(x))
    }
    fn all<F: FnMut(T) -> bool>(&self, mut f: F) -> bool {
        self.iter().cloned().all(|x| f(x))
    }
    fn for_each<F: FnMut(T)>(&self, mut f: F) {
        for x in self.iter().cloned() {
            f(x);
        }
    }
    fn reduce<U, F: FnMut(U, T) -> U>(&self, mut init: U, mut f: F) -> U {
        for x in self.iter().cloned() {
            init = f(init, x);
        }
        init
    }
    fn reversed(&self) -> Vec<T> {
        let mut v = self.to_vec();
        v.reverse();
        v
    }
    fn sorted(&self) -> Vec<T>
    where
        T: PartialOrd,
    {
        let mut v = self.to_vec();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        v
    }
    fn show(&self) -> String
    where
        T: std::fmt::Display,
    {
        let mut s = String::from("[");
        for (i, x) in self.iter().enumerate() {
            if i > 0 {
                s.push_str(", ");
            }
            s.push_str(&x.to_string());
        }
        s.push(']');
        s
    }
}

// Native data type aliases for Mikasa
use serde_json::{json, Value as JsonValue};

// JsonValue type alias already imported from serde_json

pub fn parse(s: &str) -> JsonValue {
    return serde_json::from_str::<JsonValue>(s).unwrap_or(JsonValue::Null);
}
pub fn stringify(v: &JsonValue) -> String {
    return serde_json::to_string(v).unwrap_or_default();
}
pub fn stringify_pretty(v: &JsonValue) -> String {
    return serde_json::to_string_pretty(v).unwrap_or_default();
}
pub fn object() -> JsonValue {
    return json!({});
}
pub fn array() -> JsonValue {
    return json!([]);
}
pub fn null() -> JsonValue {
    return JsonValue::Null;
}
pub fn from_int(n: i64) -> JsonValue {
    return JsonValue::from(n);
}
pub fn from_float(n: f64) -> JsonValue {
    return JsonValue::from(n);
}
pub fn from_bool(b: bool) -> JsonValue {
    return JsonValue::from(b);
}
pub fn from_str(s: &str) -> JsonValue {
    return JsonValue::String(s.to_string());
}
/// Dotted path on a value (`"user.name"`, `"tags.0"`). Missing → `Null`.
pub fn at(v: &JsonValue, path: &str) -> JsonValue {
    if path.is_empty() {
        return v.clone();
    }
    let mut ptr = format!("/{}", path.replace('.', "/"));
    return match v.pointer(&ptr) {
        Some(node) => node.clone(),
        None => JsonValue::Null,
    };
}
pub fn at_str(v: &JsonValue, path: &str) -> String {
    return match at(v, path) {
        JsonValue::String(s) => s,
        JsonValue::Null => String::new(),
        other => other.to_string(),
    };
}
pub fn at_int(v: &JsonValue, path: &str) -> i64 {
    return match at(v, path) {
        JsonValue::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f as i64))
            .unwrap_or(0),
        JsonValue::String(s) => s.trim().parse().unwrap_or(0),
        _ => 0,
    };
}
pub fn at_float(v: &JsonValue, path: &str) -> f64 {
    return match at(v, path) {
        JsonValue::Number(n) => n.as_f64().unwrap_or(0.0),
        JsonValue::String(s) => s.trim().parse().unwrap_or(0.0),
        _ => 0.0,
    };
}
pub fn at_bool(v: &JsonValue, path: &str) -> bool {
    return match at(v, path) {
        JsonValue::Bool(b) => b,
        JsonValue::String(s) => s.eq_ignore_ascii_case("true"),
        JsonValue::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        _ => false,
    };
}
pub fn has_path(v: &JsonValue, path: &str) -> bool {
    if path.is_empty() {
        return !v.is_null();
    }
    let mut ptr = format!("/{}", path.replace('.', "/"));
    return match v.pointer(&ptr) {
        Some(JsonValue::Null) => false,
        Some(_) => true,
        None => false,
    };
}
pub fn len_at(v: &JsonValue, path: &str) -> i64 {
    return match at(v, path) {
        JsonValue::Array(a) => a.len() as i64,
        JsonValue::Object(o) => o.len() as i64,
        _ => 0,
    };
}
pub fn keys_of(v: &JsonValue) -> Vec<String> {
    return match v {
        JsonValue::Object(o) => o.keys().cloned().collect(),
        _ => Vec::new(),
    };
}
pub fn is_object(v: &JsonValue) -> bool {
    return v.is_object();
}
pub fn is_array(v: &JsonValue) -> bool {
    return v.is_array();
}
pub fn is_null(v: &JsonValue) -> bool {
    return v.is_null();
}
pub fn locate(s: &str, path: &str) -> Option<String> {
    let mut root = serde_json::from_str::<JsonValue>(s).ok()?;
    if path.is_empty() {
        return serde_json::to_string(&root).ok();
    }
    let mut ptr = format!("/{}", path.replace('.', "/"));
    let mut node = root.pointer(&ptr)?;
    return serde_json::to_string(node).ok();
}
pub fn is_valid(s: &str) -> bool {
    return serde_json::from_str::<JsonValue>(s).is_ok();
}
pub fn get(s: &str, path: &str) -> String {
    return at_str(&parse(s), path);
}
pub fn get_int(s: &str, path: &str) -> i64 {
    return at_int(&parse(s), path);
}
pub fn get_float(s: &str, path: &str) -> f64 {
    return at_float(&parse(s), path);
}
pub fn get_bool(s: &str, path: &str) -> bool {
    return at_bool(&parse(s), path);
}
pub fn has(s: &str, path: &str) -> bool {
    return has_path(&parse(s), path);
}
pub fn len(s: &str, path: &str) -> i64 {
    return len_at(&parse(s), path);
}
pub fn pretty(s: &str) -> String {
    if !is_valid(s) {
        return String::new();
    }
    return stringify_pretty(&parse(s));
}
pub fn minify(s: &str) -> String {
    if !is_valid(s) {
        return String::new();
    }
    return stringify(&parse(s));
}
pub fn keys(s: &str, path: &str) -> Vec<String> {
    return keys_of(&at(&parse(s), path));
}

use serde_json::Value;
// Included by both the VM and the generated Rust standard-library crate.
use std::rc::Rc;

pub const JSON_DOCUMENT_LIMIT: usize = 256 * 1024;
const POINTER_LIMIT: usize = 4096;
const SEGMENT_LIMIT: usize = 128;

/// Immutable parsed JSON. Only the checked API creates these handles.
#[derive(Clone, Debug, PartialEq)]
pub struct JsonDocument(Rc<Value>);

impl std::fmt::Display for JsonDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self.0.as_ref(), f)
    }
}

pub fn decode(text: &str) -> Result<JsonDocument, String> {
    if text.len() > JSON_DOCUMENT_LIMIT {
        return Err("json_limit".into());
    }
    let mut value: Value = serde_json::from_str(text).map_err(|_| "json_invalid".to_owned())?;
    check_integer_literals(text)?;
    value.sort_all_objects();
    Ok(JsonDocument(Rc::new(value)))
}

/// RFC 6901 pointer (plain form, not URI fragment form). An empty pointer
/// refers to the current value. Neither null nor a wrong type means absence.
pub fn lookup(doc: &JsonDocument, pointer: &str) -> Result<Option<JsonDocument>, String> {
    if pointer.is_empty() {
        return Ok(Some(doc.clone()));
    }
    // Validate the entire pointer even when an earlier segment is absent.
    if pointer.len() > POINTER_LIMIT
        || pointer.bytes().filter(|&ch| ch == b'/').count() > SEGMENT_LIMIT
    {
        return Err("json_limit".into());
    }
    let input = pointer.strip_prefix('/').ok_or("json_pointer")?;
    let mut bytes = input.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'~' && !matches!(bytes.next(), Some(b'0' | b'1')) {
            return Err("json_pointer".into());
        }
    }
    let mut value = doc.0.as_ref();
    for raw in input.split('/') {
        let key = raw.replace("~1", "/").replace("~0", "~");
        let next = match value {
            Value::Object(fields) => fields.get(&key),
            Value::Array(items) => {
                if key.is_empty()
                    || key.len() > 1 && key.starts_with('0')
                    || !key.bytes().all(|ch| ch.is_ascii_digit())
                {
                    return Err("json_index".into());
                }
                key.parse::<usize>().ok().and_then(|index| items.get(index))
            }
            _ => return Err("json_type".into()),
        };
        let Some(next) = next else {
            return Ok(None);
        };
        value = next;
    }
    Ok(Some(JsonDocument(Rc::new(value.clone()))))
}

pub fn kind(doc: &JsonDocument) -> String {
    match doc.0.as_ref() {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(n) if n.is_f64() => "float",
        Value::Number(_) => "integer",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
    .into()
}

pub fn as_int(doc: &JsonDocument) -> Result<i64, String> {
    match doc.0.as_ref() {
        Value::Number(number) if !number.is_f64() => {
            number.as_i64().ok_or_else(|| "json_integer_range".into())
        }
        _ => Err("json_type".into()),
    }
}

pub fn as_float(doc: &JsonDocument) -> Result<f64, String> {
    match doc.0.as_ref() {
        Value::Number(number) if number.is_f64() => {
            number.as_f64().ok_or_else(|| "json_type".into())
        }
        _ => Err("json_type".into()),
    }
}

pub fn as_bool(doc: &JsonDocument) -> Result<bool, String> {
    doc.0.as_bool().ok_or_else(|| "json_type".into())
}

pub fn as_string(doc: &JsonDocument) -> Result<String, String> {
    doc.0
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "json_type".into())
}

pub fn object_keys(doc: &JsonDocument) -> Result<Vec<String>, String> {
    let object = doc.0.as_object().ok_or("json_type")?;
    let mut keys: Vec<String> = object.keys().cloned().collect();
    keys.sort_unstable();
    Ok(keys)
}

pub fn array_len(doc: &JsonDocument) -> Result<i64, String> {
    let array = doc.0.as_array().ok_or("json_type")?;
    Ok(array.len() as i64)
}

pub fn encode(doc: &JsonDocument) -> String {
    doc.to_string()
}

// serde_json without arbitrary_precision can otherwise reinterpret an
// integer outside its exact i64/u64 storage as a rounded f64. On input that
// passed JSON syntax validation, distinguish integer tokens from fractions
// and exponents and reject the lossy fallback.
fn check_integer_literals(text: &str) -> Result<(), String> {
    let bytes = text.as_bytes();
    let mut quoted = false;
    let mut i = 0;
    while let Some(&ch) = bytes.get(i) {
        if ch == b'"' {
            quoted = !quoted;
        } else if quoted && ch == b'\\' {
            i += 2;
            continue;
        } else if !quoted && (ch == b'-' || ch.is_ascii_digit()) {
            let start = i;
            i += 1;
            while bytes.get(i).is_some_and(|&byte| {
                byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-')
            }) {
                i += 1;
            }
            let token = &text[start..i];
            if !token.contains(['.', 'e', 'E'])
                && if ch == b'-' {
                    token.parse::<i64>().is_err()
                } else {
                    token.parse::<u64>().is_err()
                }
            {
                return Err("json_integer_range".into());
            }
            continue;
        }
        i += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_null_missing_and_wrong_type() {
        let doc =
            decode(r#"{"/~":{"0":null},"x":[33,true,1.25],"raw":18446744073709551615}"#).unwrap();
        let null = lookup(&doc, "/~1~0/0").unwrap().unwrap();
        assert_eq!(kind(&null), "null");
        assert_eq!(lookup(&doc, "/~1~0/1"), Ok(None));
        assert_eq!(lookup(&doc, "/~1~0/0/wrong"), Err("json_type".into()));
        assert_eq!(lookup(&doc, "/missing/~2"), Err("json_pointer".into()));
        assert_eq!(lookup(&doc, "/x/01"), Err("json_index".into()));
        assert_eq!(as_float(&lookup(&doc, "/x/2").unwrap().unwrap()), Ok(1.25));
        assert_eq!(
            as_float(&lookup(&doc, "/x/0").unwrap().unwrap()),
            Err("json_type".into())
        );
        let raw = lookup(&doc, "/raw").unwrap().unwrap();
        assert_eq!(as_int(&raw), Err("json_integer_range".into()));
        assert_eq!(encode(&raw), "18446744073709551615");
        assert_eq!(object_keys(&doc).unwrap(), ["/~", "raw", "x"]);
    }

    #[test]
    fn rejects_bad_source_and_enforces_limits() {
        assert_eq!(decode("[1,"), Err("json_invalid".into()));
        assert_eq!(
            decode("18446744073709551616"),
            Err("json_integer_range".into())
        );
        let quoted = decode(r#""18446744073709551616""#).unwrap();
        assert_eq!(as_string(&quoted), Ok("18446744073709551616".into()));
        assert_eq!(
            decode(&" ".repeat(JSON_DOCUMENT_LIMIT + 1)),
            Err("json_limit".into())
        );
        let doc = decode("[]").unwrap();
        assert_eq!(lookup(&doc, &"/a".repeat(129)), Err("json_limit".into()));
        assert_eq!(
            lookup(&doc, &format!("/{}", "1".repeat(4096))),
            Err("json_limit".into())
        );
    }
}

