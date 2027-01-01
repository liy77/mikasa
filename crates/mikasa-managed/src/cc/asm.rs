//! Minimal x86-64 encoder.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct R(pub u8);
pub const RAX: R = R(0);
pub const RCX: R = R(1);
pub const RDX: R = R(2);
pub const RSP: R = R(4);
pub const RBP: R = R(5);
pub const R8: R = R(8);
pub const R9: R = R(9);
pub const R10: R = R(10);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct L(usize);

impl L {
    /// The number `Ins` uses for this label.
    pub fn index(self) -> usize {
        self.0
    }
}

/// One instruction, as the LLVM backend reads it.
#[derive(Clone, Copy)]
pub enum Ins {
    Bind(usize),
    Push,
    Enter,
    Mov(R, R),
    Imm(R, u64),
    Load(R, R, i32),
    Store(R, i32, R),
    Lea(R, R, i32),
    Op(&'static str, R, R),
    OpImm(&'static str, R, i32),
    Sar1(R),
    Cmp(R, R),
    CmpImm(R, i32),
    TestImm(R, i32),
    Set(u8),
    Jmp(usize),
    Jcc(u8, usize),
    Call(usize),
    CallMem(R, i32),
    Ret,
    Offset(R, usize),
    Raw,
}

#[derive(Default)]
pub struct Asm {
    pub ins: Vec<Ins>,
    /// Frame sizes, with the position in `ins` where each was reserved.
    pub frames: Vec<(usize, i32)>,
    /// Set when the output is LLVM IR: `at` then returns a position in `table`.
    pub llvm: bool,
    pub table: std::cell::RefCell<Vec<usize>>,
    reserved: Vec<(usize, usize)>,
    /// Machine code the LLVM backend carries over as it is: first byte, end, label.
    pub kernels: Vec<(usize, usize, usize)>,
    pub code: Vec<u8>,
    labels: Vec<Option<usize>>,
    fixups: Vec<(usize, L)>,
    offsets: Vec<(usize, L)>,
}

pub const JE: u8 = 0x84;
pub const JNE: u8 = 0x85;
pub const JO: u8 = 0x80;
pub const JL: u8 = 0x8C;
pub const JGE: u8 = 0x8D;
pub const JLE: u8 = 0x8E;
pub const JG: u8 = 0x8F;

impl Asm {
    /// Marks a function that has no `push rbp` prologue.
    pub fn enter(&mut self) {
        self.ins.push(Ins::Enter);
    }
    pub fn label(&mut self) -> L {
        self.labels.push(None);
        L(self.labels.len() - 1)
    }
    pub fn bind(&mut self, l: L) {
        self.ins.push(Ins::Bind(l.0));
        self.labels[l.0] = Some(self.code.len());
    }
    pub fn bound(&self, l: L) -> bool {
        self.labels[l.0].is_some()
    }
    pub fn at(&self, l: L) -> usize {
        if self.llvm {
            let mut table = self.table.borrow_mut();
            return table.iter().position(|x| *x == l.0).unwrap_or_else(|| {
                table.push(l.0);
                table.len() - 1
            });
        }
        self.labels[l.0].expect("unbound label")
    }
    /// Drops the code emitted after `len`.
    pub fn rewind(&mut self, len: usize) {
        self.code.truncate(len);
        self.fixups.retain(|f| f.0 < len);
        self.offsets.retain(|f| f.0 < len);
        self.reserved.retain(|r| r.0 < len);
    }
    pub fn raw(&mut self, x: &[u8]) {
        self.ins.push(Ins::Raw);
        self.b(x);
    }
    fn b(&mut self, x: &[u8]) {
        self.code.extend_from_slice(x);
    }
    fn d(&mut self, x: i32) {
        self.b(&x.to_le_bytes());
    }
    fn rex(&mut self, r: u8, rm: u8) {
        self.b(&[0x48 | ((r >> 3) << 2) | (rm >> 3)]);
    }
    fn rr(&mut self, op: u8, r: R, rm: R) {
        self.rex(r.0, rm.0);
        self.b(&[op, 0xC0 | ((r.0 & 7) << 3) | (rm.0 & 7)]);
    }
    pub fn mem(&mut self, op: u8, r: R, base: R, off: i32) {
        self.rex(r.0, base.0);
        self.b(&[op, 0x80 | ((r.0 & 7) << 3) | (base.0 & 7)]);
        if base.0 & 7 == 4 {
            self.b(&[0x24]);
        }
        self.d(off);
    }
    fn rel(&mut self, l: L) {
        self.fixups.push((self.code.len(), l));
        self.d(0);
    }
    pub fn mov(&mut self, dst: R, src: R) {
        self.ins.push(Ins::Mov(dst, src));
        self.rr(0x89, src, dst);
    }
    pub fn imm(&mut self, dst: R, v: u64) {
        self.ins.push(Ins::Imm(dst, v));
        if v <= u32::MAX as u64 {
            if dst.0 >= 8 {
                self.b(&[0x41]);
            }
            self.b(&[0xB8 + (dst.0 & 7)]);
            self.d(v as u32 as i32);
        } else {
            self.rex(0, dst.0);
            self.b(&[0xB8 + (dst.0 & 7)]);
            self.b(&v.to_le_bytes());
        }
    }
    pub fn load(&mut self, dst: R, base: R, off: i32) {
        self.ins.push(Ins::Load(dst, base, off));
        self.mem(0x8B, dst, base, off);
    }
    pub fn store(&mut self, base: R, off: i32, src: R) {
        self.ins.push(Ins::Store(base, off, src));
        self.mem(0x89, src, base, off);
    }
    pub fn lea(&mut self, dst: R, base: R, off: i32) {
        self.ins.push(Ins::Lea(dst, base, off));
        self.mem(0x8D, dst, base, off);
    }
    pub fn add(&mut self, d: R, s: R) {
        self.ins.push(Ins::Op("add", d, s));
        self.rr(0x01, s, d);
    }
    pub fn sub(&mut self, d: R, s: R) {
        self.ins.push(Ins::Op("sub", d, s));
        self.rr(0x29, s, d);
    }
    pub fn and(&mut self, d: R, s: R) {
        self.ins.push(Ins::Op("and", d, s));
        self.rr(0x21, s, d);
    }
    pub fn or(&mut self, d: R, s: R) {
        self.ins.push(Ins::Op("or", d, s));
        self.rr(0x09, s, d);
    }
    pub fn xor(&mut self, d: R, s: R) {
        self.ins.push(Ins::Op("xor", d, s));
        self.rr(0x31, s, d);
    }
    pub fn imul(&mut self, d: R, s: R) {
        self.ins.push(Ins::Op("mul", d, s));
        self.rex(d.0, s.0);
        self.b(&[0x0F, 0xAF, 0xC0 | ((d.0 & 7) << 3) | (s.0 & 7)]);
    }
    pub fn sar1(&mut self, d: R) {
        self.ins.push(Ins::Sar1(d));
        self.rex(0, d.0);
        self.b(&[0xD1, 0xF8 | (d.0 & 7)]);
    }
    pub fn cmp(&mut self, a: R, b: R) {
        self.ins.push(Ins::Cmp(a, b));
        self.rr(0x39, b, a);
    }
    pub fn cmp_imm(&mut self, a: R, v: i32) {
        self.ins.push(Ins::CmpImm(a, v));
        self.rex(0, a.0);
        self.b(&[0x81, 0xF8 | (a.0 & 7)]);
        self.d(v);
    }
    pub fn test_imm(&mut self, a: R, v: i32) {
        self.ins.push(Ins::TestImm(a, v));
        self.rex(0, a.0);
        self.b(&[0xF7, 0xC0 | (a.0 & 7)]);
        self.d(v);
    }
    pub fn add_imm(&mut self, a: R, v: i32) {
        self.ins.push(Ins::OpImm("add", a, v));
        self.rex(0, a.0);
        self.b(&[0x81, 0xC0 | (a.0 & 7)]);
        self.d(v);
    }
    pub fn sub_imm(&mut self, a: R, v: i32) {
        self.ins.push(Ins::OpImm("sub", a, v));
        self.rex(0, a.0);
        self.b(&[0x81, 0xE8 | (a.0 & 7)]);
        self.d(v);
    }
    pub fn setcc(&mut self, cc: u8) {
        self.ins.push(Ins::Set(cc));
        // setcc al; movzx eax, al
        self.b(&[0x0F, cc + 0x10, 0xC0, 0x0F, 0xB6, 0xC0]);
    }
    pub fn jmp(&mut self, l: L) {
        self.ins.push(Ins::Jmp(l.0));
        self.b(&[0xE9]);
        self.rel(l);
    }
    pub fn jcc(&mut self, cc: u8, l: L) {
        self.ins.push(Ins::Jcc(cc, l.0));
        self.b(&[0x0F, cc]);
        self.rel(l);
    }
    pub fn call(&mut self, l: L) {
        self.ins.push(Ins::Call(l.0));
        self.b(&[0xE8]);
        self.rel(l);
    }
    pub fn call_mem(&mut self, base: R, off: i32) {
        self.ins.push(Ins::CallMem(base, off));
        if base.0 >= 8 {
            self.b(&[0x41]);
        }
        self.b(&[0xFF, 0x90 | (base.0 & 7)]);
        self.d(off);
    }
    pub fn push(&mut self, r: R) {
        self.ins.push(Ins::Push);
        if r.0 >= 8 {
            self.b(&[0x41]);
        }
        self.b(&[0x50 + (r.0 & 7)]);
    }
    pub fn pop(&mut self, r: R) {
        if r.0 >= 8 {
            self.b(&[0x41]);
        }
        self.b(&[0x58 + (r.0 & 7)]);
    }
    pub fn ret(&mut self) {
        self.ins.push(Ins::Ret);
        self.b(&[0xC3]);
    }
    /// `sub rsp, imm32` whose immediate is patched later.
    pub fn reserve(&mut self) -> usize {
        self.b(&[0x48, 0x81, 0xEC]);
        let at = self.code.len();
        self.d(0);
        at
    }
    /// Reserves a frame of any size, touching each page. Returns the patch site.
    pub fn reserve_probed(&mut self) -> usize {
        let started = self.ins.len();
        // mov r11d, imm32
        self.b(&[0x41, 0xBB]);
        let at = self.code.len();
        self.reserved.push((at, started));
        self.d(0);
        // top: cmp r11, 4096; jb done; sub rsp, 4096; or qword [rsp], 0; sub r11, 4096; jmp top
        let top = self.code.len();
        self.b(&[0x49, 0x81, 0xFB, 0x00, 0x10, 0x00, 0x00]);
        self.b(&[0x72, 0x15]);
        self.b(&[0x48, 0x81, 0xEC, 0x00, 0x10, 0x00, 0x00]);
        self.b(&[0x48, 0x83, 0x0C, 0x24, 0x00]);
        self.b(&[0x49, 0x81, 0xEB, 0x00, 0x10, 0x00, 0x00]);
        let back = top as i64 - (self.code.len() as i64 + 2);
        self.b(&[0xEB, back as i8 as u8]);
        // done: sub rsp, r11
        self.b(&[0x4C, 0x29, 0xDC]);
        at
    }
    /// Loads the code offset of `l` into `dst`.
    pub fn offset_of(&mut self, dst: R, l: L) {
        self.ins.push(Ins::Offset(dst, l.0));
        if dst.0 >= 8 {
            self.b(&[0x41]);
        }
        self.b(&[0xB8 + (dst.0 & 7)]);
        self.offsets.push((self.code.len(), l));
        self.d(0);
    }
    /// Runs `emit` for the function at `l`, keeping its bytes out of the IR.
    pub fn kernel<T>(&mut self, mark: (usize, usize), l: L, value: T) -> T {
        let (ins, code) = mark;
        self.ins.truncate(ins);
        self.frames.retain(|f| f.0 < ins);
        // Alignment padding comes before the label and is not part of the kernel.
        let start = self.labels[l.0].unwrap_or(code);
        self.kernels.push((start, self.code.len(), l.0));
        value
    }
    pub fn mark(&self) -> (usize, usize) {
        (self.ins.len(), self.code.len())
    }

    /// The kernels as module level assembly, each behind an entry that loads the runtime
    /// context into r15.
    pub fn kernel_assembly(&self) -> String {
        use std::fmt::Write;
        let inside = |at: usize| self.kernels.iter().any(|k| (k.0..k.1).contains(&at));
        let targets: std::collections::BTreeSet<usize> = self
            .fixups
            .iter()
            .filter(|f| inside(f.0))
            .filter_map(|f| self.labels[f.1 .0])
            .collect();
        let mut out = String::new();
        let mut line = |s: String| {
            let _ = writeln!(out, "module asm \"{s}\"");
        };
        for &(start, end, label) in &self.kernels {
            line(".text".into());
            line(format!(".globl mikasa_k{label}"));
            line(format!("mikasa_k{label}:"));
            line("pushq %r15".into());
            line("movq mikasa_ctx(%rip), %r15".into());
            // Kernels take their arguments where Windows passes them.
            if !cfg!(windows) {
                line("movq %rdi, %rcx".into());
                line("movq %rdx, %r8".into());
                line("movq %rsi, %rdx".into());
            }
            line(format!("callq Lk{start}"));
            line("popq %r15".into());
            line("retq".into());
            line(".p2align 4".into());
            line(format!("Lk{start}:"));
            let mut at = start;
            while at < end {
                if at != start && targets.contains(&at) {
                    line(format!("Lk{at}:"));
                }
                if let Some(f) = self.fixups.iter().find(|f| f.0 == at) {
                    let to = self.labels[f.1 .0].expect("unbound label");
                    line(format!(".long Lk{to} - . - 4"));
                    at += 4;
                    continue;
                }
                line(format!(".byte {}", self.code[at]));
                at += 1;
            }
        }
        out
    }
    pub fn patch(&mut self, at: usize, v: i32) {
        if let Some(r) = self.reserved.iter().find(|r| r.0 == at) {
            self.frames.push((r.1, v));
        }
        self.code[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    pub fn align(&mut self) {
        while !self.code.len().is_multiple_of(16) {
            self.b(&[0xCC]);
        }
    }
    pub fn finish(mut self) -> Vec<u8> {
        for (at, l) in std::mem::take(&mut self.fixups) {
            let to = self.labels[l.0].expect("unbound label") as i64;
            self.patch(at, (to - (at as i64 + 4)) as i32);
        }
        for (at, l) in std::mem::take(&mut self.offsets) {
            let to = self.labels[l.0].expect("unbound label") as i32;
            self.patch(at, to);
        }
        self.code
    }
}
