//! Managed regions in the upper half of the existing byte bank.
//! IDs are monotonic and never reused; copied object values refer to the same
//! allocation and freeing any copy invalidates all copies.
use super::{BANK_FLOOR, BANK_SIZE};
use std::{collections::BTreeMap, ops::Range};

const START: usize = BANK_FLOOR;
const MAX_LIVE: usize = 4096;
pub(super) struct Buffers {
    next: i64,
    ranges: BTreeMap<i64, Range<usize>>,
    // Coalesced, nonempty holes below the frontier, ordered by start.
    // The suffix [frontier, BANK_SIZE) is implicitly free. This avoids
    // rebuilding and sorting the live allocations on each allocation.
    holes: BTreeMap<usize, usize>,
    frontier: usize,
    // Region zeroed by the last allocation or release.
    touched: (usize, usize),
}
impl Default for Buffers {
    fn default() -> Self {
        Self {
            next: 0,
            ranges: BTreeMap::new(),
            holes: BTreeMap::new(),
            frontier: START,
            touched: (0, 0),
        }
    }
}
impl Buffers {
    /// Bytes of the bank that hold the direct area and every live allocation.
    pub(super) fn touched(&self) -> (usize, usize) {
        self.touched
    }

    /// Start and length of a live allocation.
    pub(super) fn region(&self, id: i64) -> Option<(usize, usize)> {
        self.ranges.get(&id).map(|r| (r.start, r.len()))
    }

    pub(super) fn extent(&self) -> usize {
        self.frontier
    }

    fn allocation(&self, id: i64) -> Result<&Range<usize>, String> {
        self.ranges
            .get(&id)
            .ok_or_else(|| "Buffer: invalid or freed handle".into())
    }

    fn release(&mut self, region: Range<usize>) {
        if region.is_empty() {
            return;
        }
        let (mut start, mut end) = (region.start, region.end);
        // LIFO scratch buffers are common. A tail with no earlier holes can
        // move the frontier directly after the caller has wiped the bytes.
        if end == self.frontier && self.holes.is_empty() {
            self.frontier = start;
            return;
        }
        // The range has just been removed from the live set (or truncated).
        // Only its immediate neighbors can be adjacent to it.
        if let Some((&left, &left_end)) = self.holes.range(..start).next_back() {
            if left_end == start {
                self.holes.remove(&left);
                start = left;
            }
        }
        if let Some(right_end) = self.holes.remove(&end) {
            end = right_end;
        }
        if end == self.frontier {
            self.frontier = start;
        } else {
            self.holes.insert(start, end);
        }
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
                // Keep the historical lowest-address first-fit policy, even
                // under fragmentation. Zero-sized allocations never reserve
                // bytes and retain their original bank offset START.
                let hole = if size == 0 || self.holes.is_empty() {
                    None
                } else {
                    self.holes
                        .iter()
                        .find_map(|(&start, &end)| (end - start >= size).then_some((start, end)))
                };
                let start = if size == 0 {
                    START
                } else {
                    hole.map_or(self.frontier, |(start, _)| start)
                };
                let end = start
                    .checked_add(size)
                    .filter(|end| *end <= BANK_SIZE)
                    .ok_or("Buffer: managed pool exhausted")?;
                let id = self
                    .next
                    .checked_add(1)
                    .ok_or("Buffer: handle space exhausted")?;
                // All fallible checks precede free-list mutation.
                if let Some((hole_start, hole_end)) = hole {
                    self.holes.remove(&hole_start);
                    if end < hole_end {
                        self.holes.insert(end, hole_end);
                    }
                } else if size != 0 {
                    self.frontier = end;
                }
                self.next = id;
                bank[start..end].fill(0);
                self.touched = (start, end - start);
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
                bank[region.clone()].fill(0);
                self.touched = (region.start, region.len());
                self.release(region);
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
                let released = end..range.end;
                bank[released.clone()].fill(0);
                range.end = end;
                self.release(released);
                Ok(0)
            }
            // Nonthrowing liveness query. Positive handles are monotonic;
            // freed/unknown IDs return false, never alias another allocation.
            755 => Ok(i64::from(self.ranges.contains_key(&a))),
            // Check complete UTF-8 (including empty strings) without trapping
            // on binary data or a stale handle. Text convenience APIs use this
            // before decoding a received payload.
            756 => Ok(i64::from(
                self.ranges
                    .get(&a)
                    .and_then(|range| bank.get(range.clone()))
                    .is_some_and(|bytes| std::str::from_utf8(bytes).is_ok()),
            )),
            _ => Err("Buffer: unknown management operation".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf8_validation_is_complete_and_nonthrowing() {
        let mut buffers = Buffers::default();
        let mut bank = vec![0; BANK_SIZE];
        let handle = buffers.invoke(750, [4, 0, 0, 0], &mut bank).unwrap();
        let at = buffers.invoke(752, [handle, 0, 4, 0], &mut bank).unwrap() as usize;
        bank[at..at + 4].copy_from_slice("🕊".as_bytes());
        assert_eq!(
            buffers.invoke(756, [handle, 0, 0, 0], &mut bank).unwrap(),
            1
        );
        bank[at + 3] = 255;
        assert_eq!(
            buffers.invoke(756, [handle, 0, 0, 0], &mut bank).unwrap(),
            0
        );
        buffers.invoke(754, [handle, 0, 0, 0], &mut bank).unwrap();
        assert_eq!(
            buffers.invoke(756, [handle, 0, 0, 0], &mut bank).unwrap(),
            1
        );
        buffers.invoke(753, [handle, 0, 0, 0], &mut bank).unwrap();
        assert_eq!(
            buffers.invoke(756, [handle, 0, 0, 0], &mut bank).unwrap(),
            0
        );
    }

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

    #[test]
    fn fragmentation_coalesces_with_neighbors_and_preserves_first_fit() {
        let mut b = Buffers::default();
        let mut bank = vec![0xff; BANK_SIZE];
        let (a, c, d, e, z) = {
            let mut alloc = |n| b.invoke(750, [n, 0, 0, 0], &mut bank).unwrap();
            (alloc(16), alloc(32), alloc(48), alloc(64), alloc(0))
        };
        assert_eq!(b.allocation(z).unwrap(), &(START..START));
        b.invoke(753, [a, 0, 0, 0], &mut bank).unwrap();
        b.invoke(753, [d, 0, 0, 0], &mut bank).unwrap();
        let f = b.invoke(750, [20, 0, 0, 0], &mut bank).unwrap();
        assert_eq!(b.allocation(f).unwrap().start, START + 48);
        b.invoke(754, [c, 0, 0, 0], &mut bank).unwrap();
        b.invoke(753, [f, 0, 0, 0], &mut bank).unwrap();
        let g = b.invoke(750, [96, 0, 0, 0], &mut bank).unwrap();
        assert_eq!(b.allocation(g).unwrap(), &(START..START + 96));
        b.invoke(754, [e, 0, 0, 0], &mut bank).unwrap();
        b.invoke(753, [g, 0, 0, 0], &mut bank).unwrap();
        assert_eq!(b.frontier, START);
        assert!(b.holes.is_empty());
        let pool = b
            .invoke(750, [(BANK_SIZE - START) as i64, 0, 0, 0], &mut bank)
            .unwrap();
        assert!(b.invoke(750, [1, 0, 0, 0], &mut bank).is_err());
        let empty = b.invoke(750, [0, 0, 0, 0], &mut bank).unwrap();
        assert_eq!(b.allocation(empty).unwrap(), &(START..START));
        assert_eq!(b.allocation(pool).unwrap(), &(START..BANK_SIZE));
        assert!(bank[START..].iter().all(|&x| x == 0));
    }

    #[test]
    fn allocator_matches_sorted_reference_across_random_operations() {
        let mut b = Buffers::default();
        let mut expected: BTreeMap<i64, Range<usize>> = BTreeMap::new();
        let mut bank = vec![0xff; BANK_SIZE];
        let mut expected_bank = bank.clone();
        let mut next = 0;
        let mut random = 0x6d69_6b61_7361_1234u64;
        for step in 0usize..6000 {
            // Deterministic without adding a rand dependency.
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            if expected.is_empty() || random % 5 < 3 {
                let size = match random % 31 {
                    0 => 0,
                    1 => BANK_SIZE - START + 1,
                    2 => BANK_SIZE - START,
                    _ => (random % 2048) as usize,
                };
                let mut regions: Vec<_> = expected.values().filter(|r| !r.is_empty()).collect();
                regions.sort_unstable_by_key(|r| r.start);
                let mut start = START;
                for r in regions {
                    if r.start - start >= size {
                        break;
                    }
                    start = r.end;
                }
                let actual = b.invoke(750, [size as i64, 0, 0, 0], &mut bank);
                if size > BANK_SIZE - START
                    || expected.len() >= MAX_LIVE
                    || start + size > BANK_SIZE
                {
                    assert!(actual.is_err());
                } else {
                    next += 1;
                    assert_eq!(actual.unwrap(), next);
                    let region = start..start + size;
                    expected_bank[region.clone()].fill(0);
                    assert_eq!(b.allocation(next).unwrap(), &region);
                    assert_eq!(bank[region.clone()], expected_bank[region.clone()]);
                    // Simulate caller writes to test zeroization when reused.
                    bank[region.clone()].fill(step as u8);
                    expected_bank[region.clone()].fill(step as u8);
                    expected.insert(next, region);
                }
            } else {
                let id = *expected
                    .keys()
                    .nth((random as usize >> 16) % expected.len())
                    .unwrap();
                if random % 5 == 3 {
                    let r = expected.remove(&id).unwrap();
                    expected_bank[r].fill(0);
                    b.invoke(753, [id, 0, 0, 0], &mut bank).unwrap();
                    assert!(b.allocation(id).is_err());
                } else {
                    let r = expected.get_mut(&id).unwrap();
                    let size = (random as usize >> 24) % (r.len() + 3);
                    let actual = b.invoke(754, [id, size as i64, 0, 0], &mut bank);
                    if size > r.len() {
                        assert!(actual.is_err());
                    } else {
                        actual.unwrap();
                        expected_bank[r.start + size..r.end].fill(0);
                        r.end = r.start + size;
                    }
                }
            }
            assert_eq!(b.ranges, expected);
            // Inspect the complete bank periodically; individual operation
            // ranges and the final bank are also compared below.
            if step.is_multiple_of(37) {
                assert_eq!(bank, expected_bank);
            }
        }
        assert_eq!(bank, expected_bank);
    }

    #[test]
    fn allocator_limits_and_failed_requests_leave_free_state_unchanged() {
        let mut b = Buffers::default();
        let mut bank = vec![0xff; BANK_SIZE];
        for expected in 1..=MAX_LIVE {
            assert_eq!(
                b.invoke(750, [0, 0, 0, 0], &mut bank).unwrap(),
                expected as i64
            );
        }
        assert!(b.invoke(750, [1, 0, 0, 0], &mut bank).is_err());
        assert!(b.invoke(750, [-1, 0, 0, 0], &mut bank).is_err());
        assert_eq!(b.frontier, START);
        assert!(b.holes.is_empty());
        b.invoke(753, [1, 0, 0, 0], &mut bank).unwrap();
        b.next = i64::MAX;
        assert!(b.invoke(750, [1, 0, 0, 0], &mut bank).is_err());
        assert_eq!(b.frontier, START);
        assert!(bank.iter().all(|&x| x == 0xff));
    }
}
