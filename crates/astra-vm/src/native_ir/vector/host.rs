//! Checked storage shared by VM and JIT vector operations. Mapped-memory
//! equivalents are accounted in the same page sizes as AOT for identical
//! limits. Callers receive a generation-checked table key, never a pointer.

use crate::native_ir::vector::{
    VecOp, ELEMENT_BYTES, HEADER_BYTES, MAX_HEAP_BYTES, MAX_VECTOR_BYTES, PAGE_BYTES,
};

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Default)]
pub(crate) struct Heap {
    slots: Vec<Slot>,
    free: Option<usize>,
    bytes: u32,
}

struct Slot {
    generation: u32,
    allocation: Option<Allocation>,
    next_free: Option<usize>,
}

struct Allocation {
    values: Vec<i64>,
    bytes: u32,
}

fn capacity(bytes: u32) -> usize {
    ((bytes - HEADER_BYTES) / ELEMENT_BYTES) as usize
}

impl Allocation {
    fn resize(&mut self, bytes: u32) -> Result<()> {
        self.values
            .try_reserve_exact(capacity(bytes) - self.values.len())
            .map_err(|_| "vector allocation failed")?;
        self.bytes = bytes;
        Ok(())
    }
}

impl Heap {
    pub(crate) fn run(&mut self, id: i32, handle: i64, a: i64, b: i64) -> Result<i64> {
        let op = usize::try_from(id)
            .ok()
            .and_then(|id| VecOp::ALL.get(id).copied())
            .ok_or("invalid vector operation")?;
        match op {
            VecOp::NewInt | VecOp::NewBool => Err("invalid vector constructor call"),
            VecOp::Push => self.push(handle, a),
            VecOp::Drop => {
                self.release(handle)?;
                Ok(0)
            }
            VecOp::Len | VecOp::IsEmpty => {
                let len = if handle == 0 {
                    0
                } else {
                    self.lookup(handle)?.values.len() as i64
                };
                Ok(if op == VecOp::Len {
                    len
                } else {
                    i64::from(len == 0)
                })
            }
            VecOp::Get | VecOp::Set => {
                if handle == 0 {
                    return Err("vector index out of bounds");
                }
                let values = &mut self.lookup_mut(handle)?.values;
                let value = usize::try_from(a)
                    .ok()
                    .and_then(|index| values.get_mut(index))
                    .ok_or("vector index out of bounds")?;
                if op == VecOp::Get {
                    Ok(*value)
                } else {
                    *value = b;
                    Ok(0)
                }
            }
            VecOp::Pop | VecOp::PopUnwrap => {
                let last = if handle == 0 {
                    None
                } else {
                    self.lookup_mut(handle)?.values.pop()
                };
                if op == VecOp::Pop {
                    Ok(0)
                } else {
                    last.ok_or("cannot unwrap pop from an empty vector")
                }
            }
        }
    }

    fn slot(&self, handle: i64) -> Result<usize> {
        let key = handle as u64;
        let position = (key as u32).checked_sub(1).ok_or("invalid vector handle")? as usize;
        let generation = (key >> 32) as u32;
        self.slots
            .get(position)
            .filter(|slot| slot.generation == generation && slot.allocation.is_some())
            .map(|_| position)
            .ok_or("stale vector handle")
    }

    fn lookup(&self, handle: i64) -> Result<&Allocation> {
        self.slots[self.slot(handle)?]
            .allocation
            .as_ref()
            .ok_or("invalid vector handle")
    }

    fn lookup_mut(&mut self, handle: i64) -> Result<&mut Allocation> {
        let position = self.slot(handle)?;
        self.slots[position]
            .allocation
            .as_mut()
            .ok_or("invalid vector handle")
    }

    fn push(&mut self, handle: i64, element: i64) -> Result<i64> {
        let handle = if handle == 0 {
            self.allocate()?
        } else {
            handle
        };
        let (len, bytes) = {
            let allocation = self.lookup(handle)?;
            (allocation.values.len(), allocation.bytes)
        };
        if len == capacity(bytes) {
            let growth = bytes;
            if bytes + growth > MAX_VECTOR_BYTES || self.bytes + growth > MAX_HEAP_BYTES {
                return Err("vector allocation limit exceeded");
            }
            self.lookup_mut(handle)?.resize(bytes + growth)?;
            self.bytes += growth;
        }
        self.lookup_mut(handle)?.values.push(element);
        Ok(handle)
    }

    fn allocate(&mut self) -> Result<i64> {
        if self.bytes + PAGE_BYTES > MAX_HEAP_BYTES {
            return Err("vector allocation limit exceeded");
        }
        let mut allocation = Allocation {
            values: Vec::new(),
            bytes: 0,
        };
        allocation.resize(PAGE_BYTES)?;
        let position = if let Some(position) = self.free {
            let slot = &mut self.slots[position];
            self.free = slot.next_free.take();
            slot.allocation = Some(allocation);
            position
        } else {
            if self.slots.len() >= (MAX_HEAP_BYTES / PAGE_BYTES) as usize {
                return Err("vector allocation limit exceeded");
            }
            self.slots
                .try_reserve(1)
                .map_err(|_| "vector allocation failed")?;
            let position = self.slots.len();
            self.slots.push(Slot {
                generation: 1,
                allocation: Some(allocation),
                next_free: None,
            });
            position
        };
        self.bytes += PAGE_BYTES;
        let generation = u64::from(self.slots[position].generation);
        Ok(((generation << 32) | (position as u64 + 1)) as i64)
    }

    fn release(&mut self, handle: i64) -> Result<()> {
        if handle != 0 {
            let position = self.slot(handle)?;
            let slot = &mut self.slots[position];
            let old = slot.allocation.take().ok_or("invalid vector handle")?;
            self.bytes -= old.bytes;
            // If a generation saturates, retire the slot rather than ever
            // allowing a stale key to become valid again.
            if let Some(generation) = slot.generation.checked_add(1) {
                slot.generation = generation;
                slot.next_free = self.free;
                self.free = Some(position);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recycled_slots_reject_stale_keys_and_reclaim_their_budget() {
        let mut heap = Heap::default();
        let a = heap.push(0, 42).unwrap();
        let b = heap.push(0, 88).unwrap();
        heap.release(a).unwrap();
        let c = heap.push(0, 27).unwrap();
        assert_ne!(a, c);
        assert_eq!(heap.lookup(a).err(), Some("stale vector handle"));
        assert_eq!(heap.lookup(b).unwrap().values, [88]);
        assert_eq!(heap.lookup(c).unwrap().values, [27]);
        heap.release(b).unwrap();
        heap.release(c).unwrap();
        assert_eq!(heap.bytes, 0);
        assert_eq!(heap.slots.len(), 2);
    }
}
