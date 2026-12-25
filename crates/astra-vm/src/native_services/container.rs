// Bounded plan registry; never invokes an engine. All text comes from checked
// guest bank offsets, and output is written only after complete validation.
#[path = "../../../../std/container_metrics.rs"]
mod metrics;
#[path = "../../../../std/container_plan.rs"]
mod shared;
use shared::{Plan, Spec, BAD_HANDLE, INVALID, LIMIT};
use std::collections::BTreeMap;
const CAPACITY: i64 = -6;
const MAX_PLANS: usize = 64;
#[derive(Default)]
pub(super) struct Plans {
    next: i64,
    plans: BTreeMap<i64, Plan>,
}
fn bytes(bank: &[u8], offset: i64, len: i64) -> Result<&[u8], i64> {
    let start = usize::try_from(offset).map_err(|_| INVALID)?;
    let len = usize::try_from(len).map_err(|_| INVALID)?;
    let end = start.checked_add(len).ok_or(INVALID)?;
    bank.get(start..end).ok_or(INVALID)
}
fn text(bank: &[u8], offset: i64, len: i64) -> Result<&str, i64> {
    if len > 65_536 {
        return Err(LIMIT);
    }
    std::str::from_utf8(bytes(bank, offset, len)?).map_err(|_| INVALID)
}
fn out(bank: &mut [u8], offset: i64, cap: i64, value: &[u8]) -> Result<i64, i64> {
    let start = usize::try_from(offset).map_err(|_| INVALID)?;
    let cap = usize::try_from(cap).map_err(|_| INVALID)?;
    let end = start.checked_add(cap).ok_or(INVALID)?;
    let target = bank.get_mut(start..end).ok_or(INVALID)?;
    if value.len() > target.len() {
        return Err(CAPACITY);
    }
    target[..value.len()].copy_from_slice(value);
    Ok(value.len() as i64)
}
impl Plans {
    fn create(&mut self, spec: Spec) -> Result<i64, i64> {
        if self.plans.len() >= MAX_PLANS {
            return Err(LIMIT);
        }
        self.next = self.next.checked_add(1).ok_or(LIMIT)?;
        self.plans.insert(self.next, Plan::new(spec));
        Ok(self.next)
    }
    fn get(&self, h: i64) -> Result<&Plan, i64> {
        self.plans.get(&h).ok_or(BAD_HANDLE)
    }
    fn get_mut(&mut self, h: i64) -> Result<&mut Plan, i64> {
        self.plans.get_mut(&h).ok_or(BAD_HANDLE)
    }
    fn operation(&mut self, op: i64, [a, b, c, d]: [i64; 4], bank: &mut [u8]) -> Result<i64, i64> {
        match op {
            1500 => self.create(Spec::new(text(bank, a, b)?, text(bank, c, d)?)?),
            1501 if [b, c, d] == [0; 3] => Ok(self.get(a)?.status()),
            1502 => Ok(self.get_mut(a)?.number(b, c, d)),
            1503 => Ok(self.get_mut(a)?.text(b, text(bank, c, d)?)),
            1504 if d == 32 => {
                let desc = bytes(bank, c, 32)?;
                let word =
                    |i: usize| i64::from_le_bytes(desc[i * 8..i * 8 + 8].try_into().unwrap());
                let left = text(bank, word(0), word(1))?;
                let right = text(bank, word(2), word(3))?;
                Ok(self.get_mut(a)?.pair(b, left, right))
            }
            1505 if [b, c, d] == [0; 3] => Ok(self.get(a)?.argv()?.len() as i64),
            1506 => {
                let args = self.get(a)?.argv()?;
                let index = usize::try_from(b).map_err(|_| INVALID)?;
                out(bank, c, d, args.get(index).ok_or(INVALID)?.as_bytes())
            }
            1507 if d == 0 => {
                let manifest = self.get(a)?.argv()?.join("\0");
                out(bank, b, c, manifest.as_bytes())
            }
            1508 if [b, c, d] == [0; 3] => {
                self.plans.remove(&a).ok_or(BAD_HANDLE)?;
                Ok(0)
            }
            1509 if [c, d] == [0; 2] => self.create(Spec::from_json(text(bank, a, b)?)?),
            1510 if [c, d] == [0; 2] && matches!(b, INVALID | LIMIT) => {
                Ok(self.get_mut(a)?.poison(b))
            }
            1511 | 1512 if d == 72 => {
                let json = text(bank, a, b)?;
                let fields = if op == 1511 {
                    metrics::stats(json)?
                } else {
                    metrics::inspect(json)?
                };
                let mut encoded = [0u8; 72];
                for (i, v) in fields.iter().enumerate() {
                    encoded[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
                }
                out(bank, c, d, &encoded)
            }
            _ => Err(INVALID),
        }
    }
    pub(super) fn invoke(&mut self, op: i64, args: [i64; 4], bank: &mut [u8]) -> i64 {
        self.operation(op, args, bank).unwrap_or_else(|code| code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_bank_and_closed_handles() {
        let mut bank = vec![0u8; 256];
        let mut p = Plans::default();
        bank[..6].copy_from_slice(b"alpine");
        bank[10..14].copy_from_slice(b"name");
        let handle = p.invoke(1500, [0, 6, 10, 4], &mut bank);
        assert!(handle > 0);
        bank[100..].fill(0xaa);
        assert_eq!(p.invoke(1507, [handle, 100, 1, 0], &mut bank), CAPACITY);
        assert_eq!(bank[100], 0xaa);
        assert_eq!(
            p.invoke(1507, [handle, i64::MAX, 100, 0], &mut bank),
            INVALID
        );
        assert_eq!(p.invoke(1508, [handle, 0, 0, 0], &mut bank), 0);
        assert_eq!(p.invoke(1505, [handle, 0, 0, 0], &mut bank), BAD_HANDLE);
    }
}
