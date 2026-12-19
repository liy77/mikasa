//! Astra adapter for the same bounded functions emitted into the Rust stdlib.

use crate::{error::RuntimeError, text_data, value::Value};
use mikasa_syntax::ast::Span;
use std::{cell::RefCell, rc::Rc};

pub(crate) fn dispatch(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    let result = match (name, args) {
        ("scalar_count", [Value::Str(input)]) => text_data::scalar_count(input).map(Value::Int),
        ("scalar_slice", [Value::Str(input), Value::Int(start), Value::Int(end)]) => {
            text_data::scalar_slice(input, *start, *end).map(Value::Str)
        }
        ("utf8_to_bytes", [Value::Str(input)]) => text_data::utf8_to_bytes(input).map(vector),
        ("utf8_from_bytes", [Value::Vec(items)]) => ints(items, text_data::MAX_TEXT_BYTES, "byte")
            .and_then(text_data::utf8_from_bytes)
            .map(Value::Str),
        ("stable_unique_ints", [Value::Vec(items)]) => ints(items, text_data::MAX_ITEMS, "integer")
            .and_then(text_data::stable_unique_ints)
            .map(vector),
        _ => {
            return Err(RuntimeError::new(
                format!("text_data::{name}: unknown function or invalid arguments"),
                span,
            ));
        }
    };
    Ok(match result {
        Ok(value) => Value::ok(value),
        Err(error) => Value::err(Value::Str(error)),
    })
}

fn ints(items: &RefCell<Vec<Value>>, limit: usize, item: &str) -> Result<Vec<i64>, String> {
    let items = items
        .try_borrow()
        .map_err(|_| "text_data: vector is in use")?;
    // Refuse before cloning or allocating a second vector.
    if items.len() > limit {
        return Err(format!("text_data: {item} vector exceeds {limit} items"));
    }
    items
        .iter()
        .map(|value| match value {
            Value::Int(value) => Ok(*value),
            _ => Err("text_data: vector elements must be integers".to_owned()),
        })
        .collect()
}

fn vector(items: Vec<i64>) -> Value {
    Value::Vec(Rc::new(RefCell::new(
        items.into_iter().map(Value::Int).collect(),
    )))
}
