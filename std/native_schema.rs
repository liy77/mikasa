use serde_json::{Map, Value};
use std::cell::RefCell;

const MAX_INPUT: usize = 32768;
const MAX_OUTPUT: usize = 65536;
const MAX_NODES: usize = 4096;
const MAX_DEPTH: usize = 32;

#[derive(Clone)]
pub struct SchemaIssue {
    path: String,
    message: String,
}
impl SchemaIssue {
    fn new(path: &str, message: &str) -> Self {
        Self {
            path: path.to_owned(),
            message: message.to_owned(),
        }
    }
}
#[allow(non_snake_case)]
pub struct SchemaResult {
    inner: RefCell<Option<Result<String, SchemaIssue>>>,
}
#[allow(non_snake_case)]
impl SchemaResult {
    pub fn error(path: &str, message: &str) -> Self {
        Self {
            inner: RefCell::new(Some(Err(SchemaIssue::new(path, message)))),
        }
    }
    pub fn ok(&self) -> bool {
        self.inner.borrow().as_ref().is_some_and(Result::is_ok)
    }
    pub fn valid(&self) -> bool {
        self.inner.borrow().is_some()
    }
    pub fn data(&self) -> String {
        self.inner
            .borrow()
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .cloned()
            .unwrap_or_default()
    }
    pub fn path(&self) -> String {
        self.inner
            .borrow()
            .as_ref()
            .and_then(|r| r.as_ref().err())
            .map(|e| e.path.clone())
            .unwrap_or_default()
    }
    pub fn message(&self) -> String {
        self.inner
            .borrow()
            .as_ref()
            .and_then(|r| r.as_ref().err())
            .map(|e| e.message.clone())
            .unwrap_or_default()
    }
    pub fn close(&self) -> i64 {
        if self.inner.borrow_mut().take().is_some() {
            0
        } else {
            -7
        }
    }
}
struct Budget {
    nodes: usize,
    bytes: usize,
}
impl Budget {
    fn charge(&mut self, depth: usize, bytes: usize, path: &str) -> Result<(), SchemaIssue> {
        self.nodes += 1;
        self.bytes = self.bytes.saturating_add(bytes);
        if depth > MAX_DEPTH || self.nodes > MAX_NODES || self.bytes > MAX_OUTPUT {
            Err(SchemaIssue::new(path, "schema or output limit exceeded"))
        } else {
            Ok(())
        }
    }
}
fn pointer(path: &str, name: &str) -> String {
    format!("{path}/{}", name.replace('~', "~0").replace('/', "~1"))
}
// Deserialize directly with duplicate detection, even in stripped unknown fields.
struct StrictValue(Value);
impl<'de> serde::Deserialize<'de> for StrictValue {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = StrictValue;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("JSON without duplicate keys")
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::Null))
            }
            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::Bool(v)))
            }
            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::from(v)))
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::from(v)))
            }
            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Self::Value, E> {
                serde_json::Number::from_f64(v)
                    .map(|n| StrictValue(Value::Number(n)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::String(v.to_owned())))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<Self::Value, E> {
                Ok(StrictValue(Value::String(v)))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut a: A,
            ) -> Result<Self::Value, A::Error> {
                let mut values = Vec::new();
                while let Some(StrictValue(value)) = a.next_element()? {
                    values.push(value);
                }
                Ok(StrictValue(Value::Array(values)))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut a: A,
            ) -> Result<Self::Value, A::Error> {
                let mut values = Map::new();
                while let Some((key, StrictValue(value))) = a.next_entry::<String, StrictValue>()? {
                    if values.insert(key, value).is_some() {
                        return Err(serde::de::Error::custom("duplicate object key"));
                    }
                }
                Ok(StrictValue(Value::Object(values)))
            }
        }
        d.deserialize_any(V)
    }
}
fn parse_document(text: &str) -> Result<Value, SchemaIssue> {
    if text.len() > MAX_INPUT {
        return Err(SchemaIssue::new("", "JSON exceeds 32768 bytes"));
    }
    serde_json::from_str::<StrictValue>(text)
        .map(|v| v.0)
        .map_err(|_| SchemaIssue::new("", "invalid JSON or duplicate object key"))
}
fn length(v: &Value) -> Option<usize> {
    v.as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n <= MAX_OUTPUT)
}
fn bound(m: &Map<String, Value>, key: &str) -> Option<f64> {
    m.get(key).and_then(Value::as_f64).filter(|n| n.is_finite())
}
fn exact_cmp(a: &Value, b: &Value) -> Option<std::cmp::Ordering> {
    let integer = |x: &Value| {
        x.as_i64()
            .map(i128::from)
            .or_else(|| x.as_u64().map(i128::from))
    };
    match (integer(a), integer(b)) {
        (Some(a), Some(b)) => Some(a.cmp(&b)),
        (a_int, b_int) => {
            const EXACT: i128 = 1i128 << 53;
            if a_int.is_some_and(|n| n.abs() > EXACT) || b_int.is_some_and(|n| n.abs() > EXACT) {
                return None;
            }
            a.as_f64()?.partial_cmp(&b.as_f64()?)
        }
    }
}
fn check_spec(
    spec: &Value,
    path: &str,
    depth: usize,
    budget: &mut Budget,
) -> Result<(), SchemaIssue> {
    budget.charge(depth, 0, path)?;
    let bad = |message| SchemaIssue::new(path, message);
    let m = spec
        .as_object()
        .ok_or_else(|| bad("schema must be an object"))?;
    let kind = m
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing schema type"))?;
    let allowed: &[&str] = match kind {
        "string" => &["minLength", "maxLength"],
        "number" | "integer" => &["min", "max"],
        "boolean" | "null" => &[],
        "array" => &["items", "minLength", "maxLength"],
        "object" => &["fields", "unknown"],
        _ => return Err(bad("unknown schema type")),
    };
    for (key, value) in m {
        if !["type", "optional", "default"].contains(&key.as_str())
            && !allowed.contains(&key.as_str())
        {
            return Err(bad("unknown schema keyword"));
        }
        match key.as_str() {
            "optional" if !value.is_boolean() => return Err(bad("optional must be boolean")),
            "minLength" | "maxLength" if length(value).is_none() => {
                return Err(bad("invalid length bound"))
            }
            "min" | "max" if bound(m, key).is_none() => return Err(bad("invalid numeric bound")),
            _ => {}
        }
    }
    if let (Some(lo), Some(hi)) = (m.get("min"), m.get("max")) {
        match exact_cmp(lo, hi) {
            Some(std::cmp::Ordering::Greater) => return Err(bad("min exceeds max")),
            None => return Err(bad("mixed numeric comparison exceeds precision")),
            _ => {}
        }
    }
    if let (Some(lo), Some(hi)) = (
        m.get("minLength").and_then(length),
        m.get("maxLength").and_then(length),
    ) {
        if lo > hi {
            return Err(bad("minLength exceeds maxLength"));
        }
    }
    if kind == "array" {
        check_spec(
            m.get("items").ok_or_else(|| bad("array items required"))?,
            &pointer(path, "items"),
            depth + 1,
            budget,
        )?;
    }
    if kind == "object" {
        if let Some(v) = m.get("unknown") {
            if !matches!(v.as_str(), Some("strip" | "reject" | "keep")) {
                return Err(bad("unknown policy must be strip, reject or keep"));
            }
        }
        let fields = m
            .get("fields")
            .and_then(Value::as_object)
            .ok_or_else(|| bad("object fields required"))?;
        for (key, child) in fields {
            check_spec(
                child,
                &pointer(&pointer(path, "fields"), key),
                depth + 1,
                budget,
            )?;
        }
    }
    if let Some(default) = m.get("default") {
        let mut b = Budget { nodes: 0, bytes: 0 };
        validate(spec, default, path, depth, &mut b)?;
    }
    Ok(())
}
fn copy_value(
    v: &Value,
    path: &str,
    depth: usize,
    budget: &mut Budget,
) -> Result<Value, SchemaIssue> {
    budget.charge(depth, v.as_str().map_or(0, str::len), path)?;
    Ok(match v {
        Value::Object(m) => {
            let mut out = Map::new();
            for (k, v) in m {
                budget.charge(depth, k.len(), path)?;
                out.insert(
                    k.clone(),
                    copy_value(v, &pointer(path, k), depth + 1, budget)?,
                );
            }
            Value::Object(out)
        }
        Value::Array(a) => {
            let mut out = Vec::with_capacity(a.len());
            for (i, v) in a.iter().enumerate() {
                out.push(copy_value(
                    v,
                    &pointer(path, &i.to_string()),
                    depth + 1,
                    budget,
                )?);
            }
            Value::Array(out)
        }
        _ => v.clone(),
    })
}
fn validate(
    spec: &Value,
    v: &Value,
    path: &str,
    depth: usize,
    budget: &mut Budget,
) -> Result<Value, SchemaIssue> {
    budget.charge(depth, v.as_str().map_or(0, str::len), path)?;
    let bad = |msg| SchemaIssue::new(path, msg);
    let m = spec.as_object().ok_or_else(|| bad("invalid schema"))?;
    let kind = m.get("type").and_then(Value::as_str).unwrap_or("");
    let mut out = v.clone();
    let mut len = None;
    match kind {
        "null" if v.is_null() => {}
        "boolean" if v.is_boolean() => {}
        "string" if v.is_string() => len = v.as_str().map(|s| s.chars().count()),
        "number" | "integer" if v.is_number() => {
            if kind == "integer" && !(v.is_i64() || v.is_u64()) {
                return Err(bad("expected JSON integer"));
            }
            for (key, outside) in [
                ("min", std::cmp::Ordering::Less),
                ("max", std::cmp::Ordering::Greater),
            ] {
                if let Some(b) = m.get(key) {
                    let order = exact_cmp(v, b)
                        .ok_or_else(|| bad("mixed numeric comparison exceeds precision"))?;
                    if order == outside {
                        return Err(bad("number outside bounds"));
                    }
                }
            }
        }
        "array" if v.is_array() => {
            let a = v.as_array().unwrap();
            len = Some(a.len());
            let child = &m["items"];
            let mut list = Vec::with_capacity(a.len());
            for (i, item) in a.iter().enumerate() {
                list.push(validate(
                    child,
                    item,
                    &pointer(path, &i.to_string()),
                    depth + 1,
                    budget,
                )?);
            }
            out = Value::Array(list);
        }
        "object" if v.is_object() => {
            let source = v.as_object().unwrap();
            let fields = m["fields"]
                .as_object()
                .ok_or_else(|| bad("invalid schema fields"))?;
            let policy = m.get("unknown").and_then(Value::as_str).unwrap_or("strip");
            let mut result = Map::new();
            for (k, child) in fields {
                let p = pointer(path, k);
                if let Some(item) = source.get(k).or_else(|| child.get("default")) {
                    budget.charge(depth, k.len(), path)?;
                    result.insert(k.clone(), validate(child, item, &p, depth + 1, budget)?);
                } else if child.get("optional").and_then(Value::as_bool) != Some(true) {
                    return Err(SchemaIssue::new(&p, "required field missing"));
                }
            }
            for (k, item) in source {
                if fields.contains_key(k) {
                    continue;
                }
                if policy == "reject" {
                    return Err(SchemaIssue::new(&pointer(path, k), "unknown field"));
                }
                if policy == "keep" {
                    budget.charge(depth, k.len(), path)?;
                    result.insert(
                        k.clone(),
                        copy_value(item, &pointer(path, k), depth + 1, budget)?,
                    );
                }
            }
            out = Value::Object(result);
        }
        _ => return Err(bad("unexpected JSON type")),
    }
    if let Some(n) = len {
        if m.get("minLength").and_then(length).is_some_and(|lo| n < lo)
            || m.get("maxLength").and_then(length).is_some_and(|hi| n > hi)
        {
            return Err(bad("length outside bounds"));
        }
    }
    Ok(out)
}
#[allow(non_snake_case)]
pub struct Schema {
    spec: RefCell<Option<Value>>,
}
#[allow(non_snake_case)]
impl Schema {
    pub fn from_spec(spec: &str) -> Self {
        let parsed = parse_document(spec).and_then(|v| {
            check_spec(&v, "", 0, &mut Budget { nodes: 0, bytes: 0 })?;
            Ok(v)
        });
        Self {
            spec: RefCell::new(parsed.ok()),
        }
    }
    pub fn string() -> Self {
        Self::from_spec(r#"{"type":"string"}"#)
    }
    pub fn number() -> Self {
        Self::from_spec(r#"{"type":"number"}"#)
    }
    pub fn boolean() -> Self {
        Self::from_spec(r#"{"type":"boolean"}"#)
    }
    pub fn integer() -> Self {
        Self::from_spec(r#"{"type":"integer"}"#)
    }
    pub fn object(fields: &str) -> Self {
        Self::from_spec(&format!(r#"{{"type":"object","fields":{fields}}}"#))
    }
    pub fn array(items: &str) -> Self {
        Self::from_spec(&format!(r#"{{"type":"array","items":{items}}}"#))
    }
    pub fn record() -> Self {
        Self::object("{}")
    }
    fn empty() -> Self {
        Self {
            spec: RefCell::new(None),
        }
    }
    fn checked(spec: Value) -> Option<Value> {
        let encoded = serde_json::to_vec(&spec).ok()?;
        if encoded.len() > MAX_INPUT {
            return None;
        }
        check_spec(&spec, "", 0, &mut Budget { nodes: 0, bytes: 0 }).ok()?;
        Some(spec)
    }
    fn change(&self, f: impl FnOnce(&mut Map<String, Value>) -> bool) -> i64 {
        let mut slot = self.spec.borrow_mut();
        let Some(mut candidate) = slot.as_ref().cloned() else {
            return -7;
        };
        if !candidate.as_object_mut().is_some_and(f) {
            return -3;
        }
        let Some(candidate) = Self::checked(candidate) else {
            return -3;
        };
        *slot = Some(candidate);
        0
    }
    pub fn array_of(child: Schema) -> Self {
        let Some(child) = child.spec.borrow().as_ref().cloned() else {
            return Self::empty();
        };
        let spec = serde_json::json!({"type":"array","items":child});
        Self {
            spec: RefCell::new(Self::checked(spec)),
        }
    }
    pub fn field(&self, name: &str, child: Schema) -> i64 {
        if name.len() > MAX_INPUT {
            return -9;
        }
        let Some(child) = child.spec.borrow().as_ref().cloned() else {
            return -7;
        };
        self.change(|m| {
            if let Some(fields) = m.get_mut("fields").and_then(Value::as_object_mut) {
                fields.insert(name.to_owned(), child);
                true
            } else {
                false
            }
        })
    }
    fn set_value(&self, key: &str, value: Value) -> i64 {
        self.change(|m| {
            m.insert(key.to_owned(), value);
            true
        })
    }
    pub fn min_length(&self, value: i64) -> i64 {
        self.set_value("minLength", Value::from(value))
    }
    pub fn max_length(&self, value: i64) -> i64 {
        self.set_value("maxLength", Value::from(value))
    }
    pub fn min(&self, value: i64) -> i64 {
        self.set_value("min", Value::from(value))
    }
    pub fn max(&self, value: i64) -> i64 {
        self.set_value("max", Value::from(value))
    }
    pub fn optional(&self) -> i64 {
        self.set_value("optional", Value::Bool(true))
    }
    pub fn default_json(&self, json: &str) -> i64 {
        match parse_document(json) {
            Ok(v) => self.set_value("default", v),
            Err(_) => -3,
        }
    }
    pub fn unknown(&self, policy: &str) -> i64 {
        if !matches!(policy, "strip" | "reject" | "keep") {
            return -3;
        }
        self.set_value("unknown", Value::from(policy))
    }
    pub fn valid(&self) -> bool {
        self.spec.borrow().is_some()
    }
    pub fn safe_parse(&self, input: &str) -> SchemaResult {
        let spec = self.spec.borrow();
        let Some(spec) = spec.as_ref() else {
            return SchemaResult::error("", "invalid or closed schema");
        };
        let value = parse_document(input).and_then(|v| {
            let mut budget = Budget { nodes: 0, bytes: 0 };
            // Check depth/node bounds even for unknown fields stripped from output.
            let _ = copy_value(&v, "", 0, &mut budget)?;
            let normalized = validate(spec, &v, "", 0, &mut Budget { nodes: 0, bytes: 0 })?;
            let text = serde_json::to_string(&normalized)
                .map_err(|_| SchemaIssue::new("", "serialization failed"))?;
            if text.len() > MAX_OUTPUT {
                return Err(SchemaIssue::new("", "output exceeds limit"));
            }
            Ok(text)
        });
        SchemaResult {
            inner: RefCell::new(Some(value)),
        }
    }
    pub fn parse(&self, input: &str) -> String {
        self.safe_parse(input).data()
    }
    pub fn close(&self) -> i64 {
        if self.spec.borrow_mut().take().is_some() {
            0
        } else {
            -7
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalizes_defaults_optional_nested_and_unknown() {
        let schema = Schema::from_spec(
            r#"{"type":"object","fields":{"name":{"type":"string","minLength":2},"score":{"type":"integer","min":0,"default":0},"extra":{"type":"boolean","optional":true},"tags":{"type":"array","items":{"type":"string"}}}}"#,
        );
        assert!(schema.valid());
        let ok = schema.safe_parse(r#"{"name":"é😀","tags":["red"],"hidden":{"a":2}}"#);
        assert_eq!(ok.data(), r#"{"name":"é😀","score":0,"tags":["red"]}"#);
        assert_eq!(
            schema.safe_parse(r#"{"name":"é","tags":[]}"#).path(),
            "/name"
        );
        assert_eq!(
            schema.safe_parse(r#"{"name":"Ana","tags":[1]}"#).path(),
            "/tags/0"
        );
        assert_eq!(
            schema
                .safe_parse(r#"{"name":"Ana","tags":[],"extra":null}"#)
                .path(),
            "/extra"
        );
        assert!(!schema
            .safe_parse(r#"{"name":"Ana","tags":[],"hidden":{"x":1,"x":2}}"#)
            .ok());
    }
    #[test]
    fn exact_integral_bounds_and_escaped_keys() {
        let schema = Schema::from_spec(r#"{"type":"integer","max":9007199254740992}"#);
        assert!(schema.safe_parse("9007199254740992").ok());
        assert!(!schema.safe_parse("9007199254740993").ok());
        assert!(!schema.safe_parse("1.0").ok());
        let s = Schema::from_spec(
            r#"{"type":"object","unknown":"reject","fields":{"a/~":{"type":"boolean"}}}"#,
        );
        assert_eq!(s.safe_parse(r#"{"a/~":1}"#).path(), "/a~1~0");
        assert_eq!(s.safe_parse(r#"{"a/~":true,"bad":1}"#).path(), "/bad");
        assert!(!s.safe_parse(r#"{"a/~":true,"a/~":false}"#).ok());
    }
    #[test]
    fn checked_mutating_builder_consumes_children_and_rolls_back() {
        let name = Schema::string();
        assert_eq!(name.min_length(2), 0);
        assert_eq!(name.max_length(5), 0);
        assert_eq!(name.min_length(6), -3);
        assert_eq!(name.default_json(r#""ok""#), 0);
        assert_eq!(name.default_json(r#""x""#), -3);
        let array = Schema::array_of(Schema::boolean());
        assert_eq!(array.optional(), 0);
        let record = Schema::record();
        assert_eq!(record.field("name", name), 0);
        assert_eq!(record.field("flags", array), 0);
        assert_eq!(record.unknown("reject"), 0);
        assert_eq!(record.unknown("unknown"), -3);
        assert_eq!(record.parse("{}"), r#"{"name":"ok"}"#);
        assert_eq!(record.parse(r#"{"unexpected":true}"#), "");
        assert_eq!(record.safe_parse(r#"{"flags":[0]}"#).path(), "/flags/0");
        assert_eq!(record.min(0), -3);
        assert!(record.valid());
    }
    #[test]
    fn invalid_schema_limits_and_lifecycle() {
        assert!(!Schema::from_spec(r#"{"type":"string","typo":1}"#).valid());
        assert!(!Schema::from_spec(r#"{"type":"number","default":"bad"}"#).valid());
        assert!(!Schema::from_spec(r#"{"type":"object","fields":{},"unknown":"bad"}"#).valid());
        let schema = Schema::number();
        assert!(!schema.safe_parse(&" ".repeat(MAX_INPUT + 1)).ok());
        let mut deep = "0".to_owned();
        for _ in 0..40 {
            deep = format!("[{deep}]")
        }
        assert!(!schema.safe_parse(&deep).ok());
        let result = schema.safe_parse("42");
        assert!(result.ok() && result.valid());
        assert_eq!(schema.close(), 0);
        assert!(!schema.safe_parse("42").ok());
        assert_eq!(result.close(), 0);
        assert!(!result.valid());
        assert_eq!(result.close(), -7);
    }
}
