//! Reflection over Astra runtime values. Field names are sorted because the
//! runtime stores struct fields in a HashMap rather than declaration order.

use crate::error::RuntimeError;
use crate::value::Value;
use mikasa_syntax::ast::Span;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

fn list(items: Vec<Value>) -> Value {
    Value::Vec(Rc::new(RefCell::new(items)))
}

pub fn of(value: &Value) -> Value {
    let mut entries: Vec<(String, Value)> = match value {
        Value::Struct { fields, .. } => fields
            .borrow()
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        Value::Enum { payload, .. } => payload
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), v.clone()))
            .collect(),
        _ => Vec::new(),
    };
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let mut fields = HashMap::new();
    fields.insert("type_name".into(), Value::Str(value.type_name()));
    fields.insert(
        "fields".into(),
        list(
            entries
                .into_iter()
                .map(|(k, v)| Value::Tuple(vec![Value::Str(k), v]))
                .collect(),
        ),
    );
    Value::Struct {
        name: "Reflected".into(),
        fields: Rc::new(RefCell::new(fields)),
    }
}

pub fn call_method(
    recv: &Value,
    name: &str,
    args: &[Value],
    span: Span,
) -> Option<Result<Value, RuntimeError>> {
    if name == "reflect" {
        return Some(Ok(of(recv)));
    }
    if name == "to_value" {
        return Some(Ok(recv.clone()));
    }
    let Value::Struct { name: ty, fields } = recv else {
        return None;
    };
    if ty != "Reflected" {
        return None;
    }
    let borrowed = fields.borrow();
    let type_name = borrowed.get("type_name").cloned().unwrap_or(Value::Unit);
    let Some(Value::Vec(entries)) = borrowed.get("fields") else {
        return None;
    };
    let entries = entries.borrow();
    let pairs: Vec<(String, Value)> = entries
        .iter()
        .filter_map(|v| {
            if let Value::Tuple(vs) = v {
                if let [Value::Str(k), value] = vs.as_slice() {
                    return Some((k.clone(), value.clone()));
                }
            }
            None
        })
        .collect();
    let result = match name {
        "type_name" => type_name,
        "keys" => list(pairs.iter().map(|(k, _)| Value::Str(k.clone())).collect()),
        "values" => list(pairs.iter().map(|(_, v)| v.clone()).collect()),
        "fields" => list(entries.clone()),
        "len" => Value::Int(pairs.len() as i64),
        "is_empty" => Value::Bool(pairs.is_empty()),
        "show" => Value::Str(format!(
            "{}({})",
            type_name,
            pairs
                .iter()
                .map(|(k, v)| format!("{k}: {v}"))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        "field_name" => {
            let [Value::Int(index)] = args else {
                return Some(Err(RuntimeError::new(
                    "reflect.field_name expects one int",
                    span,
                )));
            };
            Value::Str(
                usize::try_from(*index)
                    .ok()
                    .and_then(|i| pairs.get(i))
                    .map(|(k, _)| k.clone())
                    .unwrap_or_default(),
            )
        }
        "field_type" => {
            let [Value::Str(key)] = args else {
                return Some(Err(RuntimeError::new(
                    "reflect.field_type expects one string",
                    span,
                )));
            };
            Value::Str(
                pairs
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.type_name())
                    .unwrap_or_default(),
            )
        }
        "get_int" | "get_bool" | "get_str" | "get_float" => {
            let [Value::Str(key), fallback] = args else {
                return Some(Err(RuntimeError::new(
                    format!("reflect.{name} expects a key and typed fallback"),
                    span,
                )));
            };
            let valid = |value: &Value| {
                matches!(
                    (name, value),
                    ("get_int", Value::Int(_))
                        | ("get_bool", Value::Bool(_))
                        | ("get_str", Value::Str(_))
                        | ("get_float", Value::Float(_))
                )
            };
            if !valid(fallback) {
                return Some(Err(RuntimeError::new(
                    format!("reflect.{name} fallback has wrong type"),
                    span,
                )));
            }
            pairs
                .iter()
                .find(|(k, v)| k == key && valid(v))
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| fallback.clone())
        }
        "get" | "has" => {
            let Some(Value::Str(key)) = args.first() else {
                return Some(Err(RuntimeError::new(
                    format!("reflect.{name} expects a string"),
                    span,
                )));
            };
            let found = pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
            if name == "has" {
                Value::Bool(found.is_some())
            } else {
                found.map(Value::some).unwrap_or_else(Value::none)
            }
        }
        _ => return None,
    };
    Some(Ok(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflects_struct_fields_in_stable_order() {
        let value = Value::Struct {
            name: "Point".into(),
            fields: Rc::new(RefCell::new(HashMap::from([
                ("y".into(), Value::Int(2)),
                ("x".into(), Value::Int(1)),
            ]))),
        };
        let reflected = of(&value);
        let span = Span::default();
        assert_eq!(
            call_method(&reflected, "type_name", &[], span)
                .unwrap()
                .unwrap(),
            Value::Str("Point".into())
        );
        assert_eq!(
            call_method(&reflected, "keys", &[], span)
                .unwrap()
                .unwrap()
                .to_string(),
            "[x, y]"
        );
        assert_eq!(
            call_method(&reflected, "get", &[Value::Str("x".into())], span)
                .unwrap()
                .unwrap(),
            Value::some(Value::Int(1))
        );
    }
}
