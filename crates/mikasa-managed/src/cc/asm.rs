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

#[derive(Default)]
pub struct Asm {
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
    pub fn label(&mut self) -> L {
        self.labels.push(None);
        L(self.labels.len() - 1)
    }
    pub fn bind(&mut self, l: L) {
        self.labels[l.0] = Some(self.code.len());
    }
    pub fn bound(&self, l: L) -> bool {
        self.labels[l.0].is_some()
    }
    pub fn at(&self, l: L) -> usize {
        self.labels[l.0].expect("unbound label")
    }
    /// Drops the code emitted after `len`.
    pub fn rewind(&mut self, len: usize) {
        self.code.truncate(len);
        self.fixups.retain(|f| f.0 < len);
        self.offsets.retain(|f| f.0 < len);
    }
    pub fn raw(&mut self, x: &[u8]) {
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
        self.rr(0x89, src, dst);
    }
    pub fn imm(&mut self, dst: R, v: u64) {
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
        self.mem(0x8B, dst, base, off);
    }
    pub fn store(&mut self, base: R, off: i32, src: R) {
        self.mem(0x89, src, base, off);
    }
    pub fn lea(&mut self, dst: R, base: R, off: i32) {
        self.mem(0x8D, dst, base, off);
    }
    pub fn add(&mut self, d: R, s: R) {
        self.rr(0x01, s, d);
    }
    pub fn sub(&mut self, d: R, s: R) {
        self.rr(0x29, s, d);
    }
    pub fn and(&mut self, d: R, s: R) {
        self.rr(0x21, s, d);
    }
    pub fn or(&mut self, d: R, s: R) {
        self.rr(0x09, s, d);
    }
    pub fn xor(&mut self, d: R, s: R) {
        self.rr(0x31, s, d);
    }
    pub fn imul(&mut self, d: R, s: R) {
        self.rex(d.0, s.0);
        self.b(&[0x0F, 0xAF, 0xC0 | ((d.0 & 7) << 3) | (s.0 & 7)]);
    }
    pub fn sar1(&mut self, d: R) {
        self.rex(0, d.0);
        self.b(&[0xD1, 0xF8 | (d.0 & 7)]);
    }
    pub fn cmp(&mut self, a: R, b: R) {
        self.rr(0x39, b, a);
    }
    pub fn cmp_imm(&mut self, a: R, v: i32) {
        self.rex(0, a.0);
        self.b(&[0x81, 0xF8 | (a.0 & 7)]);
        self.d(v);
    }
    pub fn test_imm(&mut self, a: R, v: i32) {
        self.rex(0, a.0);
        self.b(&[0xF7, 0xC0 | (a.0 & 7)]);
        self.d(v);
    }
    pub fn add_imm(&mut self, a: R, v: i32) {
        self.rex(0, a.0);
        self.b(&[0x81, 0xC0 | (a.0 & 7)]);
        self.d(v);
    }
    pub fn sub_imm(&mut self, a: R, v: i32) {
        self.rex(0, a.0);
        self.b(&[0x81, 0xE8 | (a.0 & 7)]);
        self.d(v);
    }
    pub fn setcc(&mut self, cc: u8) {
        // setcc al; movzx eax, al
        self.b(&[0x0F, cc + 0x10, 0xC0, 0x0F, 0xB6, 0xC0]);
    }
    pub fn jmp(&mut self, l: L) {
        self.b(&[0xE9]);
        self.rel(l);
    }
    pub fn jcc(&mut self, cc: u8, l: L) {
        self.b(&[0x0F, cc]);
        self.rel(l);
    }
    pub fn call(&mut self, l: L) {
        self.b(&[0xE8]);
        self.rel(l);
    }
    pub fn call_mem(&mut self, base: R, off: i32) {
        if base.0 >= 8 {
            self.b(&[0x41]);
        }
        self.b(&[0xFF, 0x90 | (base.0 & 7)]);
        self.d(off);
    }
    pub fn push(&mut self, r: R) {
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
        // mov r11d, imm32
        self.b(&[0x41, 0xBB]);
        let at = self.code.len();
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
        if dst.0 >= 8 {
            self.b(&[0x41]);
        }
        self.b(&[0xB8 + (dst.0 & 7)]);
        self.offsets.push((self.code.len(), l));
        self.d(0);
    }
    pub fn patch(&mut self, at: usize, v: i32) {
        self.code[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    pub fn align(&mut self) {
        while !self.code.len().is_multiple_of(16) {
            self.b(&[0xCC]);
        }
    }
    pub fn finish(mut self) -> Vec<u8> {
        for (at, l) in std::mem::take(&mut self.fixups) {
            let to = self.at(l) as i64;
            self.patch(at, (to - (at as i64 + 4)) as i32);
        }
        for (at, l) in std::mem::take(&mut self.offsets) {
            let to = self.at(l) as i32;
            self.patch(at, to);
        }
        self.code
    }
}
