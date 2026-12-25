//! Allocation-free root projection for newline-delimited object streams.
//!
//! A filter starting with object-key selections (and optional predicates on
//! other keys) does not need an entire object tree. Keep a bounded set of
//! requested fields inline and fully validate all other JSON values with a
//! recursive visitor. No custom shortcuts for expected benchmark data.
use super::borrowed::{Borrowed, BorrowedString};
use super::{Failure, Op, Output, ResultRow};
use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::fmt;

const MAX_KEYS: usize = 8;

pub(super) struct Projection<'q> {
    keys: Vec<&'q str>,
}

impl<'q> Projection<'q> {
    pub(super) fn for_ops(ops: &'q [Op]) -> Option<Self> {
        let mut keys = Vec::new();
        for op in ops {
            let (key, terminal) = match op {
                Op::SelectEq(path, _, _) => match path.first()? {
                    Op::Key(key) => (key, false),
                    _ => return None,
                },
                Op::Key(key) => (key, true),
                _ => return None,
            };
            if !keys.contains(&key.as_str()) {
                if keys.len() == MAX_KEYS {
                    return None;
                }
                keys.push(key.as_str());
            }
            if terminal {
                return Some(Self { keys });
            }
        }
        // After predicates the complete original object might be the output.
        None
    }

    pub(super) fn parse<'de>(&self, line: &'de [u8]) -> serde_json::Result<Projected<'de>> {
        let mut deserializer = serde_json::Deserializer::from_slice(line);
        let result = self.deserialize(&mut deserializer)?;
        deserializer.end()?;
        Ok(result)
    }

    pub(super) fn select(
        &self,
        row: &Projected<'_>,
        ops: &[Op],
        sink: &mut dyn FnMut(Output<'_>) -> ResultRow,
    ) -> ResultRow {
        let null = Borrowed::Null;
        let child = |key: &str| {
            self.keys
                .iter()
                .position(|candidate| *candidate == key)
                .and_then(|idx| row.values[idx].as_ref())
                .unwrap_or(&null)
        };
        for (idx, op) in ops.iter().enumerate() {
            match op {
                Op::SelectEq(path, expected, negate) => {
                    let Some((Op::Key(key), tail)) = path.split_first() else {
                        return Err(Failure::Filter("invalid object projection"));
                    };
                    let mut selected = false;
                    child(key).select(tail, &mut |value| {
                        selected = value.equals(expected) != *negate;
                        Ok(())
                    })?;
                    if !selected {
                        return Ok(());
                    }
                }
                Op::Key(key) => {
                    // This is the first non-predicate operation at the root.
                    // The remaining instructions operate on its chosen child.
                    return child(key).select(&ops[idx + 1..], sink);
                }
                _ => return Err(Failure::Filter("invalid object projection")),
            }
        }
        Err(Failure::Filter("incomplete object projection"))
    }
}

pub(super) struct Projected<'a> {
    values: [Option<Borrowed<'a>>; MAX_KEYS],
}

impl<'de> DeserializeSeed<'de> for &Projection<'_> {
    type Value = Projected<'de>;

    fn deserialize<D: Deserializer<'de>>(self, de: D) -> Result<Self::Value, D::Error> {
        de.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for &Projection<'_> {
    type Value = Projected<'de>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut values = std::array::from_fn(|_| None);
        while let Some(BorrowedString(key)) = map.next_key()? {
            if let Some(idx) = self.keys.iter().position(|candidate| *candidate == key) {
                // The last duplicate key wins, just as it does in Value.
                values[idx] = Some(map.next_value()?);
            } else {
                map.next_value::<Validate>()?;
            }
        }
        Ok(Projected { values })
    }
}

// IgnoredAny is deliberately not used: it can skip validating the actual
// Unicode contents of strings. Visit every scalar and nested collection with
// the same serde parser as the full Value path, without keeping allocations.
struct Validate;

impl<'de> Deserialize<'de> for Validate {
    fn deserialize<D: Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        de.deserialize_any(Self)
    }
}

impl<'de> Visitor<'de> for Validate {
    type Value = Self;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }
    fn visit_unit<E: de::Error>(self) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_f64<E: de::Error>(self, n: f64) -> Result<Self, E> {
        if n.is_finite() {
            Ok(self)
        } else {
            Err(E::custom("non-finite JSON number"))
        }
    }
    fn visit_str<E: de::Error>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self, A::Error> {
        while seq.next_element::<Self>()?.is_some() {}
        Ok(self)
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self, A::Error> {
        while map.next_entry::<BorrowedString, Self>()?.is_some() {}
        Ok(self)
    }
}
