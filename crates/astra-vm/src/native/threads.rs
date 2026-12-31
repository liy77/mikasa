//! Real OS threads in a bounded process-local registry. Each of the 64 slots
//! starts one OS thread on first use and keeps it parked for later work, so
//! spawning again costs a handoff instead of a new thread and stack. Every
//! spawn still gets an identity of its own. Linux uses clone and futexes;
//! Windows uses CreateThread and WaitOnAddress.
//! Only checked scalar arguments/results cross the boundary.
use super::runtime::{Runtime, WIN_CREATE_THREAD, WIN_GET_PROC, WIN_LOAD_LIBRARY, WIN_SLEEP};
use super::x64::Code;
use super::{Compiler, Cond, Label, NativeResult, Target, Ty};
use crate::native_sync as sync;
use mikasa_syntax::expr::Expr;

const SLOTS: i32 = 64;
const STRIDE: i32 = 128;
const STACK_BYTES: i32 = 1024 * 1024;
const CELLS: i32 = 3280;
/// With room for the objects of `native_cli/extended/runtime.mika`.
const EXTENDED_CELLS: i32 = 16384;

// One record per thread; record 0 belongs to the main thread.
const STATE: i32 = 0x00; // 0 free, 1 live, 2 being joined
const PHASE: i32 = 0x08; // u32: 0 idle, 1 running, 2 finished
const WORKER_ASLEEP: i32 = 0x0c;
const FUNC: i32 = 0x10;
const INPUT: i32 = 0x18;
const RESULT: i32 = 0x20;
const GENERATION: i32 = 0x28;
const ID: i32 = 0x30;
const STARTED: i32 = 0x38;
const JOINER_ASLEEP: i32 = 0x40;

const GLOBALS: i32 = (SLOTS + 1) * STRIDE;
const NEXT_ID: i32 = GLOBALS;
const WAITERS: i32 = GLOBALS + 8;
const WAIT_FN: i32 = GLOBALS + 16;
const WAKE_FN: i32 = GLOBALS + 24;
const RESOLVED: i32 = GLOBALS + 32;
/// Groups of cells share a count of sleepers and a sequence word.
const BUCKETS: i32 = GLOBALS + 64;
const BUCKET_COUNT: i32 = 64;
const CELL_START: i32 = BUCKETS + BUCKET_COUNT * 8;

/// Identities stay below the offset that separates guard tokens.
const MAX_ID: i64 = 1 << 50;
/// Pauses before a thread gives up its processor.
const HANDOFF_SPINS: i32 = 1500;
/// Waiters for a lock give way early, so its holder runs on without contention.
const CELL_SPINS: i32 = 4;
/// Threads that hand off to one another are both running, so they spin longer.
const RENDEZVOUS_SPINS: i32 = 400;
/// First cell and count of the queues in `native_sync.mika` (`channel_base`).
const QUEUE_CELLS: (i32, i32) = (320, 320);
/// The same for barriers (`barrier_base`) and condvars (`cond_base`). Waking a
/// futex costs more than a short wait there; on Windows the short spin is as fast.
const MEETING_CELLS: [(i32, i32); 2] = [(96, 64), (864, 1056)];
const CELL_YIELDS: i32 = 3;

const RAX: u8 = 0;
const RCX: u8 = 1;
const RDX: u8 = 2;
const RBX: u8 = 3;
const RSP: u8 = 4;
const RSI: u8 = 6;
const RDI: u8 = 7;
const R8: u8 = 8;
const R9: u8 = 9;
const R10: u8 = 10;
const R11: u8 = 11;
const R12: u8 = 12;
const R13: u8 = 13;
const R15: u8 = 15;

/// `op reg, [base+disp]`, always with a 32-bit displacement.
fn mem(c: &mut Code, wide: bool, op: &[u8], reg: u8, base: u8, disp: i32) {
    let rex = 0x40 | (u8::from(wide) << 3) | ((reg >> 3) << 2) | (base >> 3);
    if rex != 0x40 {
        c.emit(&[rex]);
    }
    c.emit(op);
    c.emit(&[0x80 | ((reg & 7) << 3) | (base & 7)]);
    if base & 7 == 4 {
        c.emit(&[0x24]);
    }
    c.emit(&disp.to_le_bytes());
}
/// `op reg, rm` between registers.
fn rr(c: &mut Code, wide: bool, op: &[u8], reg: u8, rm: u8) {
    let rex = 0x40 | (u8::from(wide) << 3) | ((reg >> 3) << 2) | (rm >> 3);
    if rex != 0x40 {
        c.emit(&[rex]);
    }
    c.emit(op);
    c.emit(&[0xc0 | ((reg & 7) << 3) | (rm & 7)]);
}
fn load(c: &mut Code, reg: u8, base: u8, disp: i32) {
    mem(c, true, &[0x8b], reg, base, disp);
}
fn store(c: &mut Code, base: u8, disp: i32, reg: u8) {
    mem(c, true, &[0x89], reg, base, disp);
}
fn load32(c: &mut Code, reg: u8, base: u8, disp: i32) {
    mem(c, false, &[0x8b], reg, base, disp);
}
fn xchg32(c: &mut Code, reg: u8, base: u8, disp: i32) {
    mem(c, false, &[0x87], reg, base, disp);
}
fn lea(c: &mut Code, reg: u8, base: u8, disp: i32) {
    mem(c, true, &[0x8d], reg, base, disp);
}
fn set(c: &mut Code, wide: bool, base: u8, disp: i32, value: i32) {
    mem(c, wide, &[0xc7], 0, base, disp);
    c.emit(&value.to_le_bytes());
}
fn cmp_mem(c: &mut Code, wide: bool, base: u8, disp: i32, value: i8) {
    mem(c, wide, &[0x83], 7, base, disp);
    c.emit(&[value as u8]);
}
fn locked_add(c: &mut Code, wide: bool, base: u8, disp: i32, value: i8) {
    c.emit(&[0xf0]);
    mem(c, wide, &[0x83], 0, base, disp);
    c.emit(&[value as u8]);
}
fn mov(c: &mut Code, to: u8, from: u8) {
    rr(c, true, &[0x89], from, to);
}
fn test(c: &mut Code, reg: u8) {
    rr(c, true, &[0x85], reg, reg);
}
fn imm(c: &mut Code, reg: u8, value: u32) {
    if reg >= 8 {
        c.emit(&[0x41]);
    }
    c.emit(&[0xb8 + (reg & 7)]);
    c.emit(&value.to_le_bytes());
}
/// Group 1 with a sign-extended immediate: 0 add, 4 and, 5 sub, 7 cmp.
fn alu(c: &mut Code, op: u8, reg: u8, value: i32) {
    rr(c, true, &[0x81], op, reg);
    c.emit(&value.to_le_bytes());
}
/// 4 shl, 5 shr.
fn shift(c: &mut Code, op: u8, reg: u8, by: u8) {
    rr(c, true, &[0xc1], op, reg);
    c.emit(&[by]);
}
fn dec32(c: &mut Code, reg: u8) {
    rr(c, false, &[0xff], 1, reg);
}
fn pause(c: &mut Code) {
    c.emit(&[0xf3, 0x90]);
}
fn syscall(c: &mut Code, number: u32) {
    imm(c, RAX, number);
    c.emit(&[0x0f, 0x05]);
}
fn rip(c: &mut Code, reg: u8, label: Label) {
    c.emit(&[0x48 | ((reg >> 3) << 2), 0x8d, ((reg & 7) << 3) | 5]);
    c.relative(label);
}
fn c_string(c: &mut Code, label: Label, text: &str) {
    c.bind(label);
    c.emit(text.as_bytes());
    c.emit(&[0]);
}

pub(super) struct Threads {
    bank: Label,
    spawn: Label,
    join: Label,
    yield_now: Label,
    error: Label,
    worker: Label,
    park: Label,
    wake: Label,
    wait: Label,
    notify: Label,
    pub(super) uses_spawn: bool,
    cells: i32,
}

impl Threads {
    fn new(c: &mut Code) -> Self {
        Self {
            bank: c.label(),
            spawn: c.label(),
            join: c.label(),
            yield_now: c.label(),
            error: c.label(),
            worker: c.label(),
            park: c.label(),
            wake: c.label(),
            wait: c.label(),
            notify: c.label(),
            uses_spawn: false,
            cells: CELLS,
        }
    }

    pub(super) fn data(&self) -> (Label, u32) {
        (self.bank, (CELL_START + self.cells * 8) as u32)
    }

    pub(super) fn windows_imports(&self) -> u64 {
        if self.uses_spawn {
            (1 << WIN_CREATE_THREAD) | (1 << WIN_LOAD_LIBRARY) | (1 << WIN_GET_PROC)
        } else {
            0
        }
    }

    /// Gives the main thread record 0 and identity 1, then enters `start`.
    /// The low bits of R15, the stack budget, name the record of a thread.
    pub(super) fn enter(&self, c: &mut Code, start: Label) -> (Label, usize) {
        let entry = c.label();
        let at = c.len();
        c.bind(entry);
        alu(c, 4, R15, -2048);
        rip(c, RDX, self.bank);
        set(c, true, RDX, ID, 1);
        c.jump(start);
        (entry, at)
    }

    /// RAX = the identity of the calling thread. Clobbers RDX.
    fn identity(&self, c: &mut Code) {
        rr(c, false, &[0x89], R15, RAX);
        c.emit(&[0x25]); // and eax,0x7f0
        c.emit(&0x7f0_u32.to_le_bytes());
        c.emit(&[0xc1, 0xe0, 3]); // shl eax,3
        rip(c, RDX, self.bank);
        c.emit(&[0x48, 0x8b, 0x44, 0x02, ID as u8]); // mov rax,[rdx+rax+ID]
    }

    /// Sleeps while the u32 at RDI equals ESI. May return early.
    fn emit_park(&self, c: &mut Code, target: Target) {
        c.bind(self.park);
        match target {
            Target::LinuxX64 => {
                rr(c, false, &[0x89], RSI, RDX);
                imm(c, RSI, 128); // FUTEX_WAIT_PRIVATE
                c.emit(&[0x45, 0x31, 0xd2]); // xor r10d,r10d
                syscall(c, 202);
            }
            Target::WindowsX64 => {
                rip(c, R11, self.bank);
                load(c, RAX, R11, WAIT_FN);
                test(c, RAX);
                c.branch(Cond::Equal, self.yield_now);
                alu(c, 5, RSP, 56);
                mem(c, false, &[0x89], RSI, RSP, 40);
                mov(c, RCX, RDI);
                lea(c, RDX, RSP, 40);
                imm(c, R8, 4);
                imm(c, R9, u32::MAX);
                c.emit(&[0xff, 0xd0]); // call rax
                alu(c, 0, RSP, 56);
            }
        }
        c.emit(&[0xc3]);
        // Wakes everyone sleeping on the u32 at RDI.
        c.bind(self.wake);
        match target {
            Target::LinuxX64 => {
                imm(c, RSI, 129); // FUTEX_WAKE_PRIVATE
                imm(c, RDX, i32::MAX as u32);
                syscall(c, 202);
            }
            Target::WindowsX64 => {
                rip(c, R11, self.bank);
                load(c, RAX, R11, WAKE_FN);
                test(c, RAX);
                c.branch(Cond::Equal, self.yield_now);
                mov(c, RCX, RDI);
                // The callee may overwrite the home area above its return address.
                c.emit(&[0x48, 0x83, 0xec, 0x28]); // sub rsp,40
                c.emit(&[0xff, 0xd0]); // call rax
                c.emit(&[0x48, 0x83, 0xc4, 0x28]); // add rsp,40
            }
        }
        c.emit(&[0xc3]);
    }

    /// R10 = the bucket of the cell at RDX.
    fn bucket(&self, c: &mut Code) {
        mov(c, R10, RDX);
        alu(c, 4, R10, (BUCKET_COUNT - 1) * 8);
        rip(c, R11, self.bank);
        rr(c, true, &[0x01], R11, R10); // add r10,r11
    }

    /// After a locked write to the cell at RDX. Keeps RAX.
    fn written(&self, c: &mut Code) {
        let skip = c.label();
        rip(c, R11, self.bank);
        cmp_mem(c, true, R11, WAITERS, 0);
        c.branch(Cond::Equal, skip);
        c.call(self.notify);
        c.bind(skip);
    }

    fn emit_wait(&self, c: &mut Code, target: Target) {
        c.bind(self.notify);
        let done = c.label();
        self.bucket(c);
        cmp_mem(c, false, R10, BUCKETS, 0);
        c.branch(Cond::Equal, done);
        locked_add(c, false, R10, BUCKETS + 4, 1);
        c.emit(&[0x50]); // push rax, which also aligns the stack
        lea(c, RDI, R10, BUCKETS + 4);
        c.call(self.wake);
        c.emit(&[0x58]);
        c.bind(done);
        c.emit(&[0xc3]);

        // RAX = cell, RCX = the value seen there.
        c.bind(self.wait);
        c.emit(&[0x53, 0x41, 0x54, 0x41, 0x55]); // push rbx,r12,r13
        mov(c, RBX, RCX);
        let (spin, pause_more, out) = (c.label(), c.label(), c.label());
        imm(c, R13, CELL_SPINS as u32);
        let meetings: &[(i32, i32)] = match target {
            Target::LinuxX64 => &MEETING_CELLS,
            Target::WindowsX64 => &[],
        };
        for &(first, count) in [QUEUE_CELLS].iter().chain(meetings) {
            let other = c.label();
            mov(c, RDX, RAX);
            alu(c, 5, RDX, first);
            alu(c, 7, RDX, count);
            c.branch(Cond::AboveEqual, other);
            imm(c, R13, RENDEZVOUS_SPINS as u32);
            c.bind(other);
        }
        shift(c, 4, RAX, 3);
        rip(c, R12, self.bank);
        rr(c, true, &[0x01], RAX, R12);
        alu(c, 0, R12, CELL_START);
        c.bind(spin);
        mem(c, true, &[0x39], RBX, R12, 0);
        c.branch(Cond::NotEqual, out);
        pause(c);
        dec32(c, R13);
        c.branch(Cond::NotEqual, spin);
        imm(c, R13, CELL_YIELDS as u32);
        c.bind(pause_more);
        c.call(self.yield_now);
        mem(c, true, &[0x39], RBX, R12, 0);
        c.branch(Cond::NotEqual, out);
        dec32(c, R13);
        c.branch(Cond::NotEqual, pause_more);
        // Announce the sleeper before reading the cell again. A writer
        // changes the cell before it looks for sleepers, so one sees the other.
        mov(c, RDX, R12);
        self.bucket(c);
        mov(c, R13, R10);
        locked_add(c, true, R11, WAITERS, 1);
        locked_add(c, false, R13, BUCKETS, 1);
        let awake = c.label();
        load32(c, RSI, R13, BUCKETS + 4);
        mem(c, true, &[0x39], RBX, R12, 0);
        c.branch(Cond::NotEqual, awake);
        lea(c, RDI, R13, BUCKETS + 4);
        c.call(self.park);
        c.bind(awake);
        locked_add(c, false, R13, BUCKETS, -1);
        rip(c, R11, self.bank);
        locked_add(c, true, R11, WAITERS, -1);
        c.bind(out);
        c.emit(&[0x31, 0xc0, 0x41, 0x5d, 0x41, 0x5c, 0x5b, 0xc3]);
    }

    /// Waits until the phase of the record at R12 equals `phase` (or differs
    /// from it). Clobbers R13 and the volatile registers.
    fn await_phase(&self, c: &mut Code, phase: i8, until_equal: bool, asleep: i32) {
        let leave = if until_equal {
            Cond::Equal
        } else {
            Cond::NotEqual
        };
        let (spin, again, done) = (c.label(), c.label(), c.label());
        imm(c, R13, HANDOFF_SPINS as u32);
        c.bind(spin);
        cmp_mem(c, false, R12, PHASE, phase);
        c.branch(leave, done);
        pause(c);
        dec32(c, R13);
        c.branch(Cond::NotEqual, spin);
        c.bind(again);
        imm(c, RAX, 1);
        xchg32(c, RAX, R12, asleep);
        load32(c, RSI, R12, PHASE);
        alu(c, 7, RSI, i32::from(phase));
        let awake = c.label();
        c.branch(leave, awake);
        lea(c, RDI, R12, PHASE);
        c.call(self.park);
        set(c, false, R12, asleep, 0);
        c.jump(again);
        c.bind(awake);
        set(c, false, R12, asleep, 0);
        c.bind(done);
    }

    fn publish_phase(&self, c: &mut Code, phase: u32, asleep: i32) {
        let quiet = c.label();
        imm(c, RAX, phase);
        xchg32(c, RAX, R12, PHASE);
        cmp_mem(c, false, R12, asleep, 0);
        c.branch(Cond::Equal, quiet);
        lea(c, RDI, R12, PHASE);
        c.call(self.wake);
        c.bind(quiet);
    }

    pub(super) fn emit(&self, c: &mut Code, rt: &Runtime, target: Target) {
        if self.uses_spawn {
            self.emit_pool(c, rt, target);
            self.emit_park(c, target);
            self.emit_wait(c, target);
        } else {
            // Alone in the process, nothing can change a cell being waited on.
            c.bind(self.wait);
            c.jump(self.yield_now);
            c.bind(self.notify);
            c.emit(&[0xc3]);
            // Without a spawn, no handle is valid.
            c.bind(self.join);
            c.jump(self.error);
        }
        c.bind(self.yield_now);
        match target {
            Target::LinuxX64 => syscall(c, 24),
            Target::WindowsX64 => {
                c.emit(&[0x31, 0xc9, 0x48, 0x83, 0xec, 0x28]);
                c.call_import(rt.imports[WIN_SLEEP]);
                c.emit(&[0x48, 0x83, 0xc4, 0x28]);
            }
        }
        c.emit(&[0x31, 0xc0, 0xc3]);
        c.bind(self.error);
        c.emit(&[0x48, 0x83, 0xe4, 0xf0]);
        c.string(
            "astra: native sync invalid slot, ownership or handle, resource limit, or OS failure\n",
        );
        c.emit(&[0xbf, 2, 0, 0, 0]);
        rt.string(c);
        rt.exit(c, 1);
    }

    fn emit_pool(&self, c: &mut Code, rt: &Runtime, target: Target) {
        let names = [c.label(), c.label(), c.label()];
        c.bind(self.spawn);
        // Preserve live promoted slots and maintain call-site alignment.
        c.emit(&[0x53, 0x41, 0x54, 0x41, 0x55]); // push rbx,r12,r13
        mov(c, R13, RAX);
        c.emit(&[0x31, 0xdb]);
        rip(c, R12, self.bank);
        alu(c, 0, R12, STRIDE);
        let (scan, found) = (c.label(), c.label());
        c.bind(scan);
        cmp_mem(c, true, R12, STATE, 0);
        let taken = c.label();
        c.branch(Cond::NotEqual, taken);
        c.emit(&[0x31, 0xc0]);
        imm(c, R10, 1);
        c.emit(&[0xf0]);
        mem(c, true, &[0x0f, 0xb1], R10, R12, STATE);
        c.branch(Cond::Equal, found);
        c.bind(taken);
        c.emit(&[0xff, 0xc3, 0x83, 0xfb, SLOTS as u8]); // inc ebx; cmp ebx,SLOTS
        c.branch(Cond::AboveEqual, self.error);
        alu(c, 0, R12, STRIDE);
        c.jump(scan);
        c.bind(found);
        store(c, R12, FUNC, RDX);
        store(c, R12, INPUT, R13);
        load(c, RAX, R12, GENERATION);
        c.emit(&[0x48, 0xff, 0xc0]);
        c.rhs_constant(0x01ff_ffff_ffff_ffff);
        c.emit(&[0x48, 0x39, 0xc8]);
        c.branch(Cond::Above, self.error);
        store(c, R12, GENERATION, RAX);
        rip(c, R11, self.bank);
        imm(c, RAX, 1);
        c.emit(&[0xf0]);
        mem(c, true, &[0x0f, 0xc1], RAX, R11, NEXT_ID); // lock xadd
        alu(c, 0, RAX, 2);
        c.rhs_constant(MAX_ID);
        c.emit(&[0x48, 0x39, 0xc8]);
        c.branch(Cond::AboveEqual, self.error);
        store(c, R12, ID, RAX);

        let (reuse, handle) = (c.label(), c.label());
        cmp_mem(c, true, R12, STARTED, 0);
        c.branch(Cond::NotEqual, reuse);
        set(c, true, R12, STARTED, 1);
        set(c, false, R12, PHASE, 1);
        match target {
            Target::LinuxX64 => {
                // mmap(NULL, STACK_BYTES, PROT_READ|PROT_WRITE,
                // MAP_PRIVATE|MAP_ANONYMOUS|MAP_STACK, -1, 0).
                c.emit(&[0x31, 0xff]);
                imm(c, RSI, STACK_BYTES as u32);
                imm(c, RDX, 3);
                imm(c, R10, 0x20022);
                c.emit(&[0x49, 0xc7, 0xc0, 0xff, 0xff, 0xff, 0xff, 0x45, 0x31, 0xc9]);
                syscall(c, 9);
                test(c, RAX);
                c.branch(Cond::Negative, self.error);
                // clone(CLONE_VM|FS|FILES|SIGHAND|THREAD|SYSVSEM, stack, 0, 0, 0)
                imm(c, RDI, 0x0005_0f00);
                lea(c, RSI, RAX, STACK_BYTES);
                c.emit(&[0x31, 0xd2, 0x45, 0x31, 0xd2, 0x45, 0x31, 0xc0]);
                syscall(c, 56);
                test(c, RAX);
                c.branch(Cond::Equal, self.worker);
                c.branch(Cond::Negative, self.error);
            }
            Target::WindowsX64 => {
                // Only the main thread gets here before any worker exists.
                let ready = c.label();
                alu(c, 5, RSP, 48);
                cmp_mem(c, true, R11, RESOLVED, 0);
                c.branch(Cond::NotEqual, ready);
                set(c, true, R11, RESOLVED, 1);
                rip(c, RCX, names[0]);
                c.emit(&[0x31, 0xd2]);
                imm(c, R8, 0x800); // LOAD_LIBRARY_SEARCH_SYSTEM32
                c.call_import(rt.imports[WIN_LOAD_LIBRARY]);
                test(c, RAX);
                c.branch(Cond::Equal, ready);
                mov(c, R13, RAX);
                for (name, at) in [(names[1], WAIT_FN), (names[2], WAKE_FN)] {
                    mov(c, RCX, R13);
                    rip(c, RDX, name);
                    c.call_import(rt.imports[WIN_GET_PROC]);
                    rip(c, R11, self.bank);
                    store(c, R11, at, RAX);
                }
                // Without a way to wake, sleepers must not sleep.
                let both = c.label();
                test(c, RAX);
                c.branch(Cond::NotEqual, both);
                set(c, true, R11, WAIT_FN, 0);
                c.bind(both);
                c.bind(ready);
                // CreateThread(NULL, 0, callback, record, 0, NULL)
                c.emit(&[0x31, 0xc9, 0x31, 0xd2]);
                rip(c, R8, self.worker);
                mov(c, R9, R12);
                set(c, true, RSP, 32, 0);
                set(c, true, RSP, 40, 0);
                c.call_import(rt.imports[WIN_CREATE_THREAD]);
                alu(c, 0, RSP, 48);
                test(c, RAX);
                c.branch(Cond::Equal, self.error);
            }
        }
        c.jump(handle);
        c.bind(reuse);
        self.publish_phase(c, 1, WORKER_ASLEEP);
        c.bind(handle);
        // Positive handle = generation * 64 + slot. No pointer is returned.
        load(c, RAX, R12, GENERATION);
        c.emit(&[0x48, 0xc1, 0xe0, 6, 0x48, 0x09, 0xd8]);
        c.emit(&[0x41, 0x5d, 0x41, 0x5c, 0x5b, 0xc3]);

        c.bind(self.worker);
        if target == Target::WindowsX64 {
            mov(c, R12, RCX);
        }
        c.emit(&[0x48, 0x83, 0xe4, 0xf0]); // and rsp,-16
        lea(c, R15, RSP, -512 * 1024);
        alu(c, 4, R15, -2048);
        rip(c, RAX, self.bank);
        mov(c, RCX, R12);
        rr(c, true, &[0x29], RAX, RCX); // sub rcx,rax
        shift(c, 5, RCX, 3);
        rr(c, true, &[0x01], RCX, R15); // add r15,rcx
        let serve = c.label();
        c.bind(serve);
        self.await_phase(c, 1, true, WORKER_ASLEEP);
        load(c, RAX, R12, INPUT);
        mem(c, false, &[0xff], 2, R12, FUNC); // call [r12+FUNC]
        store(c, R12, RESULT, RAX);
        self.publish_phase(c, 2, JOINER_ASLEEP);
        c.jump(serve);

        c.bind(self.join);
        c.emit(&[0x53, 0x41, 0x54, 0x41, 0x55]);
        test(c, RAX);
        c.branch(Cond::LessEqual, self.error);
        c.emit(&[0x48, 0x89, 0xc3, 0x83, 0xe0, 63, 0x48, 0xc1, 0xeb, 6]); // handle -> slot and generation
        shift(c, 4, RAX, 7);
        rip(c, R12, self.bank);
        rr(c, true, &[0x01], RAX, R12);
        alu(c, 0, R12, STRIDE);
        imm(c, RAX, 1);
        imm(c, R10, 2);
        c.emit(&[0xf0]);
        mem(c, true, &[0x0f, 0xb1], R10, R12, STATE);
        c.branch(Cond::NotEqual, self.error);
        mem(c, true, &[0x39], RBX, R12, GENERATION);
        c.branch(Cond::NotEqual, self.error);
        self.identity(c);
        mem(c, true, &[0x39], RAX, R12, ID);
        c.branch(Cond::Equal, self.error); // a worker cannot join itself
        self.await_phase(c, 1, false, JOINER_ASLEEP);
        load(c, RBX, R12, RESULT);
        c.emit(&[0x31, 0xc0]);
        mem(c, true, &[0x87], RAX, R12, STATE);
        mov(c, RAX, RBX);
        c.emit(&[0x41, 0x5d, 0x41, 0x5c, 0x5b, 0xc3]);

        if target == Target::WindowsX64 {
            c_string(c, names[0], "api-ms-win-core-synch-l1-2-0.dll");
            c_string(c, names[1], "WaitOnAddress");
            c_string(c, names[2], "WakeByAddressAll");
        }
    }
}

impl<'ast> Compiler<'ast> {
    pub(super) fn thread_intrinsic(&mut self, name: &str, args: &'ast [Expr]) -> NativeResult<Ty> {
        if let Some(worker) = sync::spawn_worker(name).or_else(|| sync::spawn_noarg(name)) {
            let with_input = sync::spawn_worker(name).is_some();
            let id = self
                .layout
                .get(worker)
                .ok_or_else(|| format!("unknown native worker {worker}"))?;
            let f = &self.layout.functions[id.0];
            if f.params.len() != usize::from(with_input)
                || (with_input && self.layout.arg_types[f.arg_start] != Ty::Int)
                || f.result != Ty::Int
            {
                return Err(format!(
                    "native worker {worker} must return int and have {} int parameters",
                    usize::from(with_input)
                ));
            }
            if with_input {
                let [input] = args else {
                    return Err("invalid native spawn arity".into());
                };
                self.expr(input)?.expect(Ty::Int, "native thread input")?;
            } else {
                if !args.is_empty() {
                    return Err("invalid native spawn arity".into());
                }
                self.code.constant(0);
            }
            let threads = self
                .threads
                .get_or_insert_with(|| Threads::new(&mut self.code));
            threads.uses_spawn = true;
            self.code.emit(&[0x48, 0x8d, 0x15]);
            self.code.relative(self.entries[id.0]);
            self.code.call(threads.spawn);
            return Ok(Ty::Int);
        }
        if matches!(
            name,
            sync::LOAD
                | sync::STORE
                | sync::CAS
                | sync::TEXT_LOAD
                | sync::TEXT_STORE
                | sync::VEC_INT_STORE
                | sync::VEC_BOOL_STORE
                | sync::VEC_LEN
                | sync::VEC_INT_GET
                | sync::VEC_BOOL_GET
                | sync::VEC_DROP
        ) {
            return self.sync_cell(name, args);
        }
        if name == sync::WAIT {
            let wait = self
                .threads
                .get_or_insert_with(|| Threads::new(&mut self.code))
                .wait;
            return self.call_fn(name, wait, 2, Ty::Unit, args, |_, _| Ty::Int);
        }
        let threads = self
            .threads
            .get_or_insert_with(|| Threads::new(&mut self.code));
        if name == sync::TID {
            if !args.is_empty() {
                return Err("invalid sync identity arity".into());
            }
            threads.identity(&mut self.code);
            return Ok(Ty::Int);
        }
        let entry = match name {
            sync::JOIN => threads.join,
            sync::FAIL => threads.error,
            _ => threads.yield_now,
        };
        let result = sync::signature(name).unwrap().1;
        if name == sync::JOIN {
            self.call_fn(name, entry, 1, Ty::Int, args, |_, _| Ty::Int)
        } else {
            self.call_fn(name, entry, 0, result, args, |_, _| Ty::Int)
        }
    }
}

impl<'ast> Compiler<'ast> {
    fn sync_cell(&mut self, name: &str, args: &'ast [Expr]) -> NativeResult<Ty> {
        let (params, result) = sync::signature(name).unwrap();
        if params.len() != args.len() {
            return Err("invalid sync cell arity".into());
        }
        let scope = self.frame.mark();
        let mut slots = Vec::new();
        // The last operand stays in RAX; earlier ones wait in the frame.
        for (i, (arg, ty)) in args.iter().zip(params).enumerate() {
            self.expr(arg)?.expect(*ty, "sync cell argument")?;
            if i + 1 < args.len() {
                let slot = self.frame.slot()?;
                self.code.store(slot);
                slots.push(slot);
            }
        }
        let threads = self
            .threads
            .get_or_insert_with(|| Threads::new(&mut self.code));
        match slots.len() {
            0 => {}
            1 => {
                self.code.emit(&[0x48, 0x89, 0xc1]); // mov rcx,rax
                self.code.load(slots[0]);
            }
            _ => {
                self.code.emit(&[0x49, 0x89, 0xc0]); // mov r8,rax
                self.code.load(slots[0]);
            }
        };
        if self.layout.get(crate::native_cli::extended::BANK).is_some() {
            threads.cells = EXTENDED_CELLS;
        }
        self.code
            .accumulate(super::Accumulate::Compare, threads.cells);
        self.code.branch(Cond::AboveEqual, threads.error);
        self.code.emit(&[0x48, 0x8d, 0x15]);
        self.code.relative(threads.bank);
        self.code.emit(&[0x48, 0x81, 0xc2]);
        self.code.emit(&CELL_START.to_le_bytes());
        self.code.emit(&[0x48, 0x8d, 0x14, 0xc2]); // lea rdx,[rdx+rax*8]
        match name {
            // Every write to a cell is a locked exchange, so a plain aligned
            // load is sequentially consistent on x86-64.
            sync::LOAD | sync::TEXT_LOAD => self.code.emit(&[0x48, 0x8b, 0x02]),
            sync::STORE => {
                self.code.emit(&[0x48, 0x87, 0x0a]); // xchg [rdx],rcx
                threads.written(&mut self.code);
                self.code.constant(0);
            }
            sync::TEXT_STORE | sync::VEC_INT_STORE | sync::VEC_BOOL_STORE => {
                self.code.emit(&[0x48, 0x87, 0x0a]);
                self.code.constant(0);
            }
            sync::VEC_LEN | sync::VEC_INT_GET | sync::VEC_BOOL_GET => {
                // The checked adapter holds the Arc entry lock. These are
                // read-only scalar projections of the opaque mapping.
                self.code.emit(&[0x48, 0x8b, 0x02]); // mov rax,[rdx]
                let op = if name == sync::VEC_LEN {
                    crate::native_ir::vector::VecOp::Len
                } else {
                    crate::native_ir::vector::VecOp::Get
                };
                let entry = self.rt.vector_op(&mut self.code, op);
                self.code.call(entry);
            }
            sync::VEC_DROP => {
                // Detach while locked, then release the sole owned mapping.
                self.code.constant(0);
                self.code.emit(&[0x48, 0x87, 0x02]); // xchg [rdx],rax
                let entry = self
                    .rt
                    .vector_op(&mut self.code, crate::native_ir::vector::VecOp::Drop);
                self.code.call(entry);
            }
            sync::CAS => {
                self.code.load(slots[1]);
                self.code.emit(&[0xf0, 0x4c, 0x0f, 0xb1, 0x02]); // lock cmpxchg [rdx],r8
                self.code.boolean(Cond::Equal);
                threads.written(&mut self.code);
            }
            _ => unreachable!(),
        }
        self.frame.restore(scope);
        Ok(result)
    }
}
