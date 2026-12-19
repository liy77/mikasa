use crate::{error::RuntimeError, value::Value};
use mikasa_syntax::{
    ast::Span,
    program::{ImportKind, Item},
};
use std::{cell::RefCell, fmt, rc::Rc};

#[path = "../../../std/pqc.rs"]
pub(crate) mod provider;

pub const MODULE: &str = "pqc";
pub const SOURCE_ONLY: &str = "pqc requires ordinary source execution (no Astra artifacts)";

#[derive(Clone)]
pub enum PqcValue {
    Private(Rc<provider::PrivateKey>),
    Public(Rc<provider::PublicKey>),
    Secret(Rc<provider::SharedSecret>),
}

impl PqcValue {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Private(_) => "pqc::PrivateKey",
            Self::Public(_) => "pqc::PublicKey",
            Self::Secret(_) => "pqc::SharedSecret",
        }
    }
}

impl fmt::Debug for PqcValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for PqcValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{}: opaque>", self.type_name())
    }
}

pub(crate) fn is_module(spelling: &str) -> bool {
    spelling.trim_matches(['\'', '"']) == MODULE
}

pub(crate) fn imports(items: &[Item]) -> bool {
    items.iter().any(|item| match item {
        Item::Import { path, kind, .. } => !matches!(kind, ImportKind::File) && is_module(path),
        Item::Impl { items, .. } | Item::Trait { items, .. } => imports(items),
        _ => false,
    })
}

pub(crate) fn supported_import(kind: &ImportKind) -> bool {
    matches!(kind, ImportKind::Items(names) if !names.is_empty() && names.iter().all(|name| {
        matches!(name.as_str(), "keygen" | "public_key" | "export_public_key" | "import_public_key"
            | "encapsulate" | "decapsulate" | "derive_key_bytes")
    }))
}

fn result<T>(out: Result<T, String>, map: impl FnOnce(T) -> Value) -> Value {
    match out {
        Ok(value) => Value::ok(map(value)),
        Err(error) => Value::err(Value::Str(error)),
    }
}

fn wire(value: &[Value], len: usize, error: &str) -> Result<Vec<i64>, String> {
    // The exact fixed wire size is checked before allocating/converting any
    // elements. A vector of arbitrary dynamic values is not a byte buffer.
    if value.len() != len {
        return Err(error.to_owned());
    }
    value
        .iter()
        .map(|value| match value {
            Value::Int(byte) if u8::try_from(*byte).is_ok() => Ok(*byte),
            _ => Err(error.to_owned()),
        })
        .collect()
}

fn bytes(values: Vec<i64>) -> Value {
    Value::Vec(Rc::new(RefCell::new(
        values.into_iter().map(Value::Int).collect(),
    )))
}

pub(crate) fn dispatch(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    use PqcValue::{Private, Public, Secret};
    use Value::{Pqc, Str, Vec as Vector};
    let out = match (name, args) {
        ("keygen", []) => result(provider::keygen(), |key| Pqc(Private(Rc::new(key)))),
        ("public_key", [Pqc(Private(key))]) => result(provider::public_key(key), |value| {
            Pqc(Public(Rc::new(value)))
        }),
        ("export_public_key", [Pqc(Public(key))]) => {
            result(provider::export_public_key(key), bytes)
        }
        ("import_public_key", [Vector(wire_values)]) => {
            let wire_values = wire_values
                .try_borrow()
                .map_err(|_| RuntimeError::new("pqc wire bytes already borrowed", span))?;
            result(
                wire(
                    &wire_values,
                    provider::PUBLIC_KEY_BYTES,
                    "pqc_invalid_public_key",
                )
                .and_then(provider::import_public_key),
                |key| Pqc(Public(Rc::new(key))),
            )
        }
        ("encapsulate", [Pqc(Public(key))]) => {
            result(provider::encapsulate(key), |(ciphertext, secret)| {
                Value::Tuple(vec![bytes(ciphertext), Pqc(Secret(Rc::new(secret)))])
            })
        }
        ("decapsulate", [Pqc(Private(key)), Vector(wire_values)]) => {
            let wire_values = wire_values
                .try_borrow()
                .map_err(|_| RuntimeError::new("pqc wire bytes already borrowed", span))?;
            result(
                wire(
                    &wire_values,
                    provider::CIPHERTEXT_BYTES,
                    "pqc_invalid_ciphertext",
                )
                .and_then(|ciphertext| provider::decapsulate(key, ciphertext)),
                |secret| Pqc(Secret(Rc::new(secret))),
            )
        }
        ("derive_key_bytes", [Pqc(Secret(secret)), Str(context)]) => {
            result(provider::derive_key_bytes(secret, context), |derived| {
                // The final VM vector is caller-managed; wipe the intermediate
                // provider output buffer used to marshal it.
                let derived = zeroize::Zeroizing::new(derived);
                Vector(Rc::new(RefCell::new(
                    derived.iter().copied().map(Value::Int).collect(),
                )))
            })
        }
        _ => {
            return Err(RuntimeError::new(
                "pqc call expects the documented opaque handle or wire byte arguments",
                span,
            ))
        }
    };
    Ok(out)
}
