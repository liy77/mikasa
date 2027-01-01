//! JSON for `codable` types. The parser describes every codable record as
//! `Name{field:Type,..}`, so keys keep their declared order and nested records
//! decode back into records.

use crate::value::Value;
use serde_json::Value as Json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

type Record<'a> = Vec<(&'a str, &'a str)>;

fn schema(text: &str) -> HashMap<&str, Record<'_>> {
    text.split('}')
        .filter_map(|part| part.split_once('{'))
        .map(|(name, fields)| {
            let fields = fields.split(';').filter_map(|f| f.split_once(':'));
            (name, fields.collect())
        })
        .collect()
}

fn scalar(value: impl serde::Serialize) -> String {
    serde_json::to_string(&value).unwrap_or_else(|_| "null".into())
}

fn write(
    value: &Value,
    records: &HashMap<&str, Record<'_>>,
    indent: Option<usize>,
    out: &mut String,
) -> Result<(), String> {
    let (open, close, entries): (char, char, Vec<(Option<String>, Value)>) = match value {
        Value::Int(n) => {
            out.push_str(&scalar(n));
            return Ok(());
        }
        Value::Float(x) => {
            out.push_str(&scalar(x));
            return Ok(());
        }
        Value::Bool(b) => {
            out.push_str(&scalar(b));
            return Ok(());
        }
        Value::Str(s) => {
            out.push_str(&scalar(s));
            return Ok(());
        }
        Value::Unit => {
            out.push_str("null");
            return Ok(());
        }
        Value::Enum {
            variant, payload, ..
        } if variant == "None" && payload.is_empty() => {
            out.push_str("null");
            return Ok(());
        }
        Value::Enum {
            variant, payload, ..
        } if variant == "Some" && payload.len() == 1 => {
            return write(&payload[0], records, indent, out)
        }
        Value::Vec(items) => (
            '[',
            ']',
            items.borrow().iter().map(|v| (None, v.clone())).collect(),
        ),
        Value::Tuple(items) => ('[', ']', items.iter().map(|v| (None, v.clone())).collect()),
        Value::Struct { name, fields } => {
            let fields = fields.borrow();
            let keys: Vec<String> = match records.get(name.as_str()) {
                Some(record) => record.iter().map(|(k, _)| (*k).to_owned()).collect(),
                None => {
                    let mut keys: Vec<String> = fields.keys().cloned().collect();
                    keys.sort();
                    keys
                }
            };
            let entries = keys
                .into_iter()
                .filter_map(|k| fields.get(&k).cloned().map(|v| (Some(k), v)))
                .collect();
            ('{', '}', entries)
        }
        _ => return Err("value has no JSON form".into()),
    };
    out.push(open);
    let inner = indent.map(|n| n + 2);
    for (i, (key, item)) in entries.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if let Some(n) = inner {
            out.push('\n');
            out.push_str(&" ".repeat(n));
        }
        if let Some(key) = key {
            out.push_str(&scalar(key));
            out.push(':');
            if inner.is_some() {
                out.push(' ');
            }
        }
        write(item, records, inner, out)?;
    }
    if let (Some(n), false) = (indent, entries.is_empty()) {
        out.push('\n');
        out.push_str(&" ".repeat(n));
    }
    out.push(close);
    Ok(())
}

pub(crate) fn encode(value: &Value, records: &str, pretty: bool) -> Result<String, String> {
    let mut out = String::new();
    write(value, &schema(records), pretty.then_some(0), &mut out)?;
    Ok(out)
}

fn read(json: &Json, ty: &str, records: &HashMap<&str, Record<'_>>) -> Result<Value, String> {
    let ty = ty.trim();
    let bad = || format!("invalid type: expected {ty}, found {json}");
    let inner = |wrapper: &str| ty.strip_prefix(wrapper)?.strip_suffix('>');
    if let Some(item) = inner("Vec<") {
        let items = json.as_array().ok_or_else(bad)?;
        let items: Result<Vec<_>, _> = items.iter().map(|v| read(v, item, records)).collect();
        return Ok(Value::Vec(Rc::new(RefCell::new(items?))));
    }
    if let Some(item) = inner("Option<") {
        return if json.is_null() {
            Ok(Value::none())
        } else {
            read(json, item, records).map(Value::some)
        };
    }
    if let Some(record) = records.get(ty) {
        let object = json.as_object().ok_or_else(bad)?;
        let mut fields = HashMap::new();
        for (name, field) in record {
            let value = match object.get(*name) {
                Some(value) => read(value, field, records)?,
                None if field.starts_with("Option<") => Value::none(),
                None => return Err(format!("missing field `{name}`")),
            };
            fields.insert((*name).to_owned(), value);
        }
        return Ok(Value::Struct {
            name: ty.to_owned(),
            fields: Rc::new(RefCell::new(fields)),
        });
    }
    match ty {
        "string" | "String" | "str" => json.as_str().map(|s| Value::Str(s.to_owned())),
        "bool" => json.as_bool().map(Value::Bool),
        "f64" | "f32" | "float" => json.as_f64().map(Value::Float),
        _ => json.as_i64().map(Value::Int),
    }
    .ok_or_else(bad)
}

pub(crate) fn decode(text: &str, ty: &str, records: &str) -> Result<Value, String> {
    let json: Json = serde_json::from_str(text).map_err(|e| e.to_string())?;
    read(&json, ty, &schema(records))
}
