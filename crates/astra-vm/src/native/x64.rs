//! Tiny x86-64 assembler for the instructions used by the scalar backend.
//! User data only goes into fixed-width operands and the constant pool. A
//! label is an index into a private table, never a user-supplied address.
use std::collections::HashMap;

#[derive(Clone, Copy)]
pub(super) struct Label(usize);

/// Shared encoding of the low nibble of Jcc and SETcc.
#[derive(Clone, Copy)]
#[repr(u8)]
pub(super) enum Cond {
    Overflow = 0,
    Below = 2,
    AboveEqual = 3,
    Equal = 4,
    NotEqual = 5,
    BelowEqual = 6,
    Above = 7,
    NonNegative = 9,
    Negative = 8,
    Less = 12,
    GreaterEqual = 13,
    LessEqual = 14,
    Greater = 15,
}

impl Cond {
    pub fn inverse(self) -> Self {
        match self {
            Self::Equal => Self::NotEqual,
            Self::NotEqual => Self::Equal,
            Self::Less => Self::GreaterEqual,
            Self::GreaterEqual => Self::Less,
            Self::LessEqual => Self::Greater,
            Self::Greater => Self::LessEqual,
            _ => unreachable!("only language comparisons are inverted"),
        }
    }
}

/// Group-1 integer instructions operating on RAX and a sign-extended immediate.
#[derive(Clone, Copy)]
#[repr(u8)]
pub(super) enum Accumulate {
    Add = 0,
    Or = 1,
    And = 4,
    Sub = 5,
    Xor = 6,
    Compare = 7,
}

/// A positive 1-based slot number in the current fixed-size RBP frame.
#[derive(Clone, Copy)]
pub(super) struct Slot(pub u32);

#[derive(Default)]
pub(super) struct Code {
    bytes: Vec<u8>,
    labels: Vec<Option<usize>>,
    fixups: Vec<(usize, Label)>,
    // Each distinct string has a single identity, so equality can compare
    // addresses. The vec (not hash iteration) controls output order.
    literals: Vec<(Label, String)>,
    interned: HashMap<String, Label>,
    // A fixed mapping for the entire frame, including every control-flow
    // join. We do not assume that a register still contains a prior RAX.
    register_slots: bool,
}

impl Code {
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn emit(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    pub fn label(&mut self) -> Label {
        let index = self.labels.len();
        self.labels.push(None);
        Label(index)
    }

    pub fn bind(&mut self, label: Label) {
        self.bind_at(label, self.len());
    }

    pub fn bind_at(&mut self, label: Label, position: usize) {
        debug_assert!(self.labels[label.0].is_none());
        self.labels[label.0] = Some(position);
    }

    pub fn relative(&mut self, label: Label) {
        self.fixups.push((self.len(), label));
        self.emit(&[0; 4]);
    }

    pub fn jump(&mut self, label: Label) {
        self.emit(&[0xe9]);
        self.relative(label);
    }

    pub fn branch(&mut self, cond: Cond, label: Label) {
        self.emit(&[0x0f, 0x80 + cond as u8]);
        self.relative(label);
    }

    pub fn boolean(&mut self, cond: Cond) {
        self.emit(&[0x0f, 0x90 + cond as u8, 0xc0, 0x0f, 0xb6, 0xc0]); // setcc al; movzx eax,al
    }

    pub fn call(&mut self, label: Label) {
        self.emit(&[0xe8]);
        self.relative(label);
    }

    pub fn call_import(&mut self, label: Label) {
        self.emit(&[0xff, 0x15]); // call qword [rip + disp32]
        self.relative(label);
    }

    pub fn constant(&mut self, value: i64) {
        self.register_constant(0, value); // RAX
    }

    pub fn rhs_constant(&mut self, value: i64) {
        self.register_constant(1, value); // RCX
    }

    fn register_constant(&mut self, reg: u8, value: i64) {
        if let Ok(n) = u32::try_from(value) {
            self.emit(&[0xb8 + reg]); // mov reg32, imm32 (zero extends)
            self.emit(&n.to_le_bytes());
        } else if let Ok(n) = i32::try_from(value) {
            self.emit(&[0x48, 0xc7, 0xc0 + reg]); // mov reg64, sign-extended imm32
            self.emit(&n.to_le_bytes());
        } else {
            self.emit(&[0x48, 0xb8 + reg]); // movabs reg64, imm64
            self.emit(&value.to_le_bytes());
        }
    }

    pub fn accumulate(&mut self, operation: Accumulate, rhs: i32) {
        let operation = operation as u8;
        if let Ok(short) = i8::try_from(rhs) {
            self.emit(&[0x48, 0x83, 0xc0 | (operation << 3), short as u8]);
        } else {
            // Accumulator opcode saves a ModR/M byte over 81 /operation.
            self.emit(&[0x48, 0x05 | (operation << 3)]);
            self.emit(&rhs.to_le_bytes());
        }
    }

    /// Update a promoted binding, or compare it in place. Checked arithmetic
    /// must test OF immediately, just as for the RAX form.
    pub fn slot_immediate(&mut self, slot: Slot, operation: Accumulate, rhs: i32) -> bool {
        let Some(reg) = self.register(slot) else {
            return false;
        };
        let rex = 0x48 | (reg >> 3);
        let operand = 0xc0 | ((operation as u8) << 3) | (reg & 7);
        if let Ok(short) = i8::try_from(rhs) {
            self.emit(&[rex, 0x83, operand, short as u8]);
        } else {
            self.emit(&[rex, 0x81, operand]);
            self.emit(&rhs.to_le_bytes());
        }
        true
    }

    pub fn multiply_immediate(&mut self, rhs: i32) {
        if let Ok(short) = i8::try_from(rhs) {
            self.emit(&[0x48, 0x6b, 0xc0, short as u8]); // imul rax, rax, imm8
        } else {
            self.emit(&[0x48, 0x69, 0xc0]); // imul rax, rax, imm32
            self.emit(&rhs.to_le_bytes());
        }
    }

    pub fn string(&mut self, value: &str) {
        let label = match self.interned.get(value) {
            Some(label) => *label,
            None => {
                let label = self.label();
                self.literals.push((label, value.to_owned()));
                self.interned.insert(value.to_owned(), label);
                label
            }
        };
        self.emit(&[0x48, 0x8d, 0x05]); // lea rax,[rip+constant]
        self.relative(label);
    }

    pub fn finish_pool(&mut self) -> Result<(), String> {
        for (label, value) in std::mem::take(&mut self.literals) {
            self.bind(label);
            let len = u32::try_from(value.len()).map_err(|_| "string literal too large")?;
            self.emit(&len.to_le_bytes());
            self.emit(value.as_bytes());
        }
        Ok(())
    }

    pub fn link(mut self) -> Result<Vec<u8>, String> {
        if self.len() > i32::MAX as usize {
            return Err("native image exceeds signed 32-bit address range".into());
        }
        for (at, label) in self.fixups {
            let target = self.labels[label.0].ok_or("internal: unbound native label")?;
            let disp = i32::try_from(target as i64 - (at + 4) as i64)
                .map_err(|_| "relative branch out of range")?;
            self.bytes[at..at + 4].copy_from_slice(&disp.to_le_bytes());
        }
        Ok(self.bytes)
    }

    fn register(&self, slot: Slot) -> Option<u8> {
        // These are nonvolatile across our runtime and the Windows x64 ABI.
        // Never allocate R15, which holds the stack budget.
        if self.register_slots {
            match slot.0 {
                1 => Some(3),  // RBX
                2 => Some(12), // R12
                3 => Some(13), // R13
                4 => Some(14), // R14
                _ => None,
            }
        } else {
            None
        }
    }

    fn frame_op(&mut self, opcode: &[u8], reg: u8, slot: Slot) {
        if let Some(location) = self.register(slot) {
            // Register form of the same instruction. Only the r/m field
            // changes: REX.B selects R12..R14 instead of a memory operand.
            self.bytes.push(opcode[0] | (location >> 3));
            self.emit(&opcode[1..]);
            self.bytes.push(0xc0 | (reg << 3) | (location & 7));
        } else {
            self.stack_op(opcode, reg, slot);
        }
    }

    // Prefer the compact form for the first 16 locals. Use disp32 beyond it.
    fn stack_op(&mut self, opcode: &[u8], reg: u8, slot: Slot) {
        let disp = -8 * slot.0 as i32;
        self.emit(opcode);
        if let Ok(short) = i8::try_from(disp) {
            self.emit(&[0x45 | (reg << 3), short as u8]);
        } else {
            self.emit(&[0x85 | (reg << 3)]);
            self.emit(&disp.to_le_bytes());
        }
    }

    pub fn load(&mut self, slot: Slot) {
        self.frame_op(&[0x48, 0x8b], 0, slot);
    } // rax <- [rbp-offset]
    pub fn store(&mut self, slot: Slot) {
        self.frame_op(&[0x48, 0x89], 0, slot);
    } // [rbp-offset] <- rax
    pub fn compare(&mut self, slot: Slot) {
        self.frame_op(&[0x48, 0x3b], 0, slot);
    } // cmp rax,[rbp-offset]
    pub fn rhs_load(&mut self, slot: Slot) {
        self.frame_op(&[0x48, 0x8b], 1, slot);
    } // rcx <- [rbp-offset]
    pub fn rhs_store(&mut self, slot: Slot) {
        self.frame_op(&[0x48, 0x89], 1, slot);
    } // [rbp-offset] <- rcx
    pub fn accumulate_slot(&mut self, op: Accumulate, slot: Slot) {
        // The ordinary integer register/memory form takes its rhs from the
        // slot. The group-1 opcode sequence matches Accumulate's discriminants.
        self.frame_op(&[0x48, 0x03 | ((op as u8) << 3)], 0, slot);
    }
    pub fn update_slot(&mut self, op: Accumulate, slot: Slot) {
        self.frame_op(&[0x48, 0x01 | ((op as u8) << 3)], 0, slot);
    } // [rbp-offset] op= rax
    pub fn multiply_slot(&mut self, slot: Slot) {
        self.frame_op(&[0x48, 0x0f, 0xaf], 0, slot);
    } // imul rax,[rbp-offset]
    pub fn store_argument(&mut self, slot: Slot) {
        // Calls with 3+ arguments need an addressable contiguous array, even
        // when their temporary slot numbers lie in the promoted range.
        self.stack_op(&[0x48, 0x89], 0, slot);
    }
    pub fn arguments(&mut self, slot: Slot) {
        self.stack_op(&[0x4c, 0x8d], 0, slot);
    } // lea r8,[rbp-offset]

    pub fn step_counter(&mut self, counter: Slot, limit: Slot, overflow: Option<Label>) {
        if let Some(reg) = self.register(counter) {
            self.emit(&[0x48 | (reg >> 3), 0xff, 0xc0 | (reg & 7)]); // inc counter
            if let Some(done) = overflow {
                self.branch(Cond::Overflow, done);
            }
            let rex = 0x48 | ((reg >> 3) << 2);
            self.frame_op(&[rex, 0x3b], reg & 7, limit); // cmp counter,limit
        } else {
            self.load(counter);
            self.emit(&[0x48, 0xff, 0xc0]); // inc rax
            if let Some(done) = overflow {
                self.branch(Cond::Overflow, done);
            }
            self.store(counter);
            self.compare(limit);
        }
    }

    pub fn parameter(&mut self, n: u32) {
        let disp = -8 * n as i32;
        if disp == 0 {
            self.emit(&[0x49, 0x8b, 0x00]); // mov rax,[r8]
        } else if let Ok(short) = i8::try_from(disp) {
            self.emit(&[0x49, 0x8b, 0x40, short as u8]);
        } else {
            self.emit(&[0x49, 0x8b, 0x80]);
            self.emit(&disp.to_le_bytes());
        }
    }

    pub fn prologue(&mut self, stack_error: Label, register_slots: bool) -> usize {
        self.register_slots = register_slots;
        if self.register_slots {
            // Preserve the caller's four registers before establishing RBP.
            // Four pushes preserve alignment; the budget test below includes
            // their 32 bytes. Single-pass lowering may use any of the four.
            self.emit(&[0x53, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56]);
        }
        self.emit(&[0x55, 0x48, 0x89, 0xe5, 0x48, 0x81, 0xec]); // push rbp; mov rbp,rsp; sub rsp, ...
        let patch = self.len();
        self.emit(&[0; 4]);
        self.emit(&[0x4c, 0x39, 0xfc]); // cmp rsp,r15
        self.branch(Cond::Below, stack_error);
        patch
    }

    pub fn frame_size(&mut self, patch: usize, slots: u32) {
        let bytes = (8 * slots).next_multiple_of(16);
        self.bytes[patch..patch + 4].copy_from_slice(&bytes.to_le_bytes());
    }

    pub fn ret(&mut self) {
        self.bytes.push(0xc9); // leave
        if self.register_slots {
            self.emit(&[0x41, 0x5e, 0x41, 0x5d, 0x41, 0x5c, 0x5b]);
        }
        self.bytes.push(0xc3);
    }
}
