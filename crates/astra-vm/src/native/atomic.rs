//! Hardware atomic operations for a bounded, aligned process-global bank.
//! No host calls, pointer ABI, ordinary integer emulation, or thread creation.
use super::{Accumulate, Compiler, Cond, NativeResult, Ty};
use crate::rust_only_concurrency::NativeAtomicOp as Op;
use mikasa_syntax::expr::Expr;

impl<'ast> Compiler<'ast> {
    pub(super) fn atomic_intrinsic(&mut self, op: Op, args: &'ast [Expr]) -> NativeResult<Ty> {
        let (params, result) = op.signature();
        if args.len() != params.len() {
            return Err("invalid private native atomic arity".into());
        }
        if matches!(
            op,
            Op::Fence | Op::FenceAcquire | Op::FenceRelease | Op::FenceAcqRel
        ) {
            // On x86-64, acquire/release fences require only compiler ordering.
            // This direct emitter preserves instruction order.
            if op == Op::Fence {
                self.code.emit(&[0x0f, 0xae, 0xf0]); // MFENCE
            }
            self.code.constant(0);
            return Ok(result);
        }

        // Evaluate all arguments before calculating the writable address.
        // Each is a scalar slot; the sealed operation never materializes
        // a raw pointer in a user-observable result.
        let scope = self.frame.mark();
        let mut slots = Vec::with_capacity(args.len());
        for (arg, ty) in args.iter().zip(params) {
            self.expr(arg)?.expect(*ty, "atomic operand")?;
            let slot = self.frame.slot()?;
            self.code.store(slot);
            slots.push(slot);
        }
        let base = if let Some(label) = self.atomic_bank {
            label
        } else {
            let label = self.code.label();
            self.atomic_bank = Some(label);
            label
        };
        let fault = self.rt.atomic_index_error(&mut self.code);
        self.code.load(slots[0]);
        self.code.accumulate(Accumulate::Compare, Op::CELLS as i32);
        self.code.branch(Cond::AboveEqual, fault); // unsigned rejects negative indices too
        self.code.emit(&[0x48, 0x8d, 0x15]); // lea rdx,[rip+bank]
        self.code.relative(base);
        self.code.emit(&[0x48, 0x8d, 0x14, 0xc2]); // lea rdx,[rdx+rax*8]

        match op {
            Op::Load => {
                // Naturally aligned qword loads are indivisible on x86-64.
                // x86 TSO + locked stores/RMWs implement SeqCst; also fence
                // before the load for a conservative full ordering barrier.
                self.code.emit(&[0x0f, 0xae, 0xf0, 0x48, 0x8b, 0x02]);
            }
            Op::LoadRelaxed | Op::LoadAcquire => {
                // x86-64 TSO aligned MOV loads supply acquire ordering
                // without MFENCE; the direct emitter does not reorder accesses.
                self.code.emit(&[0x48, 0x8b, 0x02]);
            }
            Op::StoreRelaxed | Op::StoreRelease => {
                // Naturally aligned qword stores are atomic. TSO store
                // ordering provides release semantics without locked XCHG.
                self.code.load(slots[1]);
                self.code.emit(&[0x48, 0x89, 0x02]); // mov [rdx],rax
                self.code.constant(0);
            }
            Op::Store | Op::Swap => {
                self.code.load(slots[1]);
                self.code.emit(&[0x48, 0x87, 0x02]); // xchg rax,[rdx] (implicit LOCK)
                if op == Op::Store {
                    self.code.constant(0);
                }
            }
            Op::FetchAdd | Op::FetchSub => {
                self.code.load(slots[1]);
                if op == Op::FetchSub {
                    self.code.emit(&[0x48, 0xf7, 0xd8]); // wrapping negate
                }
                // RAX receives the previous value; memory gets wrapping sum.
                self.code.emit(&[0xf0, 0x48, 0x0f, 0xc1, 0x02]); // lock xadd [rdx],rax
            }
            Op::CompareExchange | Op::CompareExchangeValue => {
                self.code.load(slots[1]); // expected in RAX
                self.code.rhs_load(slots[2]); // replacement in RCX
                self.code.emit(&[0xf0, 0x48, 0x0f, 0xb1, 0x0a]); // lock cmpxchg [rdx],rcx
                if op == Op::CompareExchange {
                    self.code.boolean(Cond::Equal);
                }
            }
            Op::FetchAnd
            | Op::FetchOr
            | Op::FetchXor
            | Op::FetchNand
            | Op::FetchMin
            | Op::FetchMax => {
                // A CAS loop is required to return the exact prior value;
                // locked AND/OR/XOR instructions alone cannot expose it.
                self.code.rhs_load(slots[1]); // operand in RCX
                self.code.emit(&[0x49, 0x89, 0xc8]); // mov r8,rcx
                self.code.emit(&[0x48, 0x8b, 0x02]); // initial load into RAX
                let retry = self.code.label();
                self.code.bind(retry);
                self.code.emit(&[0x48, 0x89, 0xc1]); // mov rcx,rax
                match op {
                    Op::FetchAnd => self.code.emit(&[0x4c, 0x21, 0xc1]), // and rcx,r8
                    Op::FetchOr => self.code.emit(&[0x4c, 0x09, 0xc1]),
                    Op::FetchXor => self.code.emit(&[0x4c, 0x31, 0xc1]),
                    Op::FetchNand => self.code.emit(&[0x4c, 0x21, 0xc1, 0x48, 0xf7, 0xd1]),
                    Op::FetchMin | Op::FetchMax => {
                        self.code.emit(&[0x4c, 0x39, 0xc1]); // cmp rcx,r8
                        let cc = if op == Op::FetchMin { 0x4f } else { 0x4c };
                        self.code.emit(&[0x49, 0x0f, cc, 0xc8]); // signed cmovg/l rcx,r8
                    }
                    _ => unreachable!(),
                };
                self.code.emit(&[0xf0, 0x48, 0x0f, 0xb1, 0x0a]); // lock cmpxchg [rdx],rcx
                self.code.branch(Cond::NotEqual, retry);
            }
            Op::Fence | Op::FenceAcquire | Op::FenceRelease | Op::FenceAcqRel => unreachable!(),
        }
        self.frame.restore(scope);
        Ok(result)
    }
}
