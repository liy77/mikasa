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
