//! Checked, process-private x86-64 vector storage. An opaque value is
//! either null (never allocated) or the base of one RW/NX allocation.
//! The verified lexical owner holds the only live copy of a mapping address.
//! Growth may move the mapping; push returns the replacement to that owner.
//! The internal header lives outside the indexable element interval.

use super::{Code, Cond, Label, Runtime, Target, WIN_ALLOC, WIN_FREE};
use crate::native_ir::vector::{
    VecOp, ELEMENT_BYTES, HEADER_BYTES, MAX_HEAP_BYTES, MAX_VECTOR_BYTES, PAGE_BYTES,
};

const _: () = assert!(ELEMENT_BYTES == 8 && HEADER_BYTES == 16 && PAGE_BYTES == 4096);
const MAP_BYTES: u8 = 8;

/// A dropped mapping goes to a stack of the process and serves the next vector: asking the system
/// for one and giving it back costs far more than what a short vector holds. The state is the
/// budget, a flag, the top of the stack and the bytes in it; a mapping in the stack has the next one
/// where its length was. A thread that finds the flag taken goes to the system instead of waiting.
pub(in crate::native) const STATE_BYTES: u32 = 32;
const POOL_FLAG: u8 = 8;
const POOL_TOP: u8 = 16;
const POOL_HELD: u8 = 24;
/// Larger mappings go back to the system at once, and so does whatever does not fit in the pool.
const POOL_ITEM_BYTES: u32 = 256 * 1024;
const POOL_BYTES: u32 = 16 * 1024 * 1024;
const DATA: u8 = HEADER_BYTES as u8;

/// RAX is a verified Vec<int> owner; preserve it and return its length in R10.
pub(super) fn int_vector_length(c: &mut Code) {
    let done = c.label();
    c.emit(&[0x45, 0x31, 0xd2]); // xor r10d,r10d
    test_address(c);
    c.branch(Cond::Equal, done);
    c.emit(&[0x4c, 0x8b, 0x10]); // mov r10,[rax]
    c.bind(done);
}

/// RAX is a nonempty vector owner. Return the first element address in RSI.
pub(super) fn int_vector_data(c: &mut Code) {
    c.emit(&[0x48, 0x8d, 0x70, DATA]); // lea rsi,[rax+DATA]
}

pub(super) struct Heap {
    entries: [Option<Label>; VecOp::ALL.len()],
    budget: Label,
    bound: Label,
    empty: Label,
    bad_length: Label,
    limit: Label,
    alloc: Label,
    drop_one: Label,
}

impl Heap {
    pub(super) fn new(c: &mut Code) -> Self {
        Self {
            entries: [None; VecOp::ALL.len()],
            budget: c.label(),
            bound: c.label(),
            empty: c.label(),
            bad_length: c.label(),
            limit: c.label(),
            alloc: c.label(),
            drop_one: c.label(),
        }
    }

    pub(super) fn op(&mut self, c: &mut Code, op: VecOp) -> Label {
        let op = match op {
            VecOp::NestedPush => VecOp::Push,
            VecOp::NestedTake => VecOp::PopUnwrap,
            VecOp::NestedSwap => VecOp::SwapRemove,
            _ => op,
        };
        if op == VecOp::Drop {
            self.entries[op as usize] = Some(self.drop_one);
            return self.drop_one;
        }
        *self.entries[op as usize].get_or_insert_with(|| c.label())
    }

    fn needs_drop(&self) -> bool {
        [
            VecOp::Drop,
            VecOp::NestedDrop,
            VecOp::NestedSet,
            VecOp::NestedPop,
            VecOp::NestedClear,
            VecOp::NestedTruncate,
        ]
        .iter()
        .any(|op| self.entries[*op as usize].is_some())
    }

    pub(super) fn data(&self) -> Option<Label> {
        (self.entries[VecOp::Push as usize].is_some() || self.needs_drop()).then_some(self.budget)
    }

    pub(super) fn emit(&self, c: &mut Code, rt: &Runtime) {
        for op in VecOp::ALL {
            let Some(entry) = self.entries[op as usize] else {
                continue;
            };
            if op == VecOp::Drop {
                continue;
            } // A single release routine also serves children.
            c.bind(entry);
            match op {
                VecOp::NewInt | VecOp::NewBool | VecOp::NewVecInt | VecOp::NewVecBool => {
                    unreachable!("constructors inline zero")
                }
                VecOp::Len => {
                    let done = c.label();
                    test_address(c);
                    c.branch(Cond::Equal, done);
                    c.emit(&[0x48, 0x8b, 0x00]); // rax = len
                    c.bind(done);
                }
                VecOp::IsEmpty => {
                    let flag = c.label();
                    test_address(c);
                    c.branch(Cond::Equal, flag);
                    c.emit(&[0x48, 0x83, 0x38, 0]); // cmp qword [rax],0
                    c.bind(flag);
                    c.boolean(Cond::Equal);
                }
                VecOp::Push => self.emit_push(c, rt),
                VecOp::Get => self.emit_get(c),
                VecOp::Set => {
                    // The three-argument ABI passes a descending stack pack.
                    load_three(c);
                    self.check_index(c);
                    c.emit(&[0x48, 0x89, 0x54, 0xc8, DATA]); // mov [rax+rcx*8+DATA],rdx
                    c.emit(&[0x31, 0xc0]); // Unit
                }
                VecOp::Pop => self.emit_pop(c, false),
                VecOp::PopUnwrap => self.emit_pop(c, true),
                VecOp::Clear | VecOp::Truncate => self.emit_truncate(c, op == VecOp::Clear),
                VecOp::SwapRemove => self.emit_swap_remove(c),
                VecOp::ChildGet | VecOp::ChildLen => self.emit_child_read(c, op == VecOp::ChildGet),
                VecOp::NestedSet => self.emit_nested_set(c),
                VecOp::NestedPop => self.emit_nested_pop(c),
                VecOp::NestedDrop | VecOp::NestedClear | VecOp::NestedTruncate => {
                    self.emit_nested_trim(c, op)
                }
                VecOp::Drop | VecOp::NestedPush | VecOp::NestedTake | VecOp::NestedSwap => {
                    unreachable!("shared storage operations")
                }
            }
            c.emit(&[0xc3]);
        }
        if self.needs_drop() {
            c.bind(self.drop_one);
            self.emit_drop(c, rt);
            c.emit(&[0xc3]);
        }
        if self.entries[VecOp::Truncate as usize].is_some()
            || self.entries[VecOp::NestedTruncate as usize].is_some()
        {
            c.bind(self.bad_length);
            Self::fault(c, rt, "astra: vector length must be nonnegative\n");
        }
        for (label, message) in [
            (self.bound, "astra: vector index out of bounds\n"),
            (
                self.empty,
                "astra: cannot unwrap pop from an empty vector\n",
            ),
            (self.limit, "astra: vector allocation limit exceeded\n"),
            (self.alloc, "astra: vector allocation failed\n"),
        ] {
            c.bind(label);
            Self::fault(c, rt, message);
        }
    }

    fn emit_child_read(&self, c: &mut Code, element: bool) {
        if element {
            load_three(c);
        }
        self.check_index(c);
        c.emit(&[0x48, 0x8b, 0x44, 0xc8, DATA]); // rax = child allocation, not exposed
        if element {
            c.emit(&[0x48, 0x89, 0xd1]); // rcx = inner index
            self.check_index(c);
            c.emit(&[0x48, 0x8b, 0x44, 0xc8, DATA]);
        } else {
            let done = c.label();
            test_address(c);
            c.branch(Cond::Equal, done);
            c.emit(&[0x48, 0x8b, 0x00]); // child.len()
            c.bind(done);
        }
    }

    fn emit_nested_set(&self, c: &mut Code) {
        load_three(c);
        self.check_index(c);
        c.emit(&[0x4c, 0x8b, 0x4c, 0xc8, DATA]); // r9 = previous child
        c.emit(&[0x48, 0x89, 0x54, 0xc8, DATA]); // install the new owner first
        c.emit(&[0x4c, 0x89, 0xc8]); // rax = previous child
        c.jump(self.drop_one);
    }

    fn emit_nested_pop(&self, c: &mut Code) {
        let done = c.label();
        test_address(c);
        c.branch(Cond::Equal, done);
        c.emit(&[0x48, 0x8b, 0x10, 0x48, 0x85, 0xd2]); // test len
        c.branch(Cond::Equal, done);
        c.emit(&[0x48, 0xff, 0xca, 0x48, 0x89, 0x10]); // detach the last child
        c.emit(&[0x48, 0x8b, 0x44, 0xd0, DATA]);
        c.jump(self.drop_one);
        c.bind(done);
        c.emit(&[0x31, 0xc0]);
    }

    fn emit_nested_trim(&self, c: &mut Code, op: VecOp) {
        let loop_body = c.label();
        let finished = c.label();
        let null = c.label();
        if op == VecOp::NestedTruncate {
            c.emit(&[0x48, 0x85, 0xc9]); // reject negative requested length
            c.branch(Cond::Negative, self.bad_length);
        } else {
            c.emit(&[0x31, 0xc9]); // clear/drop keeps zero children
        }
        test_address(c);
        c.branch(Cond::Equal, null);
        // Preserve outer allocation and cutoff even across Win64 system calls.
        // Subtract 24 to maintain the private ABI's call-site alignment.
        c.emit(&[
            0x48, 0x83, 0xec, 24, 0x48, 0x89, 0x04, 0x24, 0x48, 0x89, 0x4c, 0x24, 8,
        ]);
        c.bind(loop_body);
        c.emit(&[0x48, 0x8b, 0x04, 0x24, 0x48, 0x8b, 0x10]); // outer, live len
        c.emit(&[0x48, 0x3b, 0x54, 0x24, 8]); // cmp len, saved cutoff
        c.branch(Cond::BelowEqual, finished);
        c.emit(&[0x48, 0xff, 0xca, 0x48, 0x89, 0x10]); // len-- before destroying child
        c.emit(&[0x48, 0x8b, 0x44, 0xd0, DATA]);
        c.call(self.drop_one);
        c.jump(loop_body);
        c.bind(finished);
        c.emit(&[0x48, 0x83, 0xc4, 24]);
        if op == VecOp::NestedDrop {
            c.jump(self.drop_one);
        }
        c.bind(null);
        c.emit(&[0x31, 0xc0]);
    }

    fn fault(c: &mut Code, rt: &Runtime, message: &str) {
        c.emit(&[0x48, 0x83, 0xe4, 0xf0]); // Aborting paths may have a saved RCX.
        c.string(message);
        c.emit(&[0xbf, 2, 0, 0, 0]); // stderr
        rt.string(c);
        rt.exit(c, 1);
    }

    fn emit_truncate(&self, c: &mut Code, clear: bool) {
        let done = c.label();
        if !clear {
            c.emit(&[0x48, 0x85, 0xc9]); // test rcx,rcx (signed requested length)
            c.branch(Cond::Negative, self.bad_length);
        }
        test_address(c);
        c.branch(Cond::Equal, done);
        if clear {
            c.emit(&[0x48, 0xc7, 0x00, 0, 0, 0, 0]); // len = 0, keep allocation
        } else {
            c.emit(&[0x48, 0x3b, 0x08]); // cmp rcx,[rax+LEN]
            c.branch(Cond::AboveEqual, done);
            c.emit(&[0x48, 0x89, 0x08]); // len = requested length
        }
        c.bind(done);
        c.emit(&[0x31, 0xc0]); // Unit
    }

    fn emit_swap_remove(&self, c: &mut Code) {
        self.check_index(c);
        c.emit(&[0x48, 0x8b, 0x10, 0x48, 0xff, 0xca]); // rdx = len-1
        c.emit(&[0x4c, 0x8b, 0x44, 0xc8, DATA]); // r8 = removed
        c.emit(&[0x4c, 0x8b, 0x4c, 0xd0, DATA]); // r9 = last
        c.emit(&[0x4c, 0x89, 0x4c, 0xc8, DATA]); // selected slot = last
        c.emit(&[0x48, 0x89, 0x10, 0x4c, 0x89, 0xc0]); // len--; rax = removed
    }

    pub(super) fn emit_get(&self, c: &mut Code) {
        self.check_index(c);
        c.emit(&[0x48, 0x8b, 0x44, 0xc8, DATA]); // mov rax,[rax+rcx*8+DATA]
    }

    /// The same checks as the called form, at the call site. `Set` takes its
    /// operands in RAX, RCX and RDX.
    pub(super) fn emit_inline(&mut self, c: &mut Code, op: VecOp) -> bool {
        match op {
            VecOp::Get => self.emit_get(c),
            VecOp::Set => {
                self.check_index(c);
                c.emit(&[0x48, 0x89, 0x54, 0xc8, DATA]); // mov [rax+rcx*8+DATA],rdx
                c.emit(&[0x31, 0xc0]);
            }
            VecOp::Len => {
                let done = c.label();
                test_address(c);
                c.branch(Cond::Equal, done);
                c.emit(&[0x48, 0x8b, 0x00]);
                c.bind(done);
            }
            VecOp::IsEmpty => {
                let flag = c.label();
                test_address(c);
                c.branch(Cond::Equal, flag);
                c.emit(&[0x48, 0x83, 0x38, 0]);
                c.bind(flag);
                c.boolean(Cond::Equal);
            }
            VecOp::Push => {
                let slow = self.op(c, op);
                let (call, done) = (c.label(), c.label());
                test_address(c);
                c.branch(Cond::Equal, call);
                c.emit(&[0x48, 0x8b, 0x10]); // mov rdx,[rax+LEN]
                c.emit(&[0x4c, 0x8d, 0x04, 0xd5, DATA + 8, 0, 0, 0]); // r8 = len*8+header+8
                c.emit(&[0x4c, 0x3b, 0x40, MAP_BYTES]);
                c.branch(Cond::Above, call);
                c.emit(&[0x48, 0x89, 0x4c, 0xd0, DATA]); // mov [rax+rdx*8+DATA],rcx
                c.emit(&[0x48, 0xff, 0xc2, 0x48, 0x89, 0x10]); // inc rdx; mov [rax],rdx
                c.jump(done);
                c.bind(call);
                c.call(slow);
                c.bind(done);
            }
            _ => return false,
        }
        true
    }

    fn check_index(&self, c: &mut Code) {
        test_address(c);
        c.branch(Cond::Equal, self.bound);
        c.emit(&[0x48, 0x3b, 0x08]); // cmp rcx,[rax+LEN]
                                     // Unsigned rejects negative i64 indices as well as indices >= len.
        c.branch(Cond::AboveEqual, self.bound);
    }

    fn budget_register(&self, c: &mut Code) {
        c.emit(&[0x4c, 0x8d, 0x05]); // lea r8,[rip+budget]
        c.relative(self.budget);
    }

    // Atomic reservation before OS allocation or growth. RAX and R9 are
    // scratch; preserve the source mapping, delta, and new size. The CAS
    // retries on concurrent reserve/free so the process-wide cap cannot race.
    fn reserve_budget(&self, c: &mut Code, first: bool) {
        self.budget_register(c);
        c.emit(&[0x49, 0x8b, 0x00]); // mov rax,[r8]
        let retry = c.label();
        c.bind(retry);
        if first {
            c.emit(&[0x4c, 0x8d, 0x88]); // lea r9,[rax+4096]
            c.emit(&PAGE_BYTES.to_le_bytes());
        } else {
            c.emit(&[0x4c, 0x8d, 0x0c, 0x30]); // lea r9,[rax+rsi]
        }
        c.emit(&[0x49, 0x81, 0xf9]); // cmp r9,MAX_HEAP_BYTES
        c.emit(&MAX_HEAP_BYTES.to_le_bytes());
        c.branch(Cond::Above, self.limit);
        c.emit(&[0xf0, 0x4d, 0x0f, 0xb1, 0x08]); // lock cmpxchg [r8],r9
        c.branch(Cond::NotEqual, retry);
    }

    /// The first push of a vector: continue at `store` with RAX = a pooled mapping and RDX = 0, or at
    /// `fresh` when there is none at hand. RCX, the element, is kept.
    fn take_pooled(&self, c: &mut Code, fresh: Label, store: Label) {
        let unlock = c.label();
        self.budget_register(c);
        c.emit(&[0x49, 0x83, 0x78, POOL_TOP, 0]); // cmp qword [r8+TOP],0
        c.branch(Cond::Equal, fresh);
        c.emit(&[0xb8, 1, 0, 0, 0, 0x49, 0x87, 0x40, POOL_FLAG]); // xchg [r8+FLAG],rax=1
        test_address(c);
        c.branch(Cond::NotEqual, fresh);
        c.emit(&[0x49, 0x8b, 0x40, POOL_TOP]); // rax = top
        test_address(c);
        c.branch(Cond::Equal, unlock);
        c.emit(&[0x48, 0x8b, 0x10, 0x49, 0x89, 0x50, POOL_TOP]); // top = [rax]
        c.emit(&[0x48, 0x8b, 0x70, MAP_BYTES]); // rsi = its bytes
        c.emit(&[0x49, 0x29, 0x70, POOL_HELD]); // held -= rsi
        release_pool(c);
        c.emit(&[0x49, 0x89, 0xf1, 0xf0, 0x4d, 0x0f, 0xc1, 0x08]); // r9 = rsi; lock xadd [r8],r9
        c.emit(&[0x49, 0x01, 0xf1, 0x49, 0x81, 0xf9]); // r9 += rsi; cmp r9,MAX_HEAP_BYTES
        c.emit(&MAX_HEAP_BYTES.to_le_bytes());
        c.branch(Cond::Above, self.limit);
        c.emit(&[0x48, 0xc7, 0x00, 0, 0, 0, 0, 0x31, 0xd2]); // len = 0; rdx = 0
        c.jump(store);
        c.bind(unlock);
        release_pool(c);
        c.jump(fresh);
    }

    /// RAX is a mapping being dropped and RSI its bytes. Continue at `done` when the pool took it, or
    /// at `release` with both kept.
    fn give_pooled(&self, c: &mut Code, release: Label, done: Label) {
        let unlock = c.label();
        c.emit(&[0x48, 0x81, 0xfe]); // cmp rsi,POOL_ITEM_BYTES
        c.emit(&POOL_ITEM_BYTES.to_le_bytes());
        c.branch(Cond::Above, release);
        self.budget_register(c);
        c.emit(&[0xba, 1, 0, 0, 0, 0x49, 0x87, 0x50, POOL_FLAG]); // xchg [r8+FLAG],rdx=1
        c.emit(&[0x48, 0x85, 0xd2]); // test rdx,rdx
        c.branch(Cond::NotEqual, release);
        c.emit(&[0x49, 0x8b, 0x50, POOL_HELD, 0x48, 0x01, 0xf2]); // rdx = held + rsi
        c.emit(&[0x48, 0x81, 0xfa]); // cmp rdx,POOL_BYTES
        c.emit(&POOL_BYTES.to_le_bytes());
        c.branch(Cond::Above, unlock);
        c.emit(&[0x49, 0x89, 0x50, POOL_HELD]); // held = rdx
        c.emit(&[0x49, 0x8b, 0x50, POOL_TOP, 0x48, 0x89, 0x10]); // [rax] = top
        c.emit(&[0x49, 0x89, 0x40, POOL_TOP]); // top = rax
        release_pool(c);
        c.emit(&[0xf0, 0x49, 0x29, 0x30]); // lock sub [r8],rsi
        c.jump(done);
        c.bind(unlock);
        release_pool(c);
        c.jump(release);
    }

    fn emit_push(&self, c: &mut Code, rt: &Runtime) {
        let empty = c.label();
        let first = c.label();
        let grow = c.label();
        let update = c.label();
        let store = c.label();
        test_address(c);
        c.branch(Cond::Equal, empty);
        c.emit(&[0x48, 0x8b, 0x10]); // mov rdx,[rax+LEN]
        c.emit(&[0x4c, 0x8d, 0x04, 0xd5, DATA + 8, 0, 0, 0]); // r8 = len*8+header+8
        c.emit(&[0x4c, 0x3b, 0x40, MAP_BYTES]); // cmp r8,[rax+MAP_BYTES]
        c.branch(Cond::Above, grow);
        c.bind(store);
        c.emit(&[0x48, 0x89, 0x4c, 0xd0, DATA]); // mov [rax+rdx*8+DATA],rcx
        c.emit(&[0x48, 0xff, 0x00]); // inc qword [rax+LEN]
        c.emit(&[0xc3]);

        c.bind(empty);
        self.take_pooled(c, first, store);

        if rt.target == Target::WindowsX64 {
            self.emit_windows_push(c, rt, grow, first, update, store);
            return;
        }

        c.bind(grow);
        c.emit(&[0x51]); // push rcx (new element)
        c.emit(&[0x48, 0x89, 0xc7, 0x48, 0x8b, 0x70, MAP_BYTES]); // rdi=old map; rsi=old size
        c.emit(&[0x48, 0x8d, 0x14, 0x36]); // rdx = rsi*2
        c.emit(&[0x48, 0x81, 0xfa]); // cmp rdx,MAX_VECTOR_BYTES
        c.emit(&MAX_VECTOR_BYTES.to_le_bytes());
        c.branch(Cond::Above, self.limit);
        self.reserve_budget(c, false);
        // mremap(old, old_bytes, new_bytes, MREMAP_MAYMOVE, 0)
        c.emit(&[0x41, 0xba, 1, 0, 0, 0, 0x45, 0x31, 0xc0]);
        c.emit(&[0xb8, 25, 0, 0, 0, 0x0f, 0x05]);
        c.jump(update);

        c.bind(first);
        c.emit(&[0x51]); // push rcx (new element)
        self.reserve_budget(c, true);
        // mmap(NULL, 4096, PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0)
        c.emit(&[0x31, 0xff, 0xbe]);
        c.emit(&PAGE_BYTES.to_le_bytes());
        c.emit(&[0xba, 3, 0, 0, 0, 0x41, 0xba, 0x22, 0, 0, 0]);
        c.emit(&[0x49, 0xc7, 0xc0, 0xff, 0xff, 0xff, 0xff, 0x45, 0x31, 0xc9]);
        c.emit(&[0xb8, 9, 0, 0, 0, 0x0f, 0x05]);
        c.emit(&[0x48, 0x89, 0xf2]); // rdx = total new mapping size (rsi = added bytes)

        c.bind(update);
        test_address(c);
        c.branch(Cond::LessEqual, self.alloc);
        c.emit(&[0x48, 0x89, 0x50, MAP_BYTES, 0x48, 0x8b, 0x10]); // store size, load len
        c.emit(&[0x59]); // pop rcx
        c.jump(store);
    }

    // Win64 reserves a sparse MAX_VECTOR_BYTES region per active vector, and commits
    // only the pages charged to the existing process-wide heap budget. The
    // virtual address stays stable during growth; no element copy is needed.
    fn emit_windows_push(
        &self,
        c: &mut Code,
        rt: &Runtime,
        grow: Label,
        first: Label,
        update: Label,
        store: Label,
    ) {
        c.bind(grow);
        enter_windows_push(c);
        c.emit(&[0x48, 0x89, 0xc7, 0x48, 0x8b, 0x70, MAP_BYTES]); // rdi=base; rsi=old/delta
        c.emit(&[0x48, 0x8d, 0x14, 0x36, 0x48, 0x81, 0xfa]); // rdx=old*2; cmp rdx,cap
        c.emit(&MAX_VECTOR_BYTES.to_le_bytes());
        c.branch(Cond::Above, self.limit);
        self.reserve_budget(c, false);
        c.emit(&[0x48, 0x8d, 0x0c, 0x37, 0x48, 0x89, 0xf2]); // rcx=base+old; rdx=delta
        windows_alloc(c, rt, 0x1000); // MEM_COMMIT
        c.emit(&[0x48, 0x8d, 0x0c, 0x37, 0x48, 0x39, 0xc8]); // require exact commit address
        c.branch(Cond::NotEqual, self.alloc);
        c.emit(&[0x48, 0x89, 0xf8, 0x48, 0x8d, 0x14, 0x36]); // rax=base; rdx=new size
        c.jump(update);

        c.bind(first);
        enter_windows_push(c);
        self.reserve_budget(c, true);
        c.emit(&[0x31, 0xc9, 0xba]); // rcx=null; edx=reservation size
        c.emit(&MAX_VECTOR_BYTES.to_le_bytes());
        windows_alloc(c, rt, 0x2000); // MEM_RESERVE
        test_address(c);
        c.branch(Cond::Equal, self.alloc);
        c.emit(&[0x48, 0x89, 0xc7, 0xbe]); // rdi=base; esi=initial committed bytes
        c.emit(&PAGE_BYTES.to_le_bytes());
        c.emit(&[0x48, 0x89, 0xf9, 0x48, 0x89, 0xf2]); // rcx=base; rdx=initial size
        windows_alloc(c, rt, 0x1000);
        c.emit(&[0x48, 0x39, 0xf8]); // require exact base returned
        c.branch(Cond::NotEqual, self.alloc);
        c.emit(&[0x48, 0x89, 0xf2]); // rdx=new size

        c.bind(update);
        c.emit(&[0x48, 0x89, 0x50, MAP_BYTES, 0x48, 0x8b, 0x10]); // size, len
        c.emit(&[0x48, 0x83, 0xc4, 0x20, 0x59]); // discard home space; restore element
        c.jump(store);
    }

    fn emit_pop(&self, c: &mut Code, unwrap: bool) {
        let result = if unwrap { self.empty } else { c.label() };
        test_address(c);
        c.branch(Cond::Equal, result);
        c.emit(&[0x48, 0x8b, 0x10, 0x48, 0x85, 0xd2]); // mov rdx,[rax]; test rdx,rdx
        c.branch(Cond::Equal, result);
        c.emit(&[0x48, 0xff, 0xca, 0x48, 0x89, 0x10]); // len--
        if unwrap {
            c.emit(&[0x48, 0x8b, 0x44, 0xd0, DATA]); // removed element
        } else {
            c.bind(result);
            c.emit(&[0x31, 0xc0]); // Unit
        }
    }

    fn emit_drop(&self, c: &mut Code, rt: &Runtime) {
        let done = c.label();
        test_address(c);
        c.branch(Cond::Equal, done);
        c.emit(&[0x48, 0x8b, 0x70, MAP_BYTES]); // rsi=committed bytes (public ABI preserves)
        let release = c.label();
        self.give_pooled(c, release, done);
        c.bind(release);
        if rt.target == Target::WindowsX64 {
            c.emit(&[0x48, 0x89, 0xc1, 0x31, 0xd2]); // rcx=base; rdx=0 required for MEM_RELEASE
            c.emit(&[0x41, 0xb8, 0, 0x80, 0, 0]); // r8d=MEM_RELEASE
            c.emit(&[0x48, 0x83, 0xec, 0x28]); // 32 bytes of home space plus alignment
            c.call_import(rt.imports[WIN_FREE]);
            c.emit(&[0x48, 0x83, 0xc4, 0x28, 0x85, 0xc0]); // test Win64 BOOL in eax
            c.branch(Cond::Equal, self.alloc);
        } else {
            c.emit(&[0x48, 0x89, 0xc7]); // rdi=map
            c.emit(&[0xb8, 11, 0, 0, 0, 0x0f, 0x05]); // munmap(map,size)
            test_address(c);
            c.branch(Cond::Negative, self.alloc);
        }
        self.budget_register(c);
        c.emit(&[0xf0, 0x49, 0x29, 0x30]); // lock sub [r8],rsi
        c.bind(done);
        c.emit(&[0x31, 0xc0]); // canonical Unit on both operating systems
    }
}

/// Opens the pool again: mov qword [r8+FLAG],0, which x86 orders after the writes before it.
fn release_pool(c: &mut Code) {
    c.emit(&[0x49, 0xc7, 0x40, POOL_FLAG, 0, 0, 0, 0]);
}

fn load_three(c: &mut Code) {
    c.emit(&[
        0x49, 0x8b, 0x00, 0x49, 0x8b, 0x48, 0xf8, 0x49, 0x8b, 0x50, 0xf0,
    ]);
}

fn enter_windows_push(c: &mut Code) {
    // Runtime entry has rsp % 16 == 8. Saving the element aligns the stack;
    // the new 32-byte home area is wholly below the saved word.
    c.emit(&[0x51, 0x48, 0x83, 0xec, 0x20]);
}

fn windows_alloc(c: &mut Code, rt: &Runtime, flags: u32) {
    c.emit(&[0x41, 0xb8]); // r8d=allocation type
    c.emit(&flags.to_le_bytes());
    c.emit(&[0x41, 0xb9, 4, 0, 0, 0]); // r9d=PAGE_READWRITE, never executable
    c.call_import(rt.imports[WIN_ALLOC]);
}

fn test_address(c: &mut Code) {
    c.emit(&[0x48, 0x85, 0xc0]); // test rax,rax
}

#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod tests {
    use crate::native::{compile_checked, Target};
    use mikasa_syntax::program::parse_program;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    use std::process::{Command, Output};
    use std::sync::atomic::{AtomicU64, Ordering};

    // This is the private checked-AST boundary, not source the CLI accepts.
    // Test the runtime in isolation, independent of the ownership normalizer.
    fn run(source: &str) -> Output {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let program = parse_program(source);
        assert!(program.errors.is_empty(), "{:?}", program.errors);
        let code = compile_checked(&program, Target::LinuxX64).unwrap();
        let file = std::env::temp_dir().join(format!(
            "astra-vec-runtime-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        {
            let mut handle = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o700)
                .open(&file)
                .unwrap();
            handle.write_all(&code).unwrap();
        }
        // Parallel subprocess creation can briefly keep a just-written
        // executable busy before the other process closes inherited fds.
        let mut retries = 0;
        let output = loop {
            let output = Command::new(&file).env_clear().output();
            if retries == 10
                || !matches!(&output, Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy)
            {
                break output;
            }
            retries += 1;
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        fs::remove_file(file).unwrap();
        output.unwrap()
    }

    #[test]
    fn mapping_grows_moves_and_stays_private_through_recursion_and_stream_io() {
        let out = run(r#"
func int echo(depth: int) {
    mut v: Vec<int> = __astra_vec_int_new()
    for i in 0..5000 { v = __astra_vec_push(v, i * 3) }
    mut nested = 0
    if depth > 0 { nested = echo(depth - 1) }
    __astra_vec_set(v, 0, -61)
    mut result = __astra_vec_get(v, 0) + __astra_vec_pop_unwrap(v) + nested
    __astra_vec_drop(v)
    return result
}
func main() {
    mut flags: Vec<bool> = __astra_vec_bool_new()
    flags = __astra_vec_push(flags, true)
    println(__astra_vec_is_empty(flags), __astra_vec_pop_unwrap(flags), __astra_vec_len(flags))
    __astra_vec_pop(flags)
    __astra_vec_drop(flags)
    println(echo(4), native_argc())
}
"#);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.stdout, b"false true 0\n74680 0\n");
    }

    #[test]
    fn index_and_empty_pop_are_checked_after_real_allocation() {
        for (call, diagnostic) in [
            ("__astra_vec_set(v, -1, 22)", "vector index out of bounds"),
            ("__astra_vec_get(v, 1)", "vector index out of bounds"),
            (
                "__astra_vec_pop(v); __astra_vec_pop_unwrap(v)",
                "cannot unwrap pop",
            ),
        ] {
            let out = run(&format!(
                "func main() {{\n                    mut v: Vec<int> = __astra_vec_int_new()\n                    v = __astra_vec_push(v, 42)\n                    {call};\n                 }}"
            ));
            assert_eq!(
                out.status.code(),
                Some(1),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(String::from_utf8_lossy(&out.stderr).contains(diagnostic));
        }
    }

    #[test]
    fn releases_budget_and_rejects_growth_past_the_per_vec_limit() {
        let reclaimed = run(r#"
func main() {
    repeat 400 {
        mut xs = __astra_vec_int_new()
        repeat 40000 { xs = __astra_vec_push(xs, 1) }
        __astra_vec_drop(xs)
    }
    println("reclaimed")
}
"#);
        assert!(
            reclaimed.status.success(),
            "{}",
            String::from_utf8_lossy(&reclaimed.stderr)
        );
        assert_eq!(reclaimed.stdout, b"reclaimed\n");

        let excessive = run(r#"
func main() {
    mut xs = __astra_vec_int_new()
    repeat 33554431 { xs = __astra_vec_push(xs, 1) }
}
"#);
        assert_eq!(excessive.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&excessive.stderr).contains("vector allocation limit exceeded")
        );
    }
}
