//! Real OS threads in a bounded process-local registry. The Linux child uses
//! a private static stack and CLONE_CHILD_CLEARTID; Windows uses CreateThread.
//! Only checked scalar arguments/results cross the boundary.
use super::runtime::{Runtime, WIN_CREATE_THREAD, WIN_CURRENT_THREAD, WIN_SLEEP, WIN_WAIT_THREAD};
use super::x64::Code;
use super::{Compiler, Cond, Label, NativeResult, Target, Ty};
use crate::native_sync as sync;
use mikasa_syntax::expr::Expr;

const SLOTS: i32 = 8;
const STRIDE: i32 = 1024 * 1024 + 64;
const CELLS: i32 = 864;
const CELL_START: i32 = SLOTS * STRIDE;

pub(super) struct Threads {
    bank: Label,
    spawn: Label,
    join: Label,
    yield_now: Label,
    error: Label,
    worker: Label,
    tid: Label,
    pub(super) uses_spawn: bool,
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
            tid: c.label(),
            uses_spawn: false,
        }
    }

    pub(super) fn data(&self) -> (Label, u32) {
        (self.bank, (CELL_START + CELLS * 8) as u32)
    }

    fn base(&self, c: &mut Code) {
        c.emit(&[0x4c, 0x8d, 0x25]); // lea r12,[rip+bank]
        c.relative(self.bank);
    }

    fn record(&self, c: &mut Code) {
        c.emit(&[0x48, 0x69, 0xc0]); // imul rax,rax,stride
        c.emit(&STRIDE.to_le_bytes());
        self.base(c);
        c.emit(&[0x49, 0x01, 0xc4]); // add r12,rax
    }

    pub(super) fn emit(&self, c: &mut Code, rt: &Runtime, target: Target) {
        c.bind(self.spawn);
        // Preserve live promoted slots and maintain call-site alignment.
        c.emit(&[0x53, 0x41, 0x54, 0x41, 0x55]); // push rbx,r12,r13
        c.emit(&[0x49, 0x89, 0xc5, 0x31, 0xdb]); // mov r13,rax; xor ebx,ebx
        self.base(c);
        let scan = c.label();
        let found = c.label();
        c.bind(scan);
        c.emit(&[0x31, 0xc0, 0x41, 0xba, 1, 0, 0, 0]); // expected 0, replacement 1
        c.emit(&[0xf0, 0x4d, 0x0f, 0xb1, 0x14, 0x24]); // lock cmpxchg [r12],r10
        c.branch(Cond::Equal, found);
        c.emit(&[0xff, 0xc3, 0x83, 0xfb, SLOTS as u8]); // inc ebx; cmp ebx,8
        c.branch(Cond::AboveEqual, self.error);
        c.emit(&[0x49, 0x81, 0xc4]); // add r12,stride
        c.emit(&STRIDE.to_le_bytes());
        c.jump(scan);
        c.bind(found);
        c.emit(&[0x49, 0xc7, 0x44, 0x24, 0x30, 0, 0, 0, 0]); // reset worker tid
        c.emit(&[0x49, 0x89, 0x54, 0x24, 0x10]); // worker address
        c.emit(&[0x4d, 0x89, 0x6c, 0x24, 0x18]); // scalar input
        c.emit(&[0x49, 0x8b, 0x44, 0x24, 0x28, 0x48, 0xff, 0xc0]); // generation + 1
        c.rhs_constant(0x0fff_ffff_ffff_ffff);
        c.emit(&[0x48, 0x39, 0xc8]);
        c.branch(Cond::Above, self.error);
        c.emit(&[0x49, 0x89, 0x44, 0x24, 0x28]);
        match target {
            Target::LinuxX64 => {
                // clone(CLONE_VM|FS|FILES|SIGHAND|THREAD|SYSVSEM|
                //       PARENT_SETTID|CHILD_CLEARTID, stack, &tid, &tid, 0)
                c.emit(&[0xbf, 0x00, 0x0f, 0x35, 0x00, 0x49, 0x8d, 0xb4, 0x24]);
                c.emit(&STRIDE.to_le_bytes()); // lea rsi,[r12+stride]
                c.emit(&[
                    0x49, 0x8d, 0x54, 0x24, 0x08, 0x49, 0x89, 0xd2, 0x45, 0x31, 0xc0,
                ]);
                c.emit(&[0xb8, 56, 0, 0, 0, 0x0f, 0x05, 0x48, 0x85, 0xc0]);
                c.branch(Cond::Equal, self.worker);
                c.branch(Cond::Negative, self.error);
            }
            Target::WindowsX64 => {
                // CreateThread(NULL, 0, callback, record, 0, NULL)
                c.emit(&[0x31, 0xc9, 0x31, 0xd2, 0x4c, 0x8d, 0x05]);
                c.relative(self.worker);
                c.emit(&[0x4d, 0x89, 0xe1, 0x48, 0x83, 0xec, 0x30]);
                c.emit(&[
                    0x48, 0xc7, 0x44, 0x24, 0x20, 0, 0, 0, 0, 0x48, 0xc7, 0x44, 0x24, 0x28, 0, 0,
                    0, 0,
                ]);
                c.call_import(rt.imports[WIN_CREATE_THREAD]);
                c.emit(&[0x48, 0x83, 0xc4, 0x30, 0x48, 0x85, 0xc0]);
                c.branch(Cond::Equal, self.error);
                c.emit(&[0x49, 0x89, 0x44, 0x24, 0x08]);
            }
        }
        // Positive handle = generation * 8 + slot. No pointer is returned.
        c.emit(&[
            0x49, 0x8b, 0x44, 0x24, 0x28, 0x48, 0xc1, 0xe0, 3, 0x48, 0x09, 0xd8,
        ]);
        c.emit(&[0x41, 0x5d, 0x41, 0x5c, 0x5b, 0xc3]);

        c.bind(self.worker);
        if target == Target::WindowsX64 {
            // Native OS callback ABI: preserve nonvolatile registers.
            c.emit(&[
                0x57, 0x56, 0x41, 0x54, 0x41, 0x57, 0x48, 0x83, 0xec, 8, 0x49, 0x89, 0xcc,
            ]);
        } else {
            // New stack from clone: R12 already holds the record.
            c.emit(&[0x48, 0x83, 0xe4, 0xf0]);
        }
        c.emit(&[0x4c, 0x8d, 0xbc, 0x24]);
        c.emit(&(-512_i32 * 1024).to_le_bytes());
        if target == Target::WindowsX64 {
            c.call(self.tid);
            c.emit(&[0x49, 0x89, 0x44, 0x24, 0x30]); // worker tid for self-join detection
        }
        c.emit(&[0x49, 0x8b, 0x44, 0x24, 0x18, 0x41, 0xff, 0x54, 0x24, 0x10]); // input; call [r12+16]
        c.emit(&[0x49, 0x89, 0x44, 0x24, 0x20]); // publish result before OS exit
        match target {
            Target::LinuxX64 => c.emit(&[0x31, 0xff, 0xb8, 60, 0, 0, 0, 0x0f, 0x05, 0x0f, 0x0b]),
            Target::WindowsX64 => c.emit(&[
                0x31, 0xc0, 0x48, 0x83, 0xc4, 8, 0x41, 0x5f, 0x41, 0x5c, 0x5e, 0x5f, 0xc3,
            ]),
        }

        c.bind(self.join);
        c.emit(&[0x53, 0x41, 0x54, 0x41, 0x55]);
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::LessEqual, self.error);
        c.emit(&[0x48, 0x89, 0xc3, 0x83, 0xe0, 7, 0x48, 0xc1, 0xeb, 3]); // handle -> slot and generation
        self.record(c);
        c.emit(&[
            0xb8, 1, 0, 0, 0, 0x41, 0xba, 2, 0, 0, 0, 0xf0, 0x4d, 0x0f, 0xb1, 0x14, 0x24,
        ]);
        c.branch(Cond::NotEqual, self.error);
        c.emit(&[0x49, 0x39, 0x5c, 0x24, 0x28]);
        c.branch(Cond::NotEqual, self.error);
        c.call(self.tid);
        c.emit(&[
            0x41,
            0x39,
            0x44,
            0x24,
            if target == Target::LinuxX64 { 8 } else { 48 },
        ]);
        c.branch(Cond::Equal, self.error); // a worker cannot join itself
        match target {
            Target::LinuxX64 => {
                let wait = c.label();
                let done = c.label();
                c.bind(wait);
                c.emit(&[0x41, 0x8b, 0x54, 0x24, 0x08, 0x85, 0xd2]); // expected tid
                c.branch(Cond::Equal, done);
                // FUTEX_WAIT (shared, kernel clear_child_tid wakes).
                c.emit(&[
                    0x49, 0x8d, 0x7c, 0x24, 0x08, 0x31, 0xf6, 0x45, 0x31, 0xd2, 0xb8, 202, 0, 0, 0,
                    0x0f, 0x05,
                ]);
                c.emit(&[0x48, 0x85, 0xc0]);
                c.branch(Cond::NonNegative, wait);
                c.emit(&[0x48, 0x83, 0xf8, 0xf5]); // -EAGAIN
                c.branch(Cond::Equal, wait);
                c.emit(&[0x48, 0x83, 0xf8, 0xfc]); // -EINTR
                c.branch(Cond::Equal, wait);
                c.jump(self.error);
                c.bind(done);
                c.emit(&[0x0f, 0xae, 0xf0]);
            }
            Target::WindowsX64 => {
                c.emit(&[
                    0x49, 0x8b, 0x4c, 0x24, 0x08, 0xba, 0xff, 0xff, 0xff, 0xff, 0x48, 0x83, 0xec,
                    0x20,
                ]);
                c.call_import(rt.imports[WIN_WAIT_THREAD]);
                c.emit(&[0x48, 0x83, 0xc4, 0x20, 0x85, 0xc0]);
                c.branch(Cond::NotEqual, self.error);
                c.emit(&[0x49, 0x8b, 0x4c, 0x24, 0x08, 0x48, 0x83, 0xec, 0x20]);
                c.call_import(rt.imports[8]); // CloseHandle
                c.emit(&[0x48, 0x83, 0xc4, 0x20, 0x85, 0xc0]);
                c.branch(Cond::Equal, self.error);
            }
        }
        c.emit(&[
            0x4d, 0x8b, 0x6c, 0x24, 0x20, 0x31, 0xc0, 0x49, 0x87, 0x04, 0x24, 0x4c, 0x89, 0xe8,
        ]);
        c.emit(&[0x41, 0x5d, 0x41, 0x5c, 0x5b, 0xc3]);

        c.bind(self.yield_now);
        match target {
            Target::LinuxX64 => c.emit(&[0xb8, 24, 0, 0, 0, 0x0f, 0x05]),
            Target::WindowsX64 => {
                c.emit(&[0x31, 0xc9, 0x48, 0x83, 0xec, 0x28]);
                c.call_import(rt.imports[WIN_SLEEP]);
                c.emit(&[0x48, 0x83, 0xc4, 0x28]);
            }
        }
        c.emit(&[0x31, 0xc0, 0xc3]);
        c.bind(self.tid);
        match target {
            Target::LinuxX64 => c.emit(&[0xb8, 186, 0, 0, 0, 0x0f, 0x05]),
            Target::WindowsX64 => {
                c.emit(&[0x48, 0x83, 0xec, 0x28]);
                c.call_import(rt.imports[WIN_CURRENT_THREAD]);
                c.emit(&[0x48, 0x83, 0xc4, 0x28, 0x89, 0xc0]);
            }
        }
        c.emit(&[0xc3]);
        c.bind(self.error);
        c.emit(&[0x48, 0x83, 0xe4, 0xf0]);
        c.string(
            "astra: native sync invalid slot, ownership or handle, resource limit, or OS failure\n",
        );
        c.emit(&[0xbf, 2, 0, 0, 0]);
        rt.string(c);
        rt.exit(c, 1);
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
        if matches!(name, sync::LOAD | sync::STORE | sync::CAS) {
            return self.sync_cell(name, args);
        }
        let threads = self
            .threads
            .get_or_insert_with(|| Threads::new(&mut self.code));
        let entry = match name {
            sync::JOIN => threads.join,
            sync::TID => threads.tid,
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
        for (arg, ty) in args.iter().zip(params) {
            self.expr(arg)?.expect(*ty, "sync cell argument")?;
            let slot = self.frame.slot()?;
            self.code.store(slot);
            slots.push(slot);
        }
        let threads = self
            .threads
            .get_or_insert_with(|| Threads::new(&mut self.code));
        self.code.load(slots[0]);
        self.code.accumulate(super::Accumulate::Compare, CELLS);
        self.code.branch(Cond::AboveEqual, threads.error);
        self.code.emit(&[0x48, 0x8d, 0x15]);
        self.code.relative(threads.bank);
        self.code.emit(&[0x48, 0x81, 0xc2]);
        self.code.emit(&CELL_START.to_le_bytes());
        self.code.emit(&[0x48, 0x8d, 0x14, 0xc2]); // lea rdx,[rdx+rax*8]
        match name {
            sync::LOAD => self.code.emit(&[0x0f, 0xae, 0xf0, 0x48, 0x8b, 0x02]),
            sync::STORE => {
                self.code.load(slots[1]);
                self.code.emit(&[0x48, 0x87, 0x02]);
                self.code.constant(0);
            }
            sync::CAS => {
                self.code.load(slots[1]);
                self.code.rhs_load(slots[2]);
                self.code.emit(&[0xf0, 0x48, 0x0f, 0xb1, 0x0a]);
                self.code.boolean(Cond::Equal);
            }
            _ => unreachable!(),
        }
        self.frame.restore(scope);
        Ok(result)
    }
}
