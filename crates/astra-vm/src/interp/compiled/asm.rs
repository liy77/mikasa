//! The few x86-64 instructions that compiled dynamic code uses. RBX holds the
//! context and R12 the operand slots of the running function.

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Label(usize);

#[derive(Clone, Copy)]
#[repr(u8)]
pub(super) enum Cond {
    Overflow = 0x0,
    Equal = 0x4,
    NotEqual = 0x5,
    Sign = 0x8,
    Less = 0xc,
    GreaterEqual = 0xd,
    LessEqual = 0xe,
    Greater = 0xf,
}

#[derive(Default)]
pub(super) struct Asm {
    bytes: Vec<u8>,
    labels: Vec<Option<usize>>,
    fixups: Vec<(usize, Label)>,
}

impl Asm {
    pub fn here(&self) -> u32 {
        self.bytes.len() as u32
    }

    fn emit(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    fn imm(&mut self, n: u32) {
        self.emit(&n.to_le_bytes());
    }

    pub fn label(&mut self) -> Label {
        self.labels.push(None);
        Label(self.labels.len() - 1)
    }

    pub fn bind(&mut self, label: Label) {
        self.labels[label.0] = Some(self.bytes.len());
    }

    fn relative(&mut self, label: Label) {
        self.fixups.push((self.bytes.len(), label));
        self.imm(0);
    }

    pub fn jump(&mut self, label: Label) {
        self.emit(&[0xe9]);
        self.relative(label);
    }

    pub fn branch(&mut self, cond: Cond, label: Label) {
        self.emit(&[0x0f, 0x80 + cond as u8]);
        self.relative(label);
    }

    /// `entry(context) -> status` in the Windows x64 convention.
    pub fn enter(&mut self) {
        while !self.bytes.len().is_multiple_of(16) {
            self.emit(&[0xcc]);
        }
        self.emit(&[0x53, 0x41, 0x54]); // push rbx; push r12
        self.emit(&[0x48, 0x83, 0xec, 0x28]); // sub rsp, 40
        self.emit(&[0x48, 0x89, 0xcb]); // mov rbx, rcx
        self.emit(&[0x4c, 0x8b, 0x63, 0x08]); // mov r12, [rbx+8]
    }

    pub fn leave(&mut self) {
        self.emit(&[0x48, 0x83, 0xc4, 0x28]); // add rsp, 40
        self.emit(&[0x41, 0x5c, 0x5b, 0xc3]); // pop r12; pop rbx; ret
    }

    pub fn status(&mut self, n: i32) {
        self.emit(&[0xb8]);
        self.imm(n as u32);
        self.emit(&[0x48, 0x98]); // cdqe
    }

    /// Calls the runtime; EAX holds its answer and the flags describe it.
    pub fn call(&mut self, op: u32, site: u32, depth: u32) {
        self.emit(&[0x48, 0x89, 0xd9]); // mov rcx, rbx
        self.emit(&[0xba]);
        self.imm(op);
        self.emit(&[0x41, 0xb8]);
        self.imm(site);
        self.emit(&[0x41, 0xb9]);
        self.imm(depth);
        self.emit(&[0xff, 0x13]); // call [rbx]
        self.emit(&[0x85, 0xc0]); // test eax, eax
    }

    /// An instruction on `[r12 + offset]` with `reg` in the ModRM field.
    fn slot(&mut self, rex: u8, opcode: &[u8], reg: u8, offset: u32) {
        self.emit(&[rex]);
        self.emit(opcode);
        self.emit(&[0x84 | (reg << 3), 0x24]);
        self.imm(offset);
    }

    fn at(slot: u32, field: u32) -> u32 {
        slot * 16 + field * 8
    }

    pub fn store_tag(&mut self, slot: u32, tag: u32) {
        self.slot(0x49, &[0xc7], 0, Self::at(slot, 0));
        self.imm(tag);
    }

    pub fn store_bits(&mut self, slot: u32, bits: i64) {
        if let Ok(small) = i32::try_from(bits) {
            self.slot(0x49, &[0xc7], 0, Self::at(slot, 1));
            self.imm(small as u32);
        } else {
            self.emit(&[0x48, 0xb8]);
            self.emit(&bits.to_le_bytes());
            self.store_rax(slot);
        }
    }

    pub fn expect_tag(&mut self, slot: u32, tag: u8, otherwise: Label) {
        self.slot(0x49, &[0x83], 7, Self::at(slot, 0));
        self.emit(&[tag]);
        self.branch(Cond::NotEqual, otherwise);
    }

    pub fn load_rax(&mut self, slot: u32) {
        self.slot(0x49, &[0x8b], 0, Self::at(slot, 1));
    }

    pub fn store_rax(&mut self, slot: u32) {
        self.slot(0x49, &[0x89], 0, Self::at(slot, 1));
    }

    /// `op rax, [slot]`
    pub fn with(&mut self, opcode: &[u8], slot: u32) {
        self.slot(0x49, opcode, 0, Self::at(slot, 1));
    }

    pub fn boolean(&mut self, cond: Cond) {
        self.emit(&[0x0f, 0x90 + cond as u8, 0xc0, 0x0f, 0xb6, 0xc0]);
    }

    pub fn flip(&mut self) {
        self.emit(&[0x48, 0x83, 0xf0, 0x01]); // xor rax, 1
    }

    pub fn test(&mut self) {
        self.emit(&[0x48, 0x85, 0xc0]);
    }

    pub fn finish(mut self) -> Result<Vec<u8>, String> {
        for (at, label) in self.fixups {
            let to = self.labels[label.0].ok_or("internal: unbound label in dynamic code")?;
            let disp = i32::try_from(to as i64 - (at as i64 + 4))
                .map_err(|_| "dynamic code is too large")?;
            self.bytes[at..at + 4].copy_from_slice(&disp.to_le_bytes());
        }
        Ok(self.bytes)
    }
}
