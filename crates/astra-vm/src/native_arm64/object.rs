//! Relocatable object files: Mach-O for Apple systems, ELF for Linux.

use super::asm::{Module, Place, Reach};

#[derive(Clone, Copy)]
pub(super) struct Platform {
    /// `PLATFORM_*` of LC_BUILD_VERSION.
    pub id: u32,
    /// Lowest system version, as `major << 16 | minor << 8`.
    pub minimum: u32,
}

struct Bytes(Vec<u8>);

impl Bytes {
    fn u16(&mut self, n: u16) {
        self.0.extend_from_slice(&n.to_le_bytes());
    }
    fn u32(&mut self, n: u32) {
        self.0.extend_from_slice(&n.to_le_bytes());
    }
    fn u64(&mut self, n: u64) {
        self.0.extend_from_slice(&n.to_le_bytes());
    }
    fn name16(&mut self, name: &str) {
        let mut field = [0; 16];
        field[..name.len()].copy_from_slice(name.as_bytes());
        self.0.extend_from_slice(&field);
    }
    fn align(&mut self, to: usize) {
        while !self.0.len().is_multiple_of(to) {
            self.0.push(0);
        }
    }
}

/// Symbols as both formats want them: local ones, then defined, then undefined.
/// Returns that order and, for each symbol of the module, its position in it.
fn order(module: &Module) -> (Vec<usize>, Vec<u32>, usize, usize) {
    let class = |i: &usize| {
        let s = &module.symbols[*i];
        match (s.place, s.global) {
            (Place::Undefined, _) => 2,
            (_, true) => 1,
            _ => 0,
        }
    };
    let mut sorted: Vec<usize> = (0..module.symbols.len()).collect();
    sorted.sort_by_key(class);
    let mut position = vec![0; sorted.len()];
    for (at, &symbol) in sorted.iter().enumerate() {
        position[symbol] = at as u32;
    }
    let locals = sorted.iter().filter(|i| class(i) == 0).count();
    let defined = sorted.iter().filter(|i| class(i) == 1).count();
    (sorted, position, locals, defined)
}

fn words(text: &[u32]) -> Vec<u8> {
    text.iter().flat_map(|w| w.to_le_bytes()).collect()
}

pub(super) fn mach_o(module: &Module, platform: Platform) -> Vec<u8> {
    const SECTION: u32 = 80;
    let text = words(&module.text);
    let sections: [(&str, &str, &[u8], u32, u32); 3] = [
        ("__text", "__TEXT", &text, 2, 0x8000_0400), // pure and some instructions
        ("__const", "__TEXT", &module.constants, 3, 0),
        ("__data", "__DATA", &module.data, 3, 0),
    ];
    let segment = 72 + SECTION * sections.len() as u32;
    let commands = segment + 24 + 24 + 80;
    let start = (32 + commands).next_multiple_of(16);
    // Section addresses follow each other from zero, as the assembler lays them out.
    let mut address = 0u32;
    let placed: Vec<u32> = sections
        .iter()
        .map(|(_, _, bytes, align, _)| {
            address = address.next_multiple_of(1 << align);
            let at = address;
            address += bytes.len() as u32;
            at
        })
        .collect();
    let relocs = (start + address).next_multiple_of(8);
    let (sorted, position, locals, defined) = order(module);
    let symbols = relocs + module.relocs.len() as u32 * 8;
    let strings = symbols + sorted.len() as u32 * 16;

    let mut table = vec![0u8];
    let mut names = Vec::new();
    for &i in &sorted {
        let symbol = &module.symbols[i];
        names.push(table.len() as u32);
        // `l` names stay out of the linked image; functions keep theirs for crash reports.
        let shown = symbol.global || matches!(symbol.place, Place::Text(_));
        table.push(if shown { b'_' } else { b'l' });
        table.extend_from_slice(symbol.name.as_bytes());
        table.push(0);
    }
    while !table.len().is_multiple_of(8) {
        table.push(0);
    }

    let mut out = Bytes(Vec::new());
    for n in [0xfeed_facf, 0x0100_000c, 0, 1, 4, commands, 0, 0] {
        out.u32(n); // 64-bit, arm64, all, MH_OBJECT, four commands
    }
    out.u32(0x19); // LC_SEGMENT_64
    out.u32(segment);
    out.name16("");
    out.u64(0);
    out.u64(u64::from(address));
    out.u64(u64::from(start));
    out.u64(u64::from(address));
    out.u32(7);
    out.u32(7);
    out.u32(sections.len() as u32);
    out.u32(0);
    for (i, (name, segment, bytes, align, flags)) in sections.iter().enumerate() {
        out.name16(name);
        out.name16(segment);
        out.u64(u64::from(placed[i]));
        out.u64(bytes.len() as u64);
        out.u32(start + placed[i]);
        out.u32(*align);
        let count = if i == 0 {
            module.relocs.len() as u32
        } else {
            0
        };
        out.u32(if count == 0 { 0 } else { relocs });
        out.u32(count);
        out.u32(*flags);
        for _ in 0..3 {
            out.u32(0);
        }
    }
    for n in [0x32, 24, platform.id, platform.minimum, platform.minimum, 0] {
        out.u32(n); // LC_BUILD_VERSION
    }
    for n in [
        2,
        24,
        symbols,
        sorted.len() as u32,
        strings,
        table.len() as u32,
    ] {
        out.u32(n); // LC_SYMTAB
    }
    let (locals, defined) = (locals as u32, defined as u32);
    let undefined = sorted.len() as u32 - locals - defined;
    for n in [
        0xb,
        80,
        0,
        locals,
        locals,
        defined,
        locals + defined,
        undefined,
    ] {
        out.u32(n); // LC_DYSYMTAB
    }
    for _ in 0..12 {
        out.u32(0);
    }
    for (i, (_, _, bytes, ..)) in sections.iter().enumerate() {
        out.0.resize((start + placed[i]) as usize, 0);
        out.0.extend_from_slice(bytes);
    }
    out.0.resize(relocs as usize, 0);
    // The assembler writes them from the last address to the first.
    for reloc in module.relocs.iter().rev() {
        let (kind, relative) = match reloc.reach {
            Reach::Call => (2, 1),
            Reach::Page => (3, 1),
            Reach::PageOffset => (4, 0),
        };
        out.u32(reloc.at);
        out.u32(position[reloc.symbol] | relative << 24 | 2 << 25 | 1 << 27 | kind << 28);
    }
    for (&i, name) in sorted.iter().zip(names) {
        let symbol = &module.symbols[i];
        let (section, value) = match symbol.place {
            Place::Undefined => (0, 0),
            Place::Text(at) => (1, placed[0] + at),
            Place::Const(at) => (2, placed[1] + at),
            Place::Data(at) => (3, placed[2] + at),
        };
        out.u32(name);
        out.0.push(match (section, symbol.global) {
            (0, _) => 1,
            (_, true) => 0xf,
            _ => 0xe,
        });
        out.0.push(section);
        out.u16(0);
        out.u64(u64::from(value));
    }
    out.0.extend_from_slice(&table);
    out.0
}

pub(super) fn elf(module: &Module) -> Vec<u8> {
    let text = words(&module.text);
    let (sorted, position, locals, _) = order(module);
    let mut names = vec![0u8];
    let mut symbols = Bytes(vec![0; 24]);
    for &i in &sorted {
        let symbol = &module.symbols[i];
        let (section, value) = match symbol.place {
            Place::Undefined => (0, 0),
            Place::Text(at) => (1, at),
            Place::Const(at) => (2, at),
            Place::Data(at) => (3, at),
        };
        symbols.u32(names.len() as u32);
        symbols.0.push(u8::from(symbol.global) << 4);
        symbols.0.push(0);
        symbols.u16(section);
        symbols.u64(u64::from(value));
        symbols.u64(0);
        names.extend_from_slice(symbol.name.as_bytes());
        names.push(0);
    }
    let mut relocs = Bytes(Vec::new());
    for reloc in &module.relocs {
        let kind: u64 = match reloc.reach {
            Reach::Call => 283,
            Reach::Page => 275,
            Reach::PageOffset => 277,
        };
        relocs.u64(u64::from(reloc.at));
        relocs.u64(u64::from(position[reloc.symbol] + 1) << 32 | kind);
        relocs.u64(0);
    }
    type ElfSection<'a> = (&'a str, u32, u64, &'a [u8], u32, u32, u64, u64);
    let sections: [ElfSection<'_>; 8] = [
        (".text", 1, 6, &text, 0, 0, 4, 0),
        (".rodata", 1, 2, &module.constants, 0, 0, 8, 0),
        (".data", 1, 3, &module.data, 0, 0, 8, 0),
        (".rela.text", 4, 0x40, &relocs.0, 5, 1, 8, 24),
        (".symtab", 2, 0, &symbols.0, 6, locals as u32 + 1, 8, 24),
        (".strtab", 3, 0, &names, 0, 0, 1, 0),
        (".note.GNU-stack", 1, 0, &[], 0, 0, 1, 0),
        (".shstrtab", 3, 0, &[], 0, 0, 1, 0),
    ];
    let mut section_names = vec![0u8];
    let mut out = Bytes(vec![0; 64]);
    let mut headers = Bytes(vec![0; 64]);
    for (name, kind, flags, bytes, link, info, align, entry) in sections {
        let title = section_names.len() as u32;
        section_names.extend_from_slice(name.as_bytes());
        section_names.push(0);
        let bytes = if name == ".shstrtab" {
            section_names.as_slice()
        } else {
            bytes
        };
        out.align(16);
        headers.u32(title);
        headers.u32(kind);
        headers.u64(flags);
        headers.u64(0);
        headers.u64(out.0.len() as u64);
        headers.u64(bytes.len() as u64);
        headers.u32(link);
        headers.u32(info);
        headers.u64(align);
        headers.u64(entry);
        out.0.extend_from_slice(bytes);
    }
    out.align(16);
    let table = out.0.len() as u64;
    out.0.extend_from_slice(&headers.0);
    let mut header = Bytes(b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0".to_vec());
    header.u16(1); // relocatable
    header.u16(183); // AArch64
    header.u32(1);
    header.u64(0);
    header.u64(0);
    header.u64(table);
    header.u32(0);
    for n in [64, 0, 0, 64, 9, 8] {
        header.u16(n);
    }
    out.0[..64].copy_from_slice(&header.0);
    out.0
}
