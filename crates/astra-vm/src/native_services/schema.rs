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
                let schema = Schema::from_spec(text);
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
                    schema.safe_parse(text)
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
            1148 => {
                let Some(s) = self.schemas.get(&a) else {
                    return Ok(-7);
                };
                Ok(match b {
                    0 => s.min_length(c),
                    1 => s.max_length(c),
                    2 => s.min(c),
                    3 => s.max(c),
                    4 => s.optional(),
                    _ => -1,
                })
            }
            1149 => {
                if a == b {
                    return Ok(-3);
                }
                let Some(child) = self.schemas.remove(&b) else {
                    return Ok(-7);
                };
                let Some(parent) = self.schemas.get(&a) else {
                    return Ok(-7);
                };
                let Some(r) = range(c, d) else { return Ok(-1) };
                let Ok(name) = std::str::from_utf8(&bank[r]) else {
                    return Ok(-10);
                };
                Ok(parent.field(name, child))
            }
            1150 => {
                let Some(child) = self.schemas.remove(&a) else {
                    return Ok(-7);
                };
                let schema = Schema::array_of(child);
                if !schema.valid() {
                    return Ok(-3);
                }
                let Some(id) = self.id() else { return Ok(-9) };
                self.schemas.insert(id, schema);
                Ok(id)
            }
            1151 => {
                let Some(s) = self.schemas.get(&a) else {
                    return Ok(-7);
                };
                let Some(r) = range(b, c) else { return Ok(-1) };
                let Ok(text) = std::str::from_utf8(&bank[r]) else {
                    return Ok(-10);
                };
                Ok(if d == 0 {
                    s.default_json(text)
                } else if d == 1 {
                    s.unknown(text)
                } else {
                    -1
                })
            }
            1152 => {
                let result = if self.schemas.contains_key(&a) {
                    SchemaResult::error("", "JSON exceeds 32768 bytes")
                } else {
                    SchemaResult::error("", "invalid or closed schema")
                };
                let Some(id) = self.id() else { return Ok(-9) };
                self.results.insert(id, result);
                Ok(id)
            }
            _ => Err("schema: unknown opcode".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn register(state: &mut SchemaState, bank: &mut [u8], spec: &str) -> i64 {
        bank[..spec.len()].copy_from_slice(spec.as_bytes());
        state
            .invoke(1140, [0, spec.len() as i64, 0, 0], bank)
            .unwrap()
    }
    #[test]
    fn handles_are_bounded_and_builder_children_consumed() {
        let mut state = SchemaState::default();
        let mut bank = vec![0; 65536];
        let parent = register(&mut state, &mut bank, r#"{"type":"object","fields":{}}"#);
        let child = register(&mut state, &mut bank, r#"{"type":"string"}"#);
        bank[0] = b'x';
        assert_eq!(
            state
                .invoke(1149, [parent, child, 0, 1], &mut bank)
                .unwrap(),
            0
        );
        assert_eq!(state.invoke(1146, [child, 0, 0, 0], &mut bank).unwrap(), 0);
        assert_eq!(
            state
                .invoke(1149, [parent, parent, 0, 1], &mut bank)
                .unwrap(),
            -3
        );
        assert_eq!(state.invoke(1146, [parent, 0, 0, 0], &mut bank).unwrap(), 1);
        let next = register(&mut state, &mut bank, r#"{"type":"boolean"}"#);
        let array = state.invoke(1150, [next, 0, 0, 0], &mut bank).unwrap();
        assert!(array > next);
        assert_eq!(state.invoke(1146, [next, 0, 0, 0], &mut bank).unwrap(), 0);
        let oversized = state.invoke(1152, [parent, 0, 0, 0], &mut bank).unwrap();
        assert_eq!(
            state.invoke(1142, [oversized, 0, 0, 0], &mut bank).unwrap(),
            0
        );
        assert_eq!(
            state.invoke(1145, [oversized, 0, 0, 0], &mut bank).unwrap(),
            0
        );
        for _ in 0..62 {
            assert!(register(&mut state, &mut bank, r#"{"type":"boolean"}"#) > 0);
        }
        assert_eq!(register(&mut state, &mut bank, r#"{"type":"boolean"}"#), -9);
        assert_eq!(state.invoke(1145, [array, 0, 0, 0], &mut bank).unwrap(), 0);
        assert!(register(&mut state, &mut bank, r#"{"type":"boolean"}"#) > 0);
    }
}
