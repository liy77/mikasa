#[path = "../../../../std/native_schema.rs"]
#[allow(dead_code)]
mod core;
use core::{Schema, SchemaResult};
use std::collections::BTreeMap;

#[derive(Default)]
pub(crate) struct SchemaState {
    next: i64,
    schemas: BTreeMap<i64, Schema>,
    results: BTreeMap<i64, SchemaResult>,
}
impl SchemaState {
    fn id(&mut self) -> Option<i64> {
        if self.schemas.len() + self.results.len() >= 64 {
            return None;
        }
        self.next = self.next.checked_add(1)?;
        Some(self.next)
    }
    pub(crate) fn invoke(
        &mut self,
        op: i64,
        [a, b, c, d]: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        let range = |offset: i64, count: i64| -> Option<std::ops::Range<usize>> {
            let o = usize::try_from(offset).ok()?;
            let n = usize::try_from(count).ok()?;
            let end = o.checked_add(n)?;
            (end <= bank.len()).then_some(o..end)
        };
        match op {
            1140 => {
                let Some(r) = range(a, b) else { return Ok(-1) };
                let Ok(text) = std::str::from_utf8(&bank[r]) else {
                    return Ok(-10);
                };
                let schema = Schema::fromSpec(text);
                if !schema.valid() {
                    return Ok(-3);
                }
                let Some(id) = self.id() else { return Ok(-9) };
                self.schemas.insert(id, schema);
                Ok(id)
            }
            1141 => {
                let Some(r) = range(b, c) else { return Ok(-1) };
                let Ok(text) = std::str::from_utf8(&bank[r]) else {
                    return Ok(-10);
                };
                let result = if let Some(schema) = self.schemas.get(&a) {
                    schema.safeParse(text)
                } else {
                    SchemaResult::error("", "invalid or closed schema")
                };
                let Some(id) = self.id() else { return Ok(-9) };
                self.results.insert(id, result);
                Ok(id)
            }
            1142 => Ok(self.results.get(&a).map_or(-7, |r| i64::from(r.ok()))),
            1143 | 1144 => {
                let Some(result) = self.results.get(&a) else {
                    return Ok(-7);
                };
                let text = match b {
                    0 => result.data(),
                    1 => result.path(),
                    2 => result.message(),
                    _ => return Ok(-1),
                };
                if op == 1143 {
                    return Ok(text.len() as i64);
                }
                let Some(r) = range(c, d) else { return Ok(-1) };
                if text.len() > r.len() {
                    return Ok(-6);
                }
                bank[r.start..r.start + text.len()].copy_from_slice(text.as_bytes());
                Ok(text.len() as i64)
            }
            1145 => {
                if self.schemas.remove(&a).is_some() || self.results.remove(&a).is_some() {
                    Ok(0)
                } else {
                    Ok(-7)
                }
            }
            1146 => Ok(i64::from(self.schemas.contains_key(&a))),
            _ => Err("schema: unknown opcode".into()),
        }
    }
}
