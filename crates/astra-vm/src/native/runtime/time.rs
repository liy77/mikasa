//! Optional OS clocks and sleeps (standalone Linux ELF and Windows PE).
//! Each clock request uses only its own stack. No writable global clock state;
//! sleeps and clocks are independently usable by real native workers.
use super::{Code, Cond, Label, Runtime, Target, WIN_QPC, WIN_QPF, WIN_SLEEP, WIN_SYSTEM_TIME};
use crate::native_time::TimeOp;

#[derive(Default)]
pub(super) struct Time {
    entries: [Option<Label>; TimeOp::ALL.len()],
}

#[derive(Clone, Copy, Default)]
pub(crate) struct TimeImports {
    pub wall: bool,
    pub mono: bool,
    pub sleep: bool,
}

impl Time {
    pub(super) fn entry(&mut self, c: &mut Code, op: TimeOp, target: Target) -> Label {
        // Sleep on Windows checks the QPC deadline to avoid returning early.
        if op.is_sleep() {
            self.entries[TimeOp::SleepNanos as usize].get_or_insert_with(|| c.label());
            if target == Target::WindowsX64 {
                self.entries[TimeOp::MonoNanos as usize].get_or_insert_with(|| c.label());
            }
        }
        *self.entries[op as usize].get_or_insert_with(|| c.label())
    }

    pub(super) fn imports(&self) -> TimeImports {
        let has = |op: TimeOp| self.entries[op as usize].is_some();
        TimeImports {
            wall: TimeOp::ALL.into_iter().any(|op| op.is_wall() && has(op)),
            mono: TimeOp::ALL.into_iter().any(|op| op.is_mono() && has(op)),
            sleep: has(TimeOp::SleepNanos),
        }
    }

    pub(super) fn emit(&self, c: &mut Code, rt: &Runtime) {
        let Some(error) = self.entries.iter().any(Option::is_some).then(|| c.label()) else {
            return;
        };
        for op in TimeOp::ALL {
            let Some(label) = self.entries[op as usize] else {
                continue;
            };
            c.bind(label);
            match op {
                TimeOp::NowSecs
                | TimeOp::NowMs
                | TimeOp::NowNanos
                | TimeOp::MonoMs
                | TimeOp::MonoNanos => {
                    let scale = match op {
                        TimeOp::NowSecs => 1,
                        TimeOp::NowMs | TimeOp::MonoMs => 1_000,
                        _ => 1_000_000_000,
                    };
                    match rt.target {
                        Target::LinuxX64 => linux_clock(c, error, op.is_mono(), scale),
                        Target::WindowsX64 if op.is_mono() => {
                            windows_monotonic(c, rt, error, scale)
                        }
                        Target::WindowsX64 => windows_wall(c, rt, error, scale),
                    }
                }
                TimeOp::SleepSecs | TimeOp::SleepMs => {
                    nonnegative(c, error);
                    let factor: i32 = if op == TimeOp::SleepSecs {
                        1_000_000_000
                    } else {
                        1_000_000
                    };
                    c.emit(&[0x48, 0x69, 0xc0]); // imul rax,rax,factor
                    c.emit(&factor.to_le_bytes());
                    c.branch(Cond::Overflow, error);
                    c.jump(self.entries[TimeOp::SleepNanos as usize].unwrap());
                }
                TimeOp::SleepNanos => {
                    nonnegative(c, error);
                    match rt.target {
                        Target::LinuxX64 => linux_sleep(c, error),
                        Target::WindowsX64 => windows_sleep(
                            c,
                            rt,
                            error,
                            self.entries[TimeOp::MonoNanos as usize].unwrap(),
                        ),
                    }
                }
                TimeOp::Nonnegative => {
                    nonnegative(c, error);
                    c.emit(&[0xc3]);
                }
            }
        }
        c.bind(error);
        // Some callers have a private scratch frame; this path never returns.
        c.emit(&[0x48, 0x83, 0xe4, 0xf0]);
        c.string("astra: native time clock failure, negative duration or timestamp, or overflow\n");
        c.emit(&[0xbf, 2, 0, 0, 0]);
        rt.string(c);
        rt.exit(c, 1);
    }
}

fn nonnegative(c: &mut Code, error: Label) {
    c.emit(&[0x48, 0x85, 0xc0]); // test rax,rax
    c.branch(Cond::Negative, error);
}

fn linux_clock(c: &mut Code, error: Label, monotonic: bool, scale: i32) {
    c.emit(&[0x48, 0x83, 0xec, 0x18]); // scratch timespec, aligned
    c.emit(&[0xbf, u8::from(monotonic), 0, 0, 0]); // CLOCK_REALTIME=0, CLOCK_MONOTONIC=1
    c.emit(&[0x48, 0x89, 0xe6]); // mov rsi,rsp
    c.emit(&[0xb8, 228, 0, 0, 0, 0x0f, 0x05]); // clock_gettime
    c.emit(&[0x48, 0x85, 0xc0]);
    c.branch(Cond::NotEqual, error);
    c.emit(&[0x48, 0x8b, 0x04, 0x24]); // tv_sec
    nonnegative(c, error);
    c.emit(&[0x4c, 0x8b, 0x44, 0x24, 0x08]); // r8 = tv_nsec
    c.emit(&[0x49, 0x81, 0xf8]); // cmp r8, 1e9, unsigned also excludes negative
    c.emit(&1_000_000_000_i32.to_le_bytes());
    c.branch(Cond::AboveEqual, error);
    if scale != 1 {
        c.emit(&[0x48, 0x69, 0xc0]);
        c.emit(&scale.to_le_bytes());
        c.branch(Cond::Overflow, error);
        c.emit(&[0x49, 0x89, 0xc1]); // r9 whole units
        c.emit(&[0x4c, 0x89, 0xc0]); // rax = fractional nanos
        if scale != 1_000_000_000 {
            c.emit(&[0x31, 0xd2, 0xb9]);
            c.emit(&(1_000_000_000_u32 / scale as u32).to_le_bytes());
            c.emit(&[0x48, 0xf7, 0xf1]); // div rcx
        }
        c.emit(&[0x4c, 0x01, 0xc8]); // add rax,r9
        c.branch(Cond::Overflow, error);
    }
    c.emit(&[0x48, 0x83, 0xc4, 0x18, 0xc3]);
}

fn windows_wall(c: &mut Code, rt: &Runtime, error: Label, scale: i32) {
    c.emit(&[0x48, 0x83, 0xec, 0x28]); // shadow + FILETIME scratch, aligned
    c.emit(&[0x48, 0x8d, 0x4c, 0x24, 0x20]); // lea rcx,[rsp+32]
    c.call_import(rt.imports[WIN_SYSTEM_TIME]);
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x20]); // FILETIME 100ns units
    c.rhs_constant(116_444_736_000_000_000); // 1601->1970 in 100ns
    c.emit(&[0x48, 0x39, 0xc8]);
    c.branch(Cond::Below, error);
    c.emit(&[0x48, 0x29, 0xc8]);
    if scale == 1_000_000_000 {
        nonnegative(c, error);
        c.emit(&[0x48, 0x6b, 0xc0, 100]); // imul rax,rax,100
        c.branch(Cond::Overflow, error);
    } else {
        c.emit(&[0x31, 0xd2, 0xb9]);
        c.emit(&(10_000_000_u32 / scale as u32).to_le_bytes());
        c.emit(&[0x48, 0xf7, 0xf1]);
        nonnegative(c, error);
    }
    c.emit(&[0x48, 0x83, 0xc4, 0x28, 0xc3]);
}

fn windows_monotonic(c: &mut Code, rt: &Runtime, error: Label, scale: i32) {
    c.emit(&[0x48, 0x83, 0xec, 0x38]); // shadow + counter + frequency
    c.emit(&[0x48, 0x8d, 0x4c, 0x24, 0x20]);
    c.call_import(rt.imports[WIN_QPC]);
    c.emit(&[0x85, 0xc0]); // BOOL
    c.branch(Cond::Equal, error);
    c.emit(&[0x48, 0x8d, 0x4c, 0x24, 0x28]);
    c.call_import(rt.imports[WIN_QPF]);
    c.emit(&[0x85, 0xc0]);
    c.branch(Cond::Equal, error);
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x20]);
    nonnegative(c, error);
    c.emit(&[0x48, 0x8b, 0x4c, 0x24, 0x28, 0x48, 0x85, 0xc9]);
    c.branch(Cond::LessEqual, error);
    c.emit(&[0x41, 0xb8]); // mov r8d,scale
    c.emit(&scale.to_le_bytes());
    c.emit(&[0x49, 0xf7, 0xe0]); // mul r8 => rdx:rax
    c.emit(&[0x48, 0x39, 0xca]); // quotient fits u64 only if rdx<rcx
    c.branch(Cond::AboveEqual, error);
    c.emit(&[0x48, 0xf7, 0xf1]);
    nonnegative(c, error);
    c.emit(&[0x48, 0x83, 0xc4, 0x38, 0xc3]);
}

fn linux_sleep(c: &mut Code, error: Label) {
    let done = c.label();
    let retry = c.label();
    let zero = c.label();
    c.emit(&[0x48, 0x85, 0xc0]);
    c.branch(Cond::Equal, zero);
    c.emit(&[0x48, 0x83, 0xec, 0x28, 0x31, 0xd2, 0xb9]);
    c.emit(&1_000_000_000_u32.to_le_bytes());
    c.emit(&[
        0x48, 0xf7, 0xf1, 0x48, 0x89, 0x04, 0x24, 0x48, 0x89, 0x54, 0x24, 0x08,
    ]);
    c.bind(retry);
    c.emit(&[0x48, 0x89, 0xe7, 0x48, 0x8d, 0x74, 0x24, 0x10]); // &req,&remaining
    c.emit(&[0xb8, 35, 0, 0, 0, 0x0f, 0x05]); // nanosleep
    c.emit(&[0x48, 0x85, 0xc0]);
    c.branch(Cond::Equal, done);
    c.emit(&[0x48, 0x83, 0xf8, 0xfc]); // -EINTR
    c.branch(Cond::NotEqual, error);
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x10, 0x48, 0x89, 0x04, 0x24]);
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x18, 0x48, 0x89, 0x44, 0x24, 0x08]);
    c.jump(retry);
    c.bind(done);
    c.emit(&[0x48, 0x83, 0xc4, 0x28]);
    c.bind(zero);
    c.emit(&[0x31, 0xc0, 0xc3]);
}

fn windows_sleep(c: &mut Code, rt: &Runtime, error: Label, monotonic: Label) {
    let done = c.label();
    let zero = c.label();
    let retry = c.label();
    let rounded = c.label();
    let bounded = c.label();
    c.emit(&[0x48, 0x85, 0xc0]);
    c.branch(Cond::Equal, zero);
    c.emit(&[0x48, 0x83, 0xec, 0x38, 0x48, 0x89, 0x44, 0x24, 0x20]); // requested nanos
    c.call(monotonic);
    c.emit(&[0x48, 0x89, 0x44, 0x24, 0x28]); // start
    c.bind(retry);
    c.call(monotonic);
    c.emit(&[0x48, 0x2b, 0x44, 0x24, 0x28]); // elapsed, times are nonnegative
    c.branch(Cond::Negative, error);
    c.emit(&[0x48, 0x8b, 0x4c, 0x24, 0x20, 0x48, 0x29, 0xc1]); // remaining=requested-elapsed
    c.branch(Cond::LessEqual, done);
    c.emit(&[0x48, 0x89, 0xc8, 0x31, 0xd2, 0xb9]);
    c.emit(&1_000_000_u32.to_le_bytes());
    c.emit(&[0x48, 0xf7, 0xf1, 0x48, 0x85, 0xd2]); // ceil remaining -> ms
    c.branch(Cond::Equal, rounded);
    c.emit(&[0x48, 0xff, 0xc0]);
    c.bind(rounded);
    c.emit(&[0x48, 0x3d, 0xff, 0xff, 0xff, 0x7f]); // finite chunk (not INFINITE)
    c.branch(Cond::BelowEqual, bounded);
    c.constant(0x7fff_ffff);
    c.bind(bounded);
    c.emit(&[0x89, 0xc1]); // DWORD timeout
    c.call_import(rt.imports[WIN_SLEEP]);
    c.jump(retry);
    c.bind(done);
    c.emit(&[0x48, 0x83, 0xc4, 0x38]);
    c.bind(zero);
    c.emit(&[0x31, 0xc0, 0xc3]);
}
