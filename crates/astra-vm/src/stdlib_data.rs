// VM adapters for the shared, bounded pure data libraries.
use crate::{error::RuntimeError, value::Value};
use mikasa_syntax::ast::Span;
use std::{cell::RefCell, rc::Rc};

#[path = "../../../std/csv_text.rs"]
pub(crate) mod csv_text;
#[path = "../../../std/json_checked.rs"]
pub(crate) mod json_checked;

fn result<T>(value: Result<T, String>, convert: impl FnOnce(T) -> Value) -> Value {
    match value {
        Ok(value) => Value::ok(convert(value)),
        Err(error) => Value::err(Value::Str(error)),
    }
}

fn vector<T>(values: Vec<T>, convert: impl FnMut(T) -> Value) -> Value {
    Value::Vec(Rc::new(RefCell::new(
        values.into_iter().map(convert).collect(),
    )))
}

/// None here means the legacy dispatcher owns the name.
pub(super) fn json(name: &str, args: &[Value], span: Span) -> Option<Result<Value, RuntimeError>> {
    use json_checked as checked;
    let invalid = || {
        Err(RuntimeError::new(
            format!("json::{name}: wrong arguments"),
            span,
        ))
    };
    Some(match name {
        "decode" => match args {
            [Value::Str(text)] => Ok(result(checked::decode(text), Value::JsonDocument)),
            _ => invalid(),
        },
        "lookup" => match args {
            [Value::JsonDocument(doc), Value::Str(pointer)] => {
                Ok(result(checked::lookup(doc, pointer), |option| {
                    option.map_or_else(Value::none, |node| Value::some(Value::JsonDocument(node)))
                }))
            }
            _ => invalid(),
        },
        "kind" | "as_int" | "as_float" | "as_bool" | "as_string" | "encode" | "object_keys"
        | "array_len" => match args {
            [Value::JsonDocument(doc)] => Ok(match name {
                "kind" => Value::Str(checked::kind(doc)),
                "as_int" => result(checked::as_int(doc), Value::Int),
                "as_float" => result(checked::as_float(doc), Value::Float),
                "as_bool" => result(checked::as_bool(doc), Value::Bool),
                "as_string" => result(checked::as_string(doc), Value::Str),
                "object_keys" => result(checked::object_keys(doc), |keys| vector(keys, Value::Str)),
                "array_len" => result(checked::array_len(doc), Value::Int),
                _ => Value::Str(checked::encode(doc)),
            }),
            _ => invalid(),
        },
        _ => return None,
    })
}

pub(super) fn csv(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    match (name, args) {
        ("normalize", [Value::Str(text)]) => Ok(result(csv_text::normalize(text), Value::Str)),
        ("parse", [Value::Str(text)]) => Ok(result(csv_text::parse(text), |rows| {
            vector(rows, |row| vector(row, Value::Str))
        })),
        ("stringify", [Value::Vec(rows)]) => Ok(result(
            collect_rows(rows).and_then(|rows| csv_text::stringify(&rows)),
            Value::Str,
        )),
        _ => Err(RuntimeError::new(
            format!("csv_text::{name}: unknown function or wrong arguments"),
            span,
        )),
    }
}

fn collect_rows(rows: &RefCell<Vec<Value>>) -> Result<Vec<Vec<String>>, String> {
    let rows = rows.try_borrow().map_err(|_| "csv_type")?;
    if rows.len() > csv_text::CSV_ROW_LIMIT {
        return Err("csv_limit".into());
    }
    let mut fields = csv_text::CSV_FIELD_LIMIT;
    let mut bytes = csv_text::CSV_TEXT_LIMIT;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows.iter() {
        let Value::Vec(row) = row else {
            return Err("csv_type".into());
        };
        let row = row.try_borrow().map_err(|_| "csv_type")?;
        fields = fields.checked_sub(row.len()).ok_or("csv_limit")?;
        let mut record = Vec::with_capacity(row.len());
        for field in row.iter() {
            let Value::Str(field) = field else {
                return Err("csv_type".into());
            };
            bytes = bytes.checked_sub(field.len()).ok_or("csv_limit")?;
            record.push(field.clone());
        }
        out.push(record);
    }
    Ok(out)
}
