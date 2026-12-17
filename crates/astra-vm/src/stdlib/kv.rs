use crate::{error::RuntimeError, value::Value};
use mikasa_syntax::ast::Span;

#[path = "../../../../std/kv_store.rs"]
mod store;

pub(super) fn dispatch(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    let opt =
        |value: Option<String>| value.map_or_else(Value::none, |s| Value::some(Value::Str(s)));
    let result = match (name, args) {
        ("get", [Value::Str(p), Value::Str(k)]) => store::get(p, k).map(opt),
        ("put", [Value::Str(p), Value::Str(k), Value::Str(v)]) => store::put(p, k, v).map(opt),
        ("delete", [Value::Str(p), Value::Str(k)]) => store::delete(p, k).map(opt),
        ("put_many", [Value::Str(p), Value::Vec(records)]) => {
            let records = records.borrow();
            let mut items = Vec::new();
            let mut bytes = 0;
            for record in records.iter() {
                if let Value::Tuple(pair) = record {
                    if let [Value::Str(k), Value::Str(v)] = pair.as_slice() {
                        if items.len() >= store::MAX_ENTRIES
                            || k.len() > store::MAX_KEY
                            || v.len() > store::MAX_VALUE
                            || k.len() + v.len() + 8 > store::MAX_DB - bytes
                        {
                            return Ok(Value::err(Value::Str(
                                "kv batch exceeds input limits".into(),
                            )));
                        }
                        bytes += k.len() + v.len() + 8;
                        items.push((k.clone(), v.clone()));
                        continue;
                    }
                }
                return Err(RuntimeError::new(
                    "kv::put_many expects (string, string) pairs",
                    span,
                ));
            }
            store::put_many(p, items).map(|()| Value::Unit)
        }
        ("compare_exchange", [Value::Str(p), Value::Str(k), Value::Str(old), Value::Str(v)]) => {
            store::compare_exchange(p, k, old, v).map(Value::Bool)
        }
        _ => {
            return Err(RuntimeError::new(
                format!("invalid kv::{name} arguments"),
                span,
            ))
        }
    };
    Ok(match result {
        Ok(value) => Value::ok(value),
        Err(err) => Value::err(Value::Str(err)),
    })
}
