//! Managed regions in the upper half of the existing byte bank.
//! IDs are monotonic and never reused; copied object values refer to the same
//! allocation and freeing any copy invalidates all copies.
use super::BANK_SIZE;
use std::{collections::BTreeMap, ops::Range};

const START: usize = BANK_SIZE / 2;
const MAX_LIVE: usize = 4096;
#[derive(Default)]
pub(super) struct Buffers {
    next: i64,
    ranges: BTreeMap<i64, Range<usize>>,
}
impl Buffers {
    fn allocation(&self, id: i64) -> Result<&Range<usize>, String> {
        self.ranges
            .get(&id)
            .ok_or_else(|| "Buffer: invalid or freed handle".into())
    }

    pub(super) fn invoke(
        &mut self,
        op: i64,
        [a, b, c, _]: [i64; 4],
        bank: &mut [u8],
    ) -> Result<i64, String> {
        match op {
            750 => {
                let size = usize::try_from(a).map_err(|_| "Buffer: negative size")?;
                if size > BANK_SIZE - START || self.ranges.len() >= MAX_LIVE {
                    return Err("Buffer: allocation exceeds managed pool limit".into());
                }
                let mut regions: Vec<_> = self
                    .ranges
                    .values()
                    .filter(|r| !r.is_empty())
                    .cloned()
                    .collect();
                regions.sort_unstable_by_key(|r| r.start);
                let mut start = START;
                for region in regions {
                    if region.start - start >= size {
                        break;
                    }
                    start = region.end;
                }
                let end = start
                    .checked_add(size)
                    .filter(|end| *end <= BANK_SIZE)
                    .ok_or("Buffer: managed pool exhausted")?;
                let id = self
                    .next
                    .checked_add(1)
                    .ok_or("Buffer: handle space exhausted")?;
                self.next = id;
                bank[start..end].fill(0);
                self.ranges.insert(id, start..end);
                Ok(id)
            }
            751 => Ok(self.allocation(a)?.len() as i64),
            752 => {
                let range = self.allocation(a)?;
                let offset = usize::try_from(b).map_err(|_| "Buffer: negative offset")?;
                let length = usize::try_from(c).map_err(|_| "Buffer: negative length")?;
                if offset
                    .checked_add(length)
                    .is_none_or(|end| end > range.len())
                {
                    return Err("Buffer: range out of bounds".into());
                }
                Ok((range.start + offset) as i64)
            }
            753 => {
                let region = self
                    .ranges
                    .remove(&a)
                    .ok_or("Buffer: invalid or freed handle")?;
                bank[region].fill(0);
                Ok(0)
            }
            754 => {
                let range = self
                    .ranges
                    .get_mut(&a)
                    .ok_or("Buffer: invalid or freed handle")?;
                let size = usize::try_from(b).map_err(|_| "Buffer: negative size")?;
                if size > range.len() {
                    return Err("Buffer: truncation cannot grow".into());
                }
                let end = range.start + size;
                bank[end..range.end].fill(0);
                range.end = end;
                Ok(0)
            }
            // Nonthrowing liveness query. Positive handles are monotonic;
            // freed/unknown IDs return false, never alias another allocation.
            755 => Ok(i64::from(self.ranges.contains_key(&a))),
            _ => Err("Buffer: unknown management operation".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allocations_are_zeroed_disjoint_reclaimed_and_stale_ids_fail() {
        let mut b = Buffers::default();
        let mut bank = vec![0xff; BANK_SIZE];
        let first = b.invoke(750, [12, 0, 0, 0], &mut bank).unwrap();
        let second = b.invoke(750, [8, 0, 0, 0], &mut bank).unwrap();
        let a = b.invoke(752, [first, 0, 12, 0], &mut bank).unwrap() as usize;
        let c = b.invoke(752, [second, 0, 8, 0], &mut bank).unwrap() as usize;
        assert_eq!(a, START);
        assert_eq!(c, a + 12);
        assert_eq!(&bank[a..a + 20], &[0; 20]);
        assert_eq!(bank[START - 1], 0xff);
        assert!(b.invoke(752, [first, 11, 2, 0], &mut bank).is_err());
        assert!(b.invoke(752, [first, -1, 1, 0], &mut bank).is_err());
        assert_eq!(b.invoke(755, [first, 0, 0, 0], &mut bank).unwrap(), 1);
        assert_eq!(b.invoke(755, [0, 0, 0, 0], &mut bank).unwrap(), 0);
        assert_eq!(b.invoke(755, [-1, 0, 0, 0], &mut bank).unwrap(), 0);
        assert_eq!(b.invoke(755, [i64::MAX, 0, 0, 0], &mut bank).unwrap(), 0);
        bank[a] = 0x44;
        b.invoke(753, [first, 0, 0, 0], &mut bank).unwrap();
        assert!(b.invoke(751, [first, 0, 0, 0], &mut bank).is_err());
        assert_eq!(b.invoke(755, [first, 0, 0, 0], &mut bank).unwrap(), 0);
        assert_eq!(b.invoke(755, [second, 0, 0, 0], &mut bank).unwrap(), 1);
        let replacement = b.invoke(750, [12, 0, 0, 0], &mut bank).unwrap();
        assert_ne!(replacement, first);
        assert_eq!(b.invoke(755, [first, 0, 0, 0], &mut bank).unwrap(), 0);
        assert_eq!(b.invoke(755, [replacement, 0, 0, 0], &mut bank).unwrap(), 1);
        assert_eq!(
            b.invoke(752, [replacement, 0, 12, 0], &mut bank).unwrap() as usize,
            a
        );
        assert_eq!(bank[a], 0);
        b.invoke(754, [replacement, 4, 0, 0], &mut bank).unwrap();
        assert_eq!(b.invoke(751, [replacement, 0, 0, 0], &mut bank).unwrap(), 4);
        assert!(b.invoke(754, [replacement, 5, 0, 0], &mut bank).is_err());
    }
}
