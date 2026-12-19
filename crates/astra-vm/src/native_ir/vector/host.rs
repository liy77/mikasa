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
    nested: bool,
    parent: i64,
}

fn capacity(bytes: u32) -> usize {
    ((bytes - HEADER_BYTES) / ELEMENT_BYTES) as usize
}

fn index_in(values: &[i64], index: i64) -> Result<usize> {
    usize::try_from(index)
        .ok()
        .filter(|&index| index < values.len())
        .ok_or("vector index out of bounds")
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
        if matches!(
            op,
            VecOp::NestedPush
                | VecOp::ChildGet
                | VecOp::ChildLen
                | VecOp::NestedSet
                | VecOp::NestedPop
                | VecOp::NestedTake
                | VecOp::NestedSwap
                | VecOp::NestedClear
                | VecOp::NestedTruncate
                | VecOp::NestedDrop
        ) {
            self.root(handle, true)?;
            return self.nested(op, handle, a, b);
        }
        if !matches!(op, VecOp::Len | VecOp::IsEmpty) {
            self.root(handle, false)?;
        }
        match op {
            VecOp::NewInt | VecOp::NewBool | VecOp::NewVecInt | VecOp::NewVecBool => {
                Err("invalid vector constructor call")
            }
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
            VecOp::Clear => {
                if handle != 0 {
                    self.lookup_mut(handle)?.values.clear();
                }
                Ok(0)
            }
            VecOp::Truncate => {
                if a < 0 {
                    return Err("vector length must be nonnegative");
                }
                if handle != 0 {
                    self.lookup_mut(handle)?
                        .values
                        .truncate(usize::try_from(a).unwrap_or(usize::MAX));
                }
                Ok(0)
            }
            VecOp::SwapRemove => {
                if handle == 0 {
                    return Err("vector index out of bounds");
                }
                let values = &mut self.lookup_mut(handle)?.values;
                let index = usize::try_from(a)
                    .ok()
                    .filter(|i| *i < values.len())
                    .ok_or("vector index out of bounds")?;
                Ok(values.swap_remove(index))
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
            _ => unreachable!("nested operations dispatched before the match"),
        }
    }

    fn root(&self, handle: i64, nested: bool) -> Result<()> {
        if handle != 0 {
            let record = self.lookup(handle)?;
            if record.parent != 0 || record.nested != nested {
                return Err("invalid vector ownership or nesting");
            }
        }
        Ok(())
    }

    fn attach(&mut self, parent: i64, child: i64) -> Result<()> {
        if child != 0 {
            self.lookup_mut(child)?.parent = parent;
        }
        Ok(())
    }

    fn child(&self, parent: i64, child: i64) -> Result<Option<&Allocation>> {
        if child == 0 {
            return Ok(None);
        }
        let child = self.lookup(child)?;
        if child.parent != parent || child.nested {
            return Err("invalid nested vector ownership");
        }
        Ok(Some(child))
    }

    fn detach(&mut self, parent: i64, child: i64) -> Result<i64> {
        self.child(parent, child)?;
        self.attach(0, child)?;
        Ok(child)
    }

    fn read(&self, handle: i64, index: i64) -> Result<i64> {
        if handle == 0 {
            return Err("vector index out of bounds");
        }
        let values = &self.lookup(handle)?.values;
        Ok(values[index_in(values, index)?])
    }

    fn nested(&mut self, op: VecOp, outer: i64, a: i64, b: i64) -> Result<i64> {
        match op {
            VecOp::NestedPush => {
                self.root(a, false)?;
                let updated = self.push_level(outer, a, true)?;
                self.attach(updated, a)?;
                Ok(updated)
            }
            VecOp::ChildGet | VecOp::ChildLen => {
                let child = self.read(outer, a)?;
                let record = self.child(outer, child)?;
                if op == VecOp::ChildLen {
                    Ok(record.map_or(0, |data| data.values.len() as i64))
                } else {
                    let data = record.ok_or("vector index out of bounds")?;
                    Ok(data.values[index_in(&data.values, b)?])
                }
            }
            VecOp::NestedSet => {
                let previous = self.read(outer, a)?;
                self.root(b, false)?;
                self.detach(outer, previous)?;
                self.lookup_mut(outer)?.values[a as usize] = b;
                self.attach(outer, b)?;
                self.release(previous)?;
                Ok(0)
            }
            VecOp::NestedPop | VecOp::NestedTake => {
                let child = if outer == 0 {
                    None
                } else {
                    self.lookup_mut(outer)?.values.pop()
                };
                if let Some(child) = child {
                    self.detach(outer, child)?;
                    if op == VecOp::NestedTake {
                        return Ok(child);
                    }
                    self.release(child)?;
                } else if op == VecOp::NestedTake {
                    return Err("cannot unwrap pop from an empty vector");
                }
                Ok(0)
            }
            VecOp::NestedSwap => {
                let child = self.read(outer, a)?;
                self.lookup_mut(outer)?.values.swap_remove(a as usize);
                self.detach(outer, child)
            }
            VecOp::NestedClear | VecOp::NestedTruncate | VecOp::NestedDrop => {
                let keep = if op == VecOp::NestedTruncate {
                    if a < 0 {
                        return Err("vector length must be nonnegative");
                    }
                    usize::try_from(a).unwrap_or(usize::MAX)
                } else {
                    0
                };
                if outer != 0 {
                    loop {
                        let values = &mut self.lookup_mut(outer)?.values;
                        if values.len() <= keep {
                            break;
                        }
                        let child = values.pop().ok_or("missing nested vector")?;
                        self.detach(outer, child)?;
                        self.release(child)?;
                    }
                    if op == VecOp::NestedDrop {
                        self.release(outer)?;
                    }
                }
                Ok(0)
            }
            _ => unreachable!("non-nested operation"),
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

    /// The checked JIT bridge can move a flat integer owner out of guest storage.
    /// The type has already been checked; this additionally guards generation
    /// and rejects non-root or nested handles.
    #[cfg(feature = "jit")]
    pub(crate) fn owned_ints_len(&self, handle: i64) -> Result<usize> {
        self.root(handle, false)?;
        if handle == 0 {
            Ok(0)
        } else {
            Ok(self.lookup(handle)?.values.len())
        }
    }

    #[cfg(feature = "jit")]
    pub(crate) fn take_owned_ints(&mut self, handle: i64) -> Result<Vec<i64>> {
        self.root(handle, false)?;
        if handle == 0 {
            return Ok(Vec::new());
        }
        let values = std::mem::take(&mut self.lookup_mut(handle)?.values);
        self.release(handle)?;
        Ok(values)
    }

    #[cfg(feature = "jit")]
    pub(crate) fn insert_owned_ints(&mut self, values: Vec<i64>) -> Result<i64> {
        let mut handle = 0;
        for value in values {
            match self.push(handle, value) {
                Ok(next) => handle = next,
                Err(error) => {
                    self.release(handle)?;
                    return Err(error);
                }
            }
        }
        Ok(handle)
    }

    fn push(&mut self, handle: i64, element: i64) -> Result<i64> {
        self.push_level(handle, element, false)
    }

    fn push_level(&mut self, handle: i64, element: i64, nested: bool) -> Result<i64> {
        let handle = if handle == 0 {
            self.allocate(nested)?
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

    fn allocate(&mut self, nested: bool) -> Result<i64> {
        if self.bytes + PAGE_BYTES > MAX_HEAP_BYTES {
            return Err("vector allocation limit exceeded");
        }
        let mut allocation = Allocation {
            values: Vec::new(),
            bytes: 0,
            nested,
            parent: 0,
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

    #[cfg(feature = "jit")]
    #[test]
    fn owned_int_transfer_retires_old_key_and_keeps_page_budget() {
        let mut heap = Heap::default();
        let handle = heap.insert_owned_ints(vec![1, -2, 3]).unwrap();
        assert_eq!(heap.owned_ints_len(handle), Ok(3));
        assert_eq!(heap.take_owned_ints(handle), Ok(vec![1, -2, 3]));
        assert_eq!(heap.owned_ints_len(handle), Err("stale vector handle"));
        assert_eq!(heap.bytes, 0);
        let next = heap.insert_owned_ints(vec![4]).unwrap();
        assert_ne!(next, handle);
        let outer = heap.run(VecOp::NestedPush as i32, 0, next, 0).unwrap();
        assert!(heap.take_owned_ints(next).is_err());
        assert!(heap.take_owned_ints(outer).is_err());
        assert_eq!(heap.take_owned_ints(0), Ok(vec![]));
    }

    #[test]
    fn child_keys_cannot_be_attached_twice_or_released_while_owned() {
        let mut heap = Heap::default();
        let child = heap.push(0, 81).unwrap();
        let old = child;
        let outer = heap.run(VecOp::NestedPush as i32, 0, child, 0).unwrap();
        assert_eq!(heap.bytes, PAGE_BYTES * 2);
        assert_eq!(
            heap.run(VecOp::NestedPush as i32, outer, child, 0),
            Err("invalid vector ownership or nesting")
        );
        assert_eq!(
            heap.run(VecOp::Drop as i32, child, 0, 0),
            Err("invalid vector ownership or nesting")
        );
        assert_eq!(heap.run(VecOp::ChildGet as i32, outer, 0, 0), Ok(81));
        assert_eq!(heap.run(VecOp::NestedTake as i32, outer, 0, 0), Ok(child));
        assert_eq!(heap.run(VecOp::Get as i32, child, 0, 0), Ok(81));
        heap.run(VecOp::NestedPush as i32, outer, child, 0).unwrap();
        heap.run(VecOp::NestedClear as i32, outer, 0, 0).unwrap();
        assert_eq!(heap.lookup(old).err(), Some("stale vector handle"));
        assert_eq!(heap.bytes, PAGE_BYTES);
        heap.run(VecOp::NestedDrop as i32, outer, 0, 0).unwrap();
        assert_eq!(heap.bytes, 0);
    }

    #[test]
    fn shrink_methods_retain_backing_capacity_and_budget() {
        let mut heap = Heap::default();
        let handle = heap.push(0, 0).unwrap();
        for i in 1..512 {
            assert_eq!(heap.push(handle, i).unwrap(), handle);
        }
        let bytes = heap.bytes;
        let capacity = heap.lookup(handle).unwrap().values.capacity();
        assert_eq!(heap.run(VecOp::Truncate as i32, handle, 3, 0), Ok(0));
        assert_eq!(heap.run(VecOp::SwapRemove as i32, handle, 0, 0), Ok(0));
        assert_eq!(heap.lookup(handle).unwrap().values, [2, 1]);
        assert_eq!(heap.run(VecOp::Clear as i32, handle, 0, 0), Ok(0));
        assert!(heap.lookup(handle).unwrap().values.is_empty());
        assert_eq!(heap.lookup(handle).unwrap().values.capacity(), capacity);
        assert_eq!(heap.bytes, bytes);
        heap.release(handle).unwrap();
        assert_eq!(heap.bytes, 0);
    }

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
