//! The AArch64 instructions the backend uses, with labels inside the text and
//! relocations for everything the platform linker places.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Label(usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(super) enum Cond {
    Eq = 0,
    Ne = 1,
    /// Unsigned greater or equal.
    Hs = 2,
    Mi = 4,
    /// Overflow.
    Vs = 6,
    /// Unsigned greater.
    Hi = 8,
    /// Unsigned less or equal, and an ordered float less or equal.
    Ls = 9,
    Ge = 10,
    Lt = 11,
    Gt = 12,
    Le = 13,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reach {
    /// BL to a function outside this object.
    Call,
    /// ADRP: the page of a datum.
    Page,
    /// ADD: its offset inside the page.
    PageOffset,
}

pub(super) struct Reloc {
    /// Byte offset of the instruction.
    pub at: u32,
    pub reach: Reach,
    pub symbol: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Undefined,
    Text(u32),
    Const(u32),
    Data(u32),
}

pub(super) struct Symbol {
    pub name: String,
    pub global: bool,
    pub place: Place,
}

/// Everything an object file holds, before a container format is chosen.
#[derive(Default)]
pub(super) struct Module {
    pub text: Vec<u32>,
    pub constants: Vec<u8>,
    pub data: Vec<u8>,
    pub symbols: Vec<Symbol>,
    pub relocs: Vec<Reloc>,
    labels: Vec<Option<usize>>,
    branches: Vec<(usize, Label)>,
    names: HashMap<String, usize>,
    strings: HashMap<String, usize>,
}

pub(super) const SP: u32 = 31;
pub(super) const ZERO: u32 = 31;
pub(super) const FP: u32 = 29;

impl Module {
    pub fn label(&mut self) -> Label {
        self.labels.push(None);
        Label(self.labels.len() - 1)
    }

    pub fn bind(&mut self, label: Label) {
        debug_assert!(self.labels[label.0].is_none());
        self.labels[label.0] = Some(self.text.len());
    }

    pub fn emit(&mut self, word: u32) {
        self.text.push(word);
    }

    /// An instruction of the form `op rd, rn, rm`.
    pub fn three(&mut self, op: u32, rd: u32, rn: u32, rm: u32) {
        self.emit(op | rm << 16 | rn << 5 | rd);
    }

    pub fn two(&mut self, op: u32, rd: u32, rn: u32) {
        self.emit(op | rn << 5 | rd);
    }

    pub fn mov(&mut self, rd: u32, rm: u32) {
        if rd != rm {
            self.three(0xaa00_0000, rd, ZERO, rm); // orr rd,xzr,rm
        }
    }

    pub fn constant(&mut self, rd: u32, value: i64) {
        let bits = value as u64;
        let half = |i: u32| (bits >> (16 * i)) as u32 & 0xffff;
        // Start from all ones when that leaves fewer halves to write.
        let ones = (0..4).filter(|&i| half(i) == 0xffff).count();
        let zeros = (0..4).filter(|&i| half(i) == 0).count();
        let (rest, first) = if ones > zeros {
            (0xffff, 0x9280_0000) // movn
        } else {
            (0, 0xd280_0000) // movz
        };
        let mut started = false;
        for i in 0..4 {
            let part = half(i);
            if part == rest {
                continue;
            }
            if started {
                self.emit(0xf280_0000 | i << 21 | part << 5 | rd); // movk
            } else {
                let part = if rest == 0 { part } else { !part & 0xffff };
                self.emit(first | i << 21 | part << 5 | rd);
                started = true;
            }
        }
        if !started {
            self.emit(first | rd);
        }
    }

    /// `ldr rt,[rn,#offset]`; the offset is a multiple of eight below 32 KiB.
    pub fn load(&mut self, rt: u32, rn: u32, offset: u32) {
        debug_assert!(offset.is_multiple_of(8) && offset < 32768);
        self.emit(0xf940_0000 | (offset / 8) << 10 | rn << 5 | rt);
    }

    pub fn store(&mut self, rt: u32, rn: u32, offset: u32) {
        debug_assert!(offset.is_multiple_of(8) && offset < 32768);
        self.emit(0xf900_0000 | (offset / 8) << 10 | rn << 5 | rt);
    }

    pub fn compare(&mut self, rn: u32, rm: u32) {
        self.three(0xeb00_0000, ZERO, rn, rm);
    }

    /// `cmp rn,#value` or `cmn rn,#-value`; false when it does not fit.
    pub fn compare_small(&mut self, rn: u32, value: i64) -> bool {
        let (op, size) = if value < 0 {
            (0xb100_0000, value.unsigned_abs())
        } else {
            (0xf100_0000, value as u64)
        };
        if size > 4095 {
            return false;
        }
        self.emit(op | (size as u32) << 10 | rn << 5 | ZERO);
        true
    }

    pub fn set(&mut self, rd: u32, cond: Cond) {
        self.emit(0x9a9f_07e0 | (cond as u32 ^ 1) << 12 | rd); // cset
    }

    fn emit_branch_to_label(&mut self, op: u32, label: Label) {
        self.branches.push((self.text.len(), label));
        self.emit(op);
    }

    pub fn jump(&mut self, label: Label) {
        self.emit_branch_to_label(0x1400_0000, label);
    }

    pub fn call(&mut self, label: Label) {
        self.emit_branch_to_label(0x9400_0000, label);
    }

    pub fn branch(&mut self, cond: Cond, label: Label) {
        self.emit_branch_to_label(0x5400_0000 | cond as u32, label);
    }

    pub fn if_zero(&mut self, rt: u32, label: Label) {
        self.emit_branch_to_label(0xb400_0000 | rt, label);
    }

    pub fn if_not_zero(&mut self, rt: u32, label: Label) {
        self.emit_branch_to_label(0xb500_0000 | rt, label);
    }

    pub fn symbol(&mut self, name: &str) -> usize {
        if let Some(&id) = self.names.get(name) {
            return id;
        }
        self.symbols.push(Symbol {
            name: name.to_owned(),
            global: true,
            place: Place::Undefined,
        });
        self.names.insert(name.to_owned(), self.symbols.len() - 1);
        self.symbols.len() - 1
    }

    pub fn define(&mut self, name: &str, global: bool, place: Place) -> usize {
        let id = self.symbol(name);
        self.symbols[id].place = place;
        self.symbols[id].global = global;
        id
    }

    pub fn here(&self) -> u32 {
        self.text.len() as u32 * 4
    }

    pub fn call_symbol(&mut self, name: &str) {
        let symbol = self.symbol(name);
        self.relocs.push(Reloc {
            at: self.here(),
            reach: Reach::Call,
            symbol,
        });
        self.emit(0x9400_0000);
    }

    /// The address of a datum of this object, in `rd`.
    pub fn address(&mut self, rd: u32, symbol: usize) {
        for (reach, word) in [
            (Reach::Page, 0x9000_0000 | rd),
            (Reach::PageOffset, 0x9100_0000 | rd << 5 | rd),
        ] {
            self.relocs.push(Reloc {
                at: self.here(),
                reach,
                symbol,
            });
            self.emit(word);
        }
    }

    /// A text literal: its length, then the bytes this symbol names, then a zero byte so
    /// that a C function can read it as it is.
    pub fn string(&mut self, text: &str) -> usize {
        if let Some(&id) = self.strings.get(text) {
            return id;
        }
        self.constants
            .extend_from_slice(&(text.len() as u64).to_le_bytes());
        let at = self.constants.len() as u32;
        self.constants.extend_from_slice(text.as_bytes());
        self.constants.push(0);
        while !self.constants.len().is_multiple_of(8) {
            self.constants.push(0);
        }
        let name = format!("mika.text.{}", self.strings.len());
        let id = self.define(&name, false, Place::Const(at));
        self.strings.insert(text.to_owned(), id);
        id
    }

    /// Writes the distances of the branches inside the text.
    pub fn resolve(&mut self) -> Result<(), String> {
        for (at, label) in std::mem::take(&mut self.branches) {
            let to = self.labels[label.0].ok_or("internal: unbound arm64 label")?;
            let distance = to as i64 - at as i64;
            let word = &mut self.text[at];
            // B and BL carry 26 bits; B.cond, CBZ and CBNZ carry 19.
            if *word & 0x7c00_0000 == 0x1400_0000 {
                if !(-(1 << 25)..1 << 25).contains(&distance) {
                    return Err("native program is too large for an arm64 branch".into());
                }
                *word |= distance as u32 & 0x03ff_ffff;
            } else {
                if !(-(1 << 18)..1 << 18).contains(&distance) {
                    return Err("native function is too large for an arm64 branch".into());
                }
                *word |= (distance as u32 & 0x7_ffff) << 5;
            }
        }
        Ok(())
    }
}
