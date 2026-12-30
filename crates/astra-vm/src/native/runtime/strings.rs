//! Bounded immutable UTF-8 values allocated in the native image's RW/NX state.
//! Both literals and runtime values use a u32 byte count followed by the bytes.
//! The process owns a small append-only arena. Individual values never move
//! or alias mutable storage, and are reclaimed with the process.
use super::{vector, Code, Cond, Label, Runtime};

const CAPACITY: u32 = 1024 * 1024;
const FS_CAPACITY: u32 = 16 * 1024 * 1024;
// Service programs hold documents and HTTP bodies as text.
const SERVICE_CAPACITY: u32 = 128 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Strings {
    arena: Option<Label>,
    concat: Option<Label>,
    slice: Option<Label>,
    from_bytes: Option<Label>,
    csv_from_bytes: Option<Label>,
    cut: Option<Label>,
    wide_from_bytes: Option<Label>,
    compare: Option<Label>,
    capacity: u32,
}

impl Strings {
    pub fn concat(&mut self, c: &mut Code) {
        self.arena.get_or_insert_with(|| c.label());
        let entry = *self.concat.get_or_insert_with(|| c.label());
        c.call(entry);
    }

    pub fn slice(&mut self, c: &mut Code) -> Label {
        self.arena.get_or_insert_with(|| c.label());
        *self.slice.get_or_insert_with(|| c.label())
    }

    pub fn bytes_to_string_entry(&mut self, c: &mut Code, csv: bool) -> Label {
        self.arena.get_or_insert_with(|| c.label());
        let entry = if csv {
            &mut self.csv_from_bytes
        } else {
            &mut self.from_bytes
        };
        *entry.get_or_insert_with(|| c.label())
    }

    /// Library text construction: the arena is the only bound.
    pub fn wide(&mut self, c: &mut Code, from_bytes: bool) -> Label {
        self.allow_file_text(c);
        let entry = if from_bytes {
            &mut self.wide_from_bytes
        } else {
            &mut self.cut
        };
        *entry.get_or_insert_with(|| c.label())
    }

    pub fn compare(&mut self, c: &mut Code) {
        let entry = *self.compare.get_or_insert_with(|| c.label());
        c.call(entry);
    }

    pub fn data(&self) -> Option<(Label, u32)> {
        self.arena.map(|label| (label, 8 + self.limit()))
    }

    fn limit(&self) -> u32 {
        if self.capacity == 0 {
            CAPACITY
        } else {
            self.capacity
        }
    }

    pub fn allow_file_text(&mut self, c: &mut Code) {
        self.arena.get_or_insert_with(|| c.label());
        self.capacity = self.capacity.max(FS_CAPACITY);
    }

    pub fn allow_service_text(&mut self) {
        self.capacity = SERVICE_CAPACITY;
    }

    /// Offset from the arena label of the word after its bytes.
    pub fn pin_offset(&self) -> Option<u32> {
        self.arena.map(|_| 4 + self.limit())
    }

    /// Every entry that may change the arena.
    pub fn writers(&self) -> impl Iterator<Item = Label> {
        [
            self.concat,
            self.slice,
            self.from_bytes,
            self.csv_from_bytes,
            self.cut,
            self.wide_from_bytes,
        ]
        .into_iter()
        .flatten()
    }

    pub fn arena_label(&self) -> Option<Label> {
        self.arena
    }

    pub fn emit(&self, c: &mut Code, rt: &Runtime) {
        if let Some(entry) = self.compare {
            Self::emit_compare(c, entry);
        }
        if let Some(data) = self.arena {
            let full = c.label();
            let capacity = self.limit();
            if let Some(entry) = self.concat {
                Self::emit_concat(c, entry, data, full, capacity);
            }
            if let Some(entry) = self.slice {
                Self::emit_slice(c, rt, entry, data, full, 65_536, capacity);
            }
            if let Some(entry) = self.cut {
                Self::emit_slice(c, rt, entry, data, full, capacity, capacity);
            }
            if let Some(entry) = self.wide_from_bytes {
                Self::emit_from_bytes(c, rt, entry, data, full, capacity, capacity);
            }
            if let Some(entry) = self.from_bytes {
                let cap = if capacity == SERVICE_CAPACITY {
                    capacity
                } else {
                    65_536
                };
                Self::emit_from_bytes(c, rt, entry, data, full, cap, capacity);
            }
            if let Some(entry) = self.csv_from_bytes {
                Self::emit_from_bytes(
                    c,
                    rt,
                    entry,
                    data,
                    full,
                    crate::stdlib_data::csv_text::CSV_TEXT_LIMIT as u32,
                    capacity,
                );
            }
            c.bind(full);
            if self.limit() == CAPACITY {
                Self::trap(c, rt, "astra: native UTF-8 arena exceeds 1 MiB\n");
            } else if self.limit() == SERVICE_CAPACITY {
                Self::trap(c, rt, "astra: native UTF-8 arena exceeds 128 MiB\n");
            } else {
                Self::trap(c, rt, "astra: native UTF-8 arena exceeds 16 MiB\n");
            }
        }
    }

    /// RAX/RCX = string records. Return with ZF set for equal bytes.
    fn emit_compare(c: &mut Code, entry: Label) {
        let done = c.label();
        c.bind(entry);
        c.emit(&[0x48, 0x39, 0xc8]); // cmp rax,rcx (same record, always equal)
        c.branch(Cond::Equal, done);
        c.emit(&[0x8b, 0x10, 0x3b, 0x11]); // mov edx,[rax]; cmp edx,[rcx]
        c.branch(Cond::NotEqual, done);
        c.emit(&[0x85, 0xd2]); // test edx,edx (two empty strings)
        c.branch(Cond::Equal, done);
        c.emit(&[0x48, 0x8d, 0x70, 4, 0x48, 0x8d, 0x79, 4]); // lea rsi,[rax+4]; lea rdi,[rcx+4]
        c.emit(&[0x89, 0xd1, 0xfc, 0xf3, 0xa6]); // mov ecx,edx; cld; repe cmpsb
        c.bind(done);
        c.emit(&[0xc3]); // no instruction changes the comparison flags
    }

    /// RAX/RCX = string records. Return the new record in RAX.
    fn emit_concat(c: &mut Code, entry: Label, data: Label, full: Label, capacity: u32) {
        c.bind(entry);
        c.emit(&[0x49, 0x89, 0xc0, 0x49, 0x89, 0xc9]); // mov r8,rax; mov r9,rcx
        c.emit(&[0x8b, 0x08, 0x41, 0x8b, 0x11]); // mov ecx,[rax]; mov edx,[r9]
        c.emit(&[0x4c, 0x8d, 0x14, 0x11]); // lea r10,[rcx+rdx] (full-width sum)
        Self::reserve(c, data, full, capacity);
        c.emit(&[0x49, 0x89, 0xfa, 0x48, 0x83, 0xc7, 4]); // mov r10,rdi; add rdi,4
        c.emit(&[0x49, 0x8d, 0x70, 4, 0xfc, 0xf3, 0xa4]); // lea rsi,[r8+4]; cld; rep movsb
        c.emit(&[0x89, 0xd1, 0x49, 0x8d, 0x71, 4, 0xf3, 0xa4]); // mov ecx,edx; lea rsi,[r9+4]; rep movsb
        c.emit(&[0x4c, 0x89, 0xd0, 0xc3]); // mov rax,r10; ret
    }

    /// Arguments in contiguous caller slots: string, start and exclusive end.
    fn emit_slice(
        c: &mut Code,
        rt: &Runtime,
        entry: Label,
        data: Label,
        full: Label,
        cap: u32,
        capacity: u32,
    ) {
        let invalid = c.label();
        let start_ok = c.label();
        let end_ok = c.label();
        c.bind(entry);
        c.emit(&[
            0x4d, 0x8b, 0x08, 0x49, 0x8b, 0x48, 0xf8, 0x49, 0x8b, 0x50, 0xf0,
        ]); // r9/rcx/rdx = args
        c.emit(&[0x45, 0x8b, 0x11, 0x4c, 0x39, 0xd2]); // mov r10d,[r9]; cmp rdx,r10
        c.branch(Cond::Above, invalid);
        c.emit(&[0x48, 0x39, 0xd1]); // cmp rcx,rdx; unsigned also rejects negative offsets
        c.branch(Cond::Above, invalid);
        c.emit(&[0x4c, 0x39, 0xd1]); // cmp rcx,r10
        c.branch(Cond::Equal, start_ok);
        c.emit(&[0x41, 0x0f, 0xb6, 0x44, 0x09, 4]); // movzx eax,byte [r9+rcx+4]
        c.emit(&[0x25, 0xc0, 0, 0, 0, 0x3d, 0x80, 0, 0, 0]); // and eax,0xc0; cmp eax,0x80
        c.branch(Cond::Equal, invalid);
        c.bind(start_ok);
        c.emit(&[0x4c, 0x39, 0xd2]); // cmp rdx,r10
        c.branch(Cond::Equal, end_ok);
        c.emit(&[0x41, 0x0f, 0xb6, 0x44, 0x11, 4]); // movzx eax,byte [r9+rdx+4]
        c.emit(&[0x25, 0xc0, 0, 0, 0, 0x3d, 0x80, 0, 0, 0]);
        c.branch(Cond::Equal, invalid);
        c.bind(end_ok);
        c.emit(&[0x49, 0x8d, 0x74, 0x09, 4, 0x48, 0x29, 0xca]); // lea rsi,[r9+rcx+4]; sub rdx,rcx
        c.emit(&[0x48, 0x81, 0xfa]); // cmp rdx,cap
        c.emit(&cap.to_le_bytes());
        c.branch(Cond::Above, invalid);
        c.emit(&[0x49, 0x89, 0xd2]); // mov r10,rdx
        Self::reserve(c, data, full, capacity);
        c.emit(&[0x49, 0x89, 0xfa, 0x48, 0x83, 0xc7, 4]); // mov r10,rdi; add rdi,4
        c.emit(&[0x89, 0xd1, 0xfc, 0xf3, 0xa4]); // mov ecx,edx; cld; rep movsb
        c.emit(&[0x4c, 0x89, 0xd0, 0xc3]); // mov rax,r10; ret
        c.bind(invalid);
        Self::trap(c, rt, "astra: invalid internal UTF-8 slice\n");
    }

    /// Called only by sealed library wrappers after UTF-8 validation.
    /// Recheck the full length and byte range when copying; do not alias the vector.
    fn emit_from_bytes(
        c: &mut Code,
        rt: &Runtime,
        entry: Label,
        data: Label,
        full: Label,
        cap: u32,
        capacity: u32,
    ) {
        let empty = c.label();
        let invalid = c.label();
        let next = c.label();
        c.bind(entry);
        vector::int_vector_length(c);
        c.emit(&[0x4d, 0x85, 0xd2]); // test r10,r10
        c.branch(Cond::Equal, empty);
        c.emit(&[0x49, 0x81, 0xfa]); // cmp r10, cap
        c.emit(&cap.to_le_bytes());
        c.branch(Cond::Above, invalid);
        vector::int_vector_data(c); // RSI = data, preserved by reserve
        Self::reserve(c, data, full, capacity);
        c.emit(&[0x49, 0x89, 0xf8, 0x48, 0x83, 0xc7, 4]); // mov r8,rdi; add rdi,4
        c.bind(next);
        c.emit(&[0x48, 0x8b, 0x06, 0x48, 0x3d, 0xff, 0, 0, 0]); // mov rax,[rsi]; cmp rax,255
        c.branch(Cond::Above, invalid);
        c.emit(&[0x88, 0x07, 0x48, 0x83, 0xc6, 8, 0x48, 0xff, 0xc7]); // mov [rdi],al; advance
        c.emit(&[0x49, 0xff, 0xca]); // dec r10
        c.branch(Cond::NotEqual, next);
        c.emit(&[0x4c, 0x89, 0xc0, 0xc3]); // mov rax,r8; ret
        c.bind(empty);
        c.string("");
        c.emit(&[0xc3]);
        c.bind(invalid);
        Self::trap(c, rt, "astra: invalid internal UTF-8 byte vector\n");
    }

    // r10 = new byte length; return its record in rdi. Native code cannot
    // write any user bytes until the whole record fits in the bounded arena.
    fn reserve(c: &mut Code, data: Label, full: Label, capacity: u32) {
        c.emit(&[0x4c, 0x8d, 0x1d]); // lea r11,[rip+data]
        c.relative(data);
        c.emit(&[0x41, 0x8b, 0x03]); // mov eax,[r11] (used bytes)
        let retry = c.label();
        c.bind(retry);
        c.emit(&[0x4a, 0x8d, 0x7c, 0x10, 4]); // lea rdi,[rax+r10+4]
        c.emit(&[0x48, 0x81, 0xff]); // cmp rdi,cap
        c.emit(&capacity.to_le_bytes());
        c.branch(Cond::Above, full);
        c.emit(&[0xf0, 0x41, 0x0f, 0xb1, 0x3b]); // lock cmpxchg [r11],edi
        c.branch(Cond::NotEqual, retry);
        c.emit(&[0x49, 0x8d, 0x7c, 0x03, 4]); // lea rdi,[r11+old_used+4]
        c.emit(&[0x44, 0x89, 0x17]); // mov [rdi],r10d
    }

    fn trap(c: &mut Code, rt: &Runtime, reason: &str) {
        c.emit(&[0x48, 0x83, 0xe4, 0xf0]); // realign before native runtime/OS calls
        c.string(reason);
        c.emit(&[0xbf, 2, 0, 0, 0]); // stderr
        rt.string(c);
        rt.exit(c, 1);
    }
}
