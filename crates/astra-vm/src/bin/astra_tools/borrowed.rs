//! Borrow unescaped strings and object keys from the active JSON batch.
//!
//! A sequence of key/value pairs costs one contiguous allocation per object,
//! instead of allocating sorted map nodes and copying every string. Lookup
//! walks backwards to preserve serde_json's last-key-wins behavior. A full
//! value is only materialized when it is actually emitted or an operation
//! needs canonical object ordering.
use super::{select, Failure, Op, Output, ResultRow};
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Number, Value};
use std::{borrow::Cow, fmt};

pub(super) enum Borrowed<'a> {
    Null,
    Bool(bool),
    Number(Number),
    String(Cow<'a, str>),
    Array(Vec<Borrowed<'a>>),
    Object(Vec<(Cow<'a, str>, Borrowed<'a>)>),
}

pub(super) struct BorrowedString<'a>(pub(super) Cow<'a, str>);

struct StringVisitor;

impl<'de> Visitor<'de> for StringVisitor {
    type Value = BorrowedString<'de>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON string")
    }

    fn visit_borrowed_str<E: de::Error>(self, value: &'de str) -> Result<Self::Value, E> {
        Ok(BorrowedString(Cow::Borrowed(value)))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(BorrowedString(Cow::Owned(value.into())))
    }

    fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
        Ok(BorrowedString(Cow::Owned(value)))
    }
}

impl<'de> Deserialize<'de> for BorrowedString<'de> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_str(StringVisitor)
    }
}

struct ValueVisitor;

impl<'de> Visitor<'de> for ValueVisitor {
    type Value = Borrowed<'de>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
        Ok(Borrowed::Null)
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Self::Value, E> {
        Ok(Borrowed::Bool(value))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
        Ok(Borrowed::Number(value.into()))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
        Ok(Borrowed::Number(value.into()))
    }

    fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
        Number::from_f64(value)
            .map(Borrowed::Number)
            .ok_or_else(|| E::custom("non-finite JSON number"))
    }

    fn visit_borrowed_str<E: de::Error>(self, value: &'de str) -> Result<Self::Value, E> {
        Ok(Borrowed::String(Cow::Borrowed(value)))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
        Ok(Borrowed::String(Cow::Owned(value.into())))
    }

    fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
        Ok(Borrowed::String(Cow::Owned(value)))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut values = Vec::new();
        while let Some(value) = seq.next_element()? {
            values.push(value);
        }
        Ok(Borrowed::Array(values))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut fields = Vec::new();
        while let Some((BorrowedString(key), value)) = map.next_entry()? {
            fields.push((key, value));
        }
        Ok(Borrowed::Object(fields))
    }
}

impl<'de> Deserialize<'de> for Borrowed<'de> {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_any(ValueVisitor)
    }
}

impl Borrowed<'_> {
    fn to_value(&self) -> Value {
        match self {
            Self::Null => Value::Null,
            Self::Bool(b) => Value::Bool(*b),
            Self::Number(n) => Value::Number(n.clone()),
            Self::String(s) => Value::String(s.to_string()),
            Self::Array(values) => Value::Array(values.iter().map(Self::to_value).collect()),
            Self::Object(fields) => Value::Object(
                fields
                    .iter()
                    .map(|(key, value)| (key.to_string(), value.to_value()))
                    .collect(),
            ),
        }
    }

    // For filters consuming only a few paths, avoid materializing unrelated
    // strings and children. The generic Value evaluator still owns object
    // iteration/order, duplicate-key lengths, and complex result serialization.
    pub(super) fn select(
        &self,
        ops: &[Op],
        sink: &mut dyn FnMut(Output<'_>) -> ResultRow,
    ) -> ResultRow {
        let Some((op, tail)) = ops.split_first() else {
            return match self {
                Self::String(s) => sink(Output::String(s)),
                _ => sink(Output::Value(&self.to_value())),
            };
        };
        let null = Self::Null;
        match op {
            Op::Key(key) => match self {
                Self::Object(fields) => fields
                    .iter()
                    .rev()
                    .find_map(|(name, value)| (name == key).then_some(value))
                    .unwrap_or(&null)
                    .select(tail, sink),
                Self::Null => self.select(tail, sink),
                _ => Err(Failure::Filter("field selection expects an object")),
            },
            Op::Index(index) => match self {
                Self::Array(values) => {
                    let offset = usize::try_from(index.unsigned_abs()).ok();
                    let offset = if *index < 0 {
                        offset.and_then(|i| values.len().checked_sub(i))
                    } else {
                        offset
                    };
                    offset
                        .and_then(|i| values.get(i))
                        .unwrap_or(&null)
                        .select(tail, sink)
                }
                Self::Null => self.select(tail, sink),
                _ => Err(Failure::Filter("index selection expects an array")),
            },
            Op::Each => match self {
                Self::Array(values) => values.iter().try_for_each(|v| v.select(tail, sink)),
                Self::Object(_) => select(&self.to_value(), ops, sink),
                _ => Err(Failure::Filter("iteration expects an array or object")),
            },
            Op::SelectEq(steps, expected, negate) => {
                let mut selected = false;
                self.select(steps, &mut |value| {
                    selected = value.equals(expected) != *negate;
                    Ok(())
                })?;
                if selected {
                    self.select(tail, sink)
                } else {
                    Ok(())
                }
            }
            Op::Length => {
                let count = match self {
                    Self::Null => 0,
                    Self::String(s) => s.chars().count(),
                    Self::Array(values) => values.len(),
                    Self::Object(_) => return select(&self.to_value(), ops, sink),
                    _ => {
                        return Err(Failure::Filter(
                            "length expects null, a string, array or object",
                        ))
                    }
                };
                select(&Value::from(count), tail, sink)
            }
        }
    }
}
