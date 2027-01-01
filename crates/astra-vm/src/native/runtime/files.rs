//! Bounded native filesystem helpers. Paths are length-prefixed UTF-8 records.
//! Failures set a status code and return an empty string or a zero handle.
use super::{Code, Cond, Label, Runtime, Target};

const PATH: i32 = 16;
const PATH_CAP: i32 = 32769;
const READ: i32 = PATH + PATH_CAP;
const READ_CAP: i32 = 16 * 1024 * 1024 + 1;
const LIST_COUNT: i32 = READ + READ_CAP;
const LIST_PTRS: i32 = LIST_COUNT + 8;
const LIST_CAP: i32 = 4096;
const NAMES: i32 = LIST_PTRS + LIST_CAP * 8;
const NAME_CAP: i32 = 1024 * 1024;
const WIDE: i32 = NAMES + NAME_CAP;
const WIDE_CAP: i32 = PATH_CAP * 2;
const FIND: i32 = WIDE + WIDE_CAP;
const FIND_CAP: i32 = 592;
const SCRATCH: i32 = FIND + FIND_CAP;
const TEMP: i32 = SCRATCH + 512;
const TEMP_CAP: i32 = WIDE_CAP;
const DATA_SIZE: u32 = (TEMP + TEMP_CAP) as u32;
const STRING_CAP: u32 = 16 * 1024 * 1024;

const WIN_CREATE: usize = 7;
const WIN_CLOSE: usize = 8;
const WIN_ATTR: usize = 9;
const WIN_FIND_FIRST: usize = 10;
const WIN_FIND_NEXT: usize = 11;
const WIN_FIND_CLOSE: usize = 12;
const WIN_DELETE: usize = 13;
const WIN_MOVE: usize = 14;
const WIN_FLUSH: usize = 15;
const WIN_UTF16: usize = 16;
const WIN_UTF8: usize = 17;
pub(super) const WIN_FS_IMPORTS: usize = 18;

#[derive(Clone, Copy)]
pub(crate) enum FsOp {
    HostWindows,
    Status,
    Read,
    List,
    Write,
    NamesLen,
    NamesGet,
    /// One closed operation of the classic `fs` API; see os_ext_assembly.py.
    Classic,
}

pub(super) struct Files {
    data: Label,
    strings: Label,
    host: Label,
    status: Label,
    read: Label,
    list: Label,
    write: Label,
    names_len: Label,
    names_get: Label,
    classic: Option<Label>,
    /// Entries of the `@std` host operations and the copy of their text.
    shell: Option<[Label; 3]>,
}

/// Slot after the filesystem state; see `host_entry` in runtime/mikasa_host.c.
const SHELL: u32 = (DATA_SIZE + 15) & !15;
const SHELL_SIZE: u32 = 48;

impl Files {
    /// Every entry of the file runtime.
    pub fn entries(&self) -> Vec<Label> {
        let mut all = vec![
            self.host,
            self.status,
            self.read,
            self.list,
            self.write,
            self.names_len,
            self.names_get,
        ];
        all.extend(self.classic);
        if let Some([op, text, _]) = self.shell {
            all.extend([op, text]);
        }
        all
    }

    pub fn new(c: &mut Code, strings: Label) -> Self {
        Self {
            data: c.label(),
            strings,
            host: c.label(),
            status: c.label(),
            read: c.label(),
            list: c.label(),
            write: c.label(),
            names_len: c.label(),
            names_get: c.label(),
            classic: None,
            shell: None,
        }
    }

    pub fn data(&self) -> (Label, u32) {
        let size = if self.shell.is_some() {
            SHELL + SHELL_SIZE
        } else {
            DATA_SIZE
        };
        (self.data, size)
    }

    pub fn host(&mut self, c: &mut Code, cut: Label, text: bool) -> Label {
        self.shell
            .get_or_insert_with(|| [c.label(), c.label(), cut])[usize::from(text)]
    }

    pub fn host_slot(&self) -> Option<(Label, u32)> {
        self.shell.map(|_| (self.data, SHELL))
    }

    fn emit_shell(&self, c: &mut Code, rt: &Runtime, [op, text, cut]: [Label; 3]) {
        let slot = |c: &mut Code| {
            c.emit(&[0x48, 0x8d, 0x3d]); // lea rdi,[rip+data]
            c.relative(self.data);
            c.emit(&[0x48, 0x81, 0xc7]); // add rdi,SHELL
            c.emit(&SHELL.to_le_bytes());
        };
        let block = c.label();
        c.bind(op);
        slot(c);
        if rt.target == Target::WindowsX64 {
            for (import, at) in [(super::WIN_LOAD_LIBRARY, 24), (super::WIN_GET_PROC, 32)] {
                c.emit(&[0x48, 0x8b, 0x05]); // mov rax,[rip+import]
                c.relative(rt.imports[import]);
                c.emit(&[0x48, 0x89, 0x47, at]); // mov [rdi+at],rax
            }
        }
        c.emit(&[0x4c, 0x89, 0xc6]); // mov rsi,r8
        c.jump(block);

        let empty = c.label();
        c.bind(text);
        slot(c);
        c.emit(&[0x48, 0x8b, 0x47, 16, 0x48, 0x85, 0xc0]); // mov rax,[rdi+16]; test rax,rax
        c.branch(Cond::Equal, empty);
        // cut(record, 0, length) through descending argument slots.
        c.emit(&[0x8b, 0x08, 0x50, 0x49, 0x89, 0xe0]); // mov ecx,[rax]; push rax; mov r8,rsp
        c.emit(&[0x6a, 0, 0x51]); // push 0; push rcx
        c.call(cut);
        c.emit(&[0x48, 0x83, 0xc4, 24, 0xc3]);
        c.bind(empty);
        c.string("");
        c.emit(&[0xc3]);

        c.bind(block);
        c.emit(match rt.target {
            Target::LinuxX64 => &super::host_code::LINUX,
            Target::WindowsX64 => &super::host_code::WINDOWS,
        });
    }

    pub fn windows_imports(&self) -> u64 {
        let shell = if self.shell.is_some() {
            1 << super::WIN_LOAD_LIBRARY | 1 << super::WIN_GET_PROC
        } else {
            0
        };
        shell
            | self
                .classic
                .map_or(0, |_| super::os_ext_code::FS_WINDOWS_IMPORTS)
    }

    pub fn entry(&mut self, c: &mut Code, op: FsOp) -> Label {
        match op {
            FsOp::Classic => *self.classic.get_or_insert_with(|| c.label()),
            FsOp::HostWindows => self.host,
            FsOp::Status => self.status,
            FsOp::Read => self.read,
            FsOp::List => self.list,
            FsOp::Write => self.write,
            FsOp::NamesLen => self.names_len,
            FsOp::NamesGet => self.names_get,
        }
    }

    pub fn emit(&self, c: &mut Code, rt: &Runtime) {
        c.bind(self.host);
        c.emit(&[
            0xb8,
            u8::from(rt.target == Target::WindowsX64),
            0,
            0,
            0,
            0xc3,
        ]);
        c.bind(self.status);
        self.base(c);
        c.emit(&[0x48, 0x8b, 0x00, 0xc3]);
        self.emit_names_len(c);
        self.emit_names_get(c);
        self.emit_read(c, rt);
        self.emit_list(c, rt);
        self.emit_write(c, rt);
        if let Some(entry) = self.classic {
            c.bind(entry);
            match rt.target {
                Target::LinuxX64 => super::os_ext_code::fs_linux(c, self.data),
                Target::WindowsX64 => super::os_ext_code::fs_windows(c, rt, self.data),
            }
        }
        if let Some(shell) = self.shell {
            self.emit_shell(c, rt, shell);
        }
    }

    fn base(&self, c: &mut Code) {
        c.emit(&[0x48, 0x8d, 0x05]);
        c.relative(self.data);
    }

    fn fail(&self, c: &mut Code, code: u8) {
        self.base(c);
        c.emit(&[0x48, 0xc7, 0x00, code, 0, 0, 0, 0x31, 0xc0, 0xc3]);
    }

    fn ok_status(&self, c: &mut Code) {
        self.base(c);
        c.emit(&[0x48, 0xc7, 0x00, 0, 0, 0, 0]);
    }

    fn emit_names_len(&self, c: &mut Code) {
        let bad = c.label();
        c.bind(self.names_len);
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Equal, bad);
        c.emit(&[0x48, 0x8b, 0x00, 0xc3]);
        c.bind(bad);
        c.emit(&[0x31, 0xc0, 0xc3]);
    }

    fn emit_names_get(&self, c: &mut Code) {
        let bad = c.label();
        c.bind(self.names_get);
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Equal, bad);
        c.emit(&[0x48, 0x85, 0xc9]);
        c.branch(Cond::Negative, bad);
        c.emit(&[0x48, 0x3b, 0x08]);
        c.branch(Cond::AboveEqual, bad);
        c.emit(&[0x48, 0x8b, 0x44, 0xc8, 0x08, 0xc3]);
        c.bind(bad);
        c.string("");
        c.emit(&[0xc3]);
    }

    fn emit_read(&self, c: &mut Code, rt: &Runtime) {
        let fail_path = c.label();
        let fail_limit = c.label();
        c.bind(self.read);
        c.emit(&[0x48, 0x85, 0xc9]);
        c.branch(Cond::Negative, fail_limit);
        c.emit(&[0x48, 0x81, 0xf9]);
        c.emit(&(16u32 * 1024 * 1024).to_le_bytes());
        c.branch(Cond::Above, fail_limit);
        c.emit(&[0x51, 0x50]);
        self.copy_path(c, fail_path);
        c.emit(&[0x58, 0x59]);
        match rt.target {
            Target::LinuxX64 => self.linux_read(c),
            Target::WindowsX64 => self.windows_read(c, rt),
        }
        c.bind(fail_path);
        c.emit(&[0x48, 0x83, 0xc4, 0x10]);
        self.fail(c, 4);
        c.bind(fail_limit);
        self.fail(c, 5);
    }

    fn copy_path(&self, c: &mut Code, fail: Label) {
        c.emit(&[0x49, 0x89, 0xc0, 0x41, 0x8b, 0x10]);
        c.emit(&[0x81, 0xfa]);
        c.emit(&((PATH_CAP - 1) as u32).to_le_bytes());
        c.branch(Cond::Above, fail);
        c.emit(&[0x85, 0xd2]);
        c.branch(Cond::Equal, fail);
        c.emit(&[0x49, 0x8d, 0x70, 0x04]);
        self.base(c);
        c.emit(&[0x48, 0x8d, 0xb8]);
        c.emit(&PATH.to_le_bytes());
        c.emit(&[0x89, 0xd1, 0xfc, 0xf3, 0xa4, 0xc6, 0x07, 0x00]);
        // The OS would end the path at an embedded NUL: repne scasb for zero.
        c.emit(&[0x48, 0x29, 0xd7, 0x89, 0xd1, 0x31, 0xc0, 0xf2, 0xae]);
        c.branch(Cond::Equal, fail);
    }

    fn linux_read(&self, c: &mut Code) {
        let missing = c.label();
        let not_file = c.label();
        let io = c.label();
        let too_big = c.label();
        let bad_utf8 = c.label();
        let copied = c.label();
        c.emit(&[0x48, 0x83, 0xec, 0x28]);
        c.emit(&[0x48, 0x89, 0x4c, 0x24, 0x08]);
        self.base(c);
        c.emit(&[0x48, 0x89, 0x04, 0x24]);
        // newfstatat
        c.emit(&[0xbf, 0x9c, 0xff, 0xff, 0xff]);
        c.emit(&[0x48, 0x8b, 0x34, 0x24, 0x48, 0x81, 0xc6]);
        c.emit(&PATH.to_le_bytes());
        c.emit(&[0x48, 0x8b, 0x14, 0x24, 0x48, 0x81, 0xc2]);
        c.emit(&SCRATCH.to_le_bytes());
        c.emit(&[
            0x41, 0xba, 0x00, 0x01, 0x00, 0x00, 0xb8, 0x06, 0x01, 0x00, 0x00, 0x0f, 0x05,
        ]);
        self.linux_errno(c, missing, io);
        c.emit(&[0x48, 0x8b, 0x04, 0x24, 0x48, 0x05]);
        c.emit(&SCRATCH.to_le_bytes());
        c.emit(&[
            0x8b, 0x40, 0x18, 0x25, 0x00, 0xf0, 0x00, 0x00, 0x3d, 0x00, 0x80, 0x00, 0x00,
        ]);
        c.branch(Cond::NotEqual, not_file);
        c.emit(&[0x48, 0x8b, 0x04, 0x24, 0x48, 0x05]);
        c.emit(&SCRATCH.to_le_bytes());
        c.emit(&[0x48, 0x8b, 0x40, 0x30, 0x48, 0x3b, 0x44, 0x24, 0x08]);
        c.branch(Cond::Above, too_big);
        // openat O_RDONLY|O_CLOEXEC|O_NOFOLLOW
        c.emit(&[0xbf, 0x9c, 0xff, 0xff, 0xff]);
        c.emit(&[0x48, 0x8b, 0x34, 0x24, 0x48, 0x81, 0xc6]);
        c.emit(&PATH.to_le_bytes());
        c.emit(&[0xba, 0x00, 0x00, 0x0a, 0x00, 0x45, 0x31, 0xd2]);
        c.emit(&[0xb8, 0x01, 0x01, 0x00, 0x00, 0x0f, 0x05]);
        self.linux_errno(c, missing, io);
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x10]);
        c.emit(&[0x48, 0x8b, 0x54, 0x24, 0x08, 0x48, 0xff, 0xc2]);
        c.emit(&[0x48, 0x8b, 0x34, 0x24, 0x48, 0x81, 0xc6]);
        c.emit(&READ.to_le_bytes());
        c.emit(&[0x48, 0x8b, 0x7c, 0x24, 0x10, 0x31, 0xc0, 0x0f, 0x05]);
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x18]);
        c.emit(&[
            0x48, 0x8b, 0x7c, 0x24, 0x10, 0xb8, 0x03, 0x00, 0x00, 0x00, 0x0f, 0x05,
        ]);
        c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x18]);
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Negative, io);
        c.emit(&[0x48, 0x3b, 0x44, 0x24, 0x08]);
        c.branch(Cond::Above, too_big);
        self.utf8_ok(c, bad_utf8);
        self.alloc_read(c, copied);
        c.bind(copied);
        c.emit(&[0x48, 0x83, 0xc4, 0x28, 0xc3]);
        for (label, code) in [
            (missing, 1),
            (not_file, 6),
            (io, 3),
            (too_big, 7),
            (bad_utf8, 8),
        ] {
            c.bind(label);
            c.emit(&[0x48, 0x83, 0xc4, 0x28]);
            self.fail(c, code);
        }
    }

    fn linux_errno(&self, c: &mut Code, missing: Label, io: Label) {
        let ok = c.label();
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::NonNegative, ok);
        c.emit(&[0x48, 0x83, 0xf8, 0xfe]); // -ENOENT
        c.branch(Cond::Equal, missing);
        c.jump(io);
        c.bind(ok);
    }

    fn utf8_ok(&self, c: &mut Code, bad: Label) {
        let next = c.label();
        let done = c.label();
        let two = c.label();
        let three = c.label();
        let four = c.label();
        let cont = c.label();
        c.emit(&[0x48, 0x8b, 0x34, 0x24, 0x48, 0x81, 0xc6]);
        c.emit(&READ.to_le_bytes());
        c.emit(&[0x48, 0x8b, 0x4c, 0x24, 0x18, 0x31, 0xd2]);
        // SSE2 is baseline on both supported x86-64 targets. Examine 64
        // bytes per iteration, without touching the unread tail. If any
        // high bit is set, use the existing bounded word/scalar validator.
        // XMM0 and XMM1 are volatile on both ABIs.
        c.emit(&[0x45, 0x31, 0xdb]); // r11 = end of rejected vector block
        c.emit(&[0x49, 0xb9]); // mov r9, 0x8080808080808080
        c.emit(&0x8080_8080_8080_8080u64.to_le_bytes());
        c.bind(next);
        c.emit(&[0x48, 0x39, 0xca]);
        c.branch(Cond::AboveEqual, done);
        let word = c.label();
        let rejected = c.label();
        let scalar = c.label();
        c.emit(&[0x4c, 0x39, 0xda]); // cmp rdx, r11
        c.branch(Cond::Below, word);
        c.emit(&[0x48, 0x89, 0xc8, 0x48, 0x29, 0xd0, 0x48, 0x83, 0xf8, 0x40]);
        c.branch(Cond::Below, word);
        c.emit(&[0xf3, 0x0f, 0x6f, 0x04, 0x16]); // movdqu xmm0, [rsi+rdx]
        for offset in [16, 32, 48] {
            c.emit(&[0xf3, 0x0f, 0x6f, 0x4c, 0x16, offset]); // movdqu xmm1, [...]
            c.emit(&[0x66, 0x0f, 0xeb, 0xc1]); // por xmm0, xmm1
        }
        c.emit(&[0x66, 0x0f, 0xd7, 0xc0, 0x85, 0xc0]); // pmovmskb eax,xmm0; test eax,eax
        c.branch(Cond::NotEqual, rejected);
        c.emit(&[0x48, 0x83, 0xc2, 0x40]);
        c.jump(next);
        c.bind(rejected);
        c.emit(&[0x4c, 0x8d, 0x5a, 0x40]); // lea r11, [rdx+64]
        c.bind(word);
        c.emit(&[0x48, 0x89, 0xc8, 0x48, 0x29, 0xd0, 0x48, 0x83, 0xf8, 0x08]);
        c.branch(Cond::Below, scalar);
        c.emit(&[0x48, 0x8b, 0x04, 0x16, 0x4c, 0x85, 0xc8]); // test [rsi+rdx], r9
        c.branch(Cond::NotEqual, scalar);
        c.emit(&[0x48, 0x83, 0xc2, 0x08]);
        c.jump(next);
        c.bind(scalar);
        c.emit(&[0x0f, 0xb6, 0x04, 0x16]);
        c.emit(&[0x3c, 0x80]);
        let ascii = c.label();
        c.branch(Cond::Below, ascii);
        c.emit(&[0x3c, 0xc2]);
        c.branch(Cond::Below, bad);
        c.emit(&[0x3c, 0xe0]);
        c.branch(Cond::Below, two);
        c.emit(&[0x3c, 0xf0]);
        c.branch(Cond::Below, three);
        c.emit(&[0x3c, 0xf5]);
        c.branch(Cond::Below, four);
        c.jump(bad);
        c.bind(ascii);
        c.emit(&[0x48, 0xff, 0xc2]);
        c.jump(next);
        c.bind(two);
        self.need(c, 1, bad);
        c.emit(&[0x48, 0xff, 0xc2]);
        self.cont(c, bad);
        c.emit(&[0x48, 0xff, 0xc2]);
        c.jump(next);
        c.bind(three);
        c.emit(&[0x41, 0x88, 0xc0]); // mov r8b, al; need() uses rax
        self.need(c, 2, bad);
        // Reject overlong E0 sequences and UTF-16 surrogate encodings ED A0..BF.
        let not_e0 = c.label();
        let three_valid = c.label();
        c.emit(&[0x41, 0x80, 0xf8, 0xe0]);
        c.branch(Cond::NotEqual, not_e0);
        c.emit(&[0x80, 0x7c, 0x16, 0x01, 0xa0]); // cmp byte [rsi+rdx+1], 0xa0
        c.branch(Cond::Below, bad);
        c.jump(three_valid);
        c.bind(not_e0);
        c.emit(&[0x41, 0x80, 0xf8, 0xed]);
        c.branch(Cond::NotEqual, three_valid);
        c.emit(&[0x80, 0x7c, 0x16, 0x01, 0xa0]);
        c.branch(Cond::AboveEqual, bad);
        c.bind(three_valid);
        c.emit(&[0x48, 0xff, 0xc2]);
        self.cont(c, bad);
        c.emit(&[0x48, 0xff, 0xc2]);
        self.cont(c, bad);
        c.emit(&[0x48, 0xff, 0xc2]);
        c.jump(next);
        c.bind(four);
        c.emit(&[0x41, 0x88, 0xc0]); // mov r8b, al; need() uses rax
        self.need(c, 3, bad);
        // Reject overlong F0 sequences and code points above U+10FFFF.
        let not_f0 = c.label();
        let four_valid = c.label();
        c.emit(&[0x41, 0x80, 0xf8, 0xf0]);
        c.branch(Cond::NotEqual, not_f0);
        c.emit(&[0x80, 0x7c, 0x16, 0x01, 0x90]);
        c.branch(Cond::Below, bad);
        c.jump(four_valid);
        c.bind(not_f0);
        c.emit(&[0x41, 0x80, 0xf8, 0xf4]);
        c.branch(Cond::NotEqual, four_valid);
        c.emit(&[0x80, 0x7c, 0x16, 0x01, 0x90]);
        c.branch(Cond::AboveEqual, bad);
        c.bind(four_valid);
        c.emit(&[0x48, 0xff, 0xc2]);
        self.cont(c, bad);
        c.emit(&[0x48, 0xff, 0xc2]);
        self.cont(c, bad);
        c.emit(&[0x48, 0xff, 0xc2]);
        self.cont(c, bad);
        c.emit(&[0x48, 0xff, 0xc2]);
        c.jump(next);
        c.bind(cont);
        c.bind(done);
    }

    fn need(&self, c: &mut Code, extra: u8, bad: Label) {
        c.emit(&[0x48, 0x8d, 0x42, extra, 0x48, 0x39, 0xc8]);
        c.branch(Cond::AboveEqual, bad);
    }

    fn cont(&self, c: &mut Code, bad: Label) {
        c.emit(&[0x0f, 0xb6, 0x04, 0x16, 0x24, 0xc0, 0x3c, 0x80]);
        c.branch(Cond::NotEqual, bad);
    }

    fn alloc_read(&self, c: &mut Code, _done: Label) {
        c.emit(&[0x4c, 0x8b, 0x54, 0x24, 0x18]); // r10 = length
        c.emit(&[0x4c, 0x8d, 0x1d]);
        c.relative(self.strings);
        c.emit(&[0x41, 0x8b, 0x03, 0x49, 0x8d, 0x7c, 0x03, 0x04]);
        c.emit(&[0x4a, 0x8d, 0x44, 0x10, 0x04, 0x48, 0x3d]);
        c.emit(&STRING_CAP.to_le_bytes());
        let full = c.label();
        c.branch(Cond::Above, full);
        c.emit(&[0x41, 0x89, 0x03, 0x44, 0x89, 0x17, 0x49, 0x89, 0xf8]);
        c.emit(&[
            0x48, 0x83, 0xc7, 0x04, 0x48, 0x8b, 0x34, 0x24, 0x48, 0x81, 0xc6,
        ]);
        c.emit(&READ.to_le_bytes());
        c.emit(&[0x44, 0x89, 0xd1, 0xfc, 0xf3, 0xa4, 0x4c, 0x89, 0xc0]);
        self.ok_status(c);
        c.emit(&[0x4c, 0x89, 0xc0]);
        let out = c.label();
        c.jump(out);
        c.bind(full);
        self.fail(c, 7);
        c.bind(out);
    }

    fn emit_list(&self, c: &mut Code, rt: &Runtime) {
        c.bind(self.list);
        match rt.target {
            Target::LinuxX64 => self.linux_list(c),
            Target::WindowsX64 => self.windows_list(c, rt),
        }
    }

    fn emit_write(&self, c: &mut Code, rt: &Runtime) {
        c.bind(self.write);
        match rt.target {
            Target::LinuxX64 => self.linux_write(c),
            Target::WindowsX64 => self.windows_write(c, rt),
        }
    }

    fn linux_list(&self, c: &mut Code) {
        let bad_limit = c.label();
        let fail_path = c.label();
        let missing = c.label();
        let not_dir = c.label();
        let io = c.label();
        let too_many = c.label();
        let too_long = c.label();
        let done = c.label();
        let next = c.label();
        let keep = c.label();
        c.emit(&[0x48, 0x85, 0xc9]);
        c.branch(Cond::Negative, bad_limit);
        c.emit(&[0x48, 0x81, 0xf9]);
        c.emit(&(LIST_CAP as u32).to_le_bytes());
        c.branch(Cond::Above, bad_limit);
        c.emit(&[0x51, 0x50]);
        self.copy_path(c, fail_path);
        c.emit(&[0x58, 0x59]);
        c.emit(&[0x48, 0x83, 0xec, 0x38, 0x48, 0x89, 0x4c, 0x24, 0x08]);
        self.base(c);
        c.emit(&[0x48, 0x89, 0x04, 0x24]);
        c.emit(&[0x48, 0xc7, 0x80]);
        c.emit(&LIST_COUNT.to_le_bytes());
        c.emit(&[0, 0, 0, 0]);
        c.emit(&[0x48, 0xc7, 0x40, 0x08, 0, 0, 0, 0]); // name bytes used at data+8
                                                       // open directory
        c.emit(&[0xbf, 0x9c, 0xff, 0xff, 0xff]);
        c.emit(&[0x48, 0x8b, 0x34, 0x24, 0x48, 0x81, 0xc6]);
        c.emit(&PATH.to_le_bytes());
        c.emit(&[0xba, 0x00, 0x00, 0x09, 0x00, 0x45, 0x31, 0xd2]); // O_RDONLY|O_DIRECTORY|O_CLOEXEC
        c.emit(&[0xb8, 0x01, 0x01, 0x00, 0x00, 0x0f, 0x05]);
        self.linux_errno(c, missing, io);
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x10]);
        c.bind(next);
        c.emit(&[0x48, 0x8b, 0x3c, 0x24, 0x48, 0x81, 0xc7]);
        c.emit(&SCRATCH.to_le_bytes());
        c.emit(&[0x48, 0x89, 0xfe, 0xba, 0x00, 0x01, 0x00, 0x00]);
        c.emit(&[
            0x48, 0x8b, 0x7c, 0x24, 0x10, 0xb8, 0xd9, 0x00, 0x00, 0x00, 0x0f, 0x05,
        ]);
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Negative, io);
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Equal, done);
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x18]); // bytes read
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x20, 0, 0, 0, 0]); // offset
        let entry = c.label();
        c.bind(entry);
        c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x20, 0x48, 0x3b, 0x44, 0x24, 0x18]);
        c.branch(Cond::AboveEqual, next);
        c.emit(&[0x48, 0x8b, 0x34, 0x24, 0x48, 0x81, 0xc6]);
        c.emit(&SCRATCH.to_le_bytes());
        c.emit(&[0x48, 0x03, 0x74, 0x24, 0x20]);
        c.emit(&[0x0f, 0xb7, 0x4e, 0x10, 0x48, 0x01, 0x4c, 0x24, 0x20]); // reclen
        c.emit(&[0x48, 0x8d, 0x7e, 0x13]); // d_name
                                           // skip . and ..
        c.emit(&[0x80, 0x3f, 0x2e]);
        c.branch(Cond::NotEqual, keep);
        c.emit(&[0x80, 0x7f, 0x01, 0x00]);
        c.branch(Cond::Equal, entry);
        c.emit(&[0x80, 0x7f, 0x01, 0x2e]);
        c.branch(Cond::NotEqual, keep);
        c.emit(&[0x80, 0x7f, 0x02, 0x00]);
        c.branch(Cond::Equal, entry);
        c.bind(keep);
        // length
        c.emit(&[0x31, 0xc9]);
        let len = c.label();
        c.bind(len);
        c.emit(&[0x80, 0x3c, 0x0f, 0x00]);
        let named = c.label();
        c.branch(Cond::Equal, named);
        c.emit(&[0x48, 0xff, 0xc1]);
        c.jump(len);
        c.bind(named);
        c.emit(&[0x48, 0x8b, 0x04, 0x24, 0x48, 0x8b, 0x90]);
        c.emit(&LIST_COUNT.to_le_bytes());
        c.emit(&[0x48, 0x3b, 0x54, 0x24, 0x08]);
        c.branch(Cond::AboveEqual, too_many);
        c.emit(&[0x48, 0x8b, 0x50, 0x08, 0x48, 0x01, 0xca, 0x48, 0x81, 0xfa]);
        c.emit(&(NAME_CAP as u32).to_le_bytes());
        c.branch(Cond::Above, too_long);
        c.emit(&[0x48, 0x89, 0x4c, 0x24, 0x28, 0x48, 0x89, 0x7c, 0x24, 0x30]);
        c.emit(&[0x48, 0x8b, 0x50, 0x08, 0x48, 0x8d, 0xbc, 0x10]);
        c.emit(&NAMES.to_le_bytes());
        c.emit(&[0x89, 0x0f, 0x48, 0x83, 0xc7, 0x04]);
        c.emit(&[0x48, 0x8b, 0x74, 0x24, 0x30, 0xf3, 0xa4]);
        c.emit(&[
            0x48, 0x8b, 0x04, 0x24, 0x48, 0x8b, 0x48, 0x08, 0x48, 0x03, 0x4c, 0x24, 0x28,
        ]);
        c.emit(&[0x48, 0x83, 0xc1, 0x04, 0x48, 0x89, 0x48, 0x08]);
        c.emit(&[0x48, 0x8b, 0x90]);
        c.emit(&LIST_COUNT.to_le_bytes());
        c.emit(&[0x48, 0xff, 0xc2, 0x48, 0x89, 0x90]);
        c.emit(&LIST_COUNT.to_le_bytes());
        c.jump(entry);
        c.bind(done);
        c.emit(&[
            0x48, 0x8b, 0x7c, 0x24, 0x10, 0xb8, 0x03, 0x00, 0x00, 0x00, 0x0f, 0x05,
        ]);
        self.sort_names(c);
        self.base(c);
        c.emit(&[0x48, 0x05]);
        c.emit(&LIST_COUNT.to_le_bytes());
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x30]);
        self.ok_status(c);
        c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x30, 0x48, 0x83, 0xc4, 0x38, 0xc3]);
        c.bind(fail_path);
        c.emit(&[0x48, 0x83, 0xc4, 0x10]);
        self.fail(c, 4);
        c.bind(bad_limit);
        self.fail(c, 10);
        for (label, code) in [
            (missing, 1),
            (not_dir, 9),
            (io, 3),
            (too_many, 11),
            (too_long, 12),
        ] {
            c.bind(label);
            c.emit(&[0x48, 0x83, 0xc4, 0x38]);
            self.fail(c, code);
        }
    }

    fn sort_names(&self, c: &mut Code) {
        let fill = c.label();
        let filled = c.label();
        let outer = c.label();
        let sorted = c.label();
        let swap = c.label();
        let noswap = c.label();
        self.base(c);
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x28]); // data
        c.emit(&[0x48, 0x05]);
        c.emit(&NAMES.to_le_bytes());
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x30]); // cursor
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x18, 0, 0, 0, 0]); // index
        c.bind(fill);
        c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x28, 0x48, 0x8b, 0x88]);
        c.emit(&LIST_COUNT.to_le_bytes());
        c.emit(&[0x48, 0x39, 0x4c, 0x24, 0x18]);
        c.branch(Cond::AboveEqual, filled);
        c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x28, 0x48, 0x8b, 0x4c, 0x24, 0x18]);
        c.emit(&[0x48, 0x8b, 0x54, 0x24, 0x30, 0x48, 0x89, 0x94, 0xc8]);
        c.emit(&(LIST_PTRS).to_le_bytes());
        c.emit(&[0x48, 0x8b, 0x94, 0xc8]);
        c.emit(&LIST_PTRS.to_le_bytes());
        c.emit(&[
            0x8b, 0x0a, 0x48, 0x8d, 0x54, 0x0a, 0x04, 0x48, 0x89, 0x54, 0x24, 0x30,
        ]);
        c.emit(&[0x48, 0xff, 0x44, 0x24, 0x18]);
        c.jump(fill);
        c.bind(filled);
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x18, 0x01, 0, 0, 0]);
        c.bind(outer);
        c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x28, 0x48, 0x8b, 0x88]);
        c.emit(&LIST_COUNT.to_le_bytes());
        c.emit(&[0x48, 0x39, 0x4c, 0x24, 0x18]);
        c.branch(Cond::AboveEqual, sorted);
        c.emit(&[0x48, 0x8b, 0x4c, 0x24, 0x18]);
        let inner = c.label();
        c.bind(inner);
        c.emit(&[0x48, 0x85, 0xc9]);
        c.branch(Cond::Equal, noswap);
        // name_less uses rcx as the compare length. The insertion index lives in
        // rcx, and both list frames have closed the directory handle in slot 0x10.
        c.emit(&[0x48, 0x89, 0x4c, 0x24, 0x10]);
        c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x28]);
        c.emit(&[0x48, 0x8b, 0xb4, 0xc8]);
        c.emit(&LIST_PTRS.to_le_bytes());
        c.emit(&[0x48, 0x8b, 0xbc, 0xc8]);
        c.emit(&(LIST_PTRS - 8).to_le_bytes());
        self.name_less(c, swap, noswap);
        c.bind(swap);
        c.emit(&[0x48, 0x8b, 0x4c, 0x24, 0x10]);
        c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x28]);
        c.emit(&[0x48, 0x8b, 0x94, 0xc8]);
        c.emit(&LIST_PTRS.to_le_bytes());
        c.emit(&[0x48, 0x8b, 0xb4, 0xc8]);
        c.emit(&(LIST_PTRS - 8).to_le_bytes());
        c.emit(&[0x48, 0x89, 0xb4, 0xc8]);
        c.emit(&LIST_PTRS.to_le_bytes());
        c.emit(&[0x48, 0x89, 0x94, 0xc8]);
        c.emit(&(LIST_PTRS - 8).to_le_bytes());
        c.emit(&[0x48, 0xff, 0xc9]);
        c.jump(inner);
        c.bind(noswap);
        c.emit(&[0x48, 0xff, 0x44, 0x24, 0x18]);
        c.jump(outer);
        c.bind(sorted);
    }

    fn name_less(&self, c: &mut Code, less: Label, not_less: Label) {
        // rsi = current, rdi = previous. Jump less if current < previous.
        let compare = c.label();
        let decided = c.label();
        c.emit(&[
            0x8b, 0x0e, 0x8b, 0x17, 0x89, 0x4c, 0x24, 0x20, 0x89, 0x54, 0x24, 0x24,
        ]);
        c.emit(&[0x39, 0xd1, 0x0f, 0x46, 0xca]);
        c.emit(&[
            0x48, 0x83, 0xc6, 0x04, 0x48, 0x83, 0xc7, 0x04, 0xfc, 0xf3, 0xa6,
        ]);
        c.branch(Cond::Below, less);
        c.branch(Cond::Above, not_less);
        c.emit(&[0x8b, 0x4c, 0x24, 0x20, 0x3b, 0x4c, 0x24, 0x24]);
        c.branch(Cond::Below, less);
        c.jump(not_less);
        let _ = (compare, decided);
    }

    fn linux_write(&self, c: &mut Code) {
        let fail_path = c.label();
        let io = c.label();
        let create_failed = c.label();
        let open_flags_ready = c.label();
        let explicit_sync = c.label();
        let close_temp = c.label();
        let too_big = c.label();
        let busy = c.label();
        c.emit(&[0x8b, 0x11, 0x48, 0x81, 0xfa]);
        c.emit(&(16u32 * 1024 * 1024).to_le_bytes());
        c.branch(Cond::Above, too_big);
        c.emit(&[0x51, 0x50]);
        self.copy_path(c, fail_path);
        c.emit(&[0x58, 0x59, 0x48, 0x83, 0xec, 0x28, 0x48, 0x89, 0x0c, 0x24]);
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x10, 0xff, 0xff, 0xff, 0xff]);
        self.base(c);
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x08]);
        self.linux_temp_path(c);
        // openat temp O_WRONLY|O_CREAT|O_EXCL|O_CLOEXEC, mode 0600
        c.emit(&[0xbf, 0x9c, 0xff, 0xff, 0xff]);
        c.emit(&[0x48, 0x8b, 0x74, 0x24, 0x08, 0x48, 0x81, 0xc6]);
        c.emit(&TEMP.to_le_bytes());
        // A nonempty small write can complete file-integrity synchronization
        // in the write syscall itself (Linux O_SYNC, not O_DSYNC). Empty
        // files and larger writes still take the original explicit fsync path.
        c.emit(&[0xba, 0xc1, 0x00, 0x08, 0x00]); // edx = exclusive create flags
        c.emit(&[0x48, 0x8b, 0x04, 0x24, 0x8b, 0x00, 0x85, 0xc0]);
        c.branch(Cond::Equal, open_flags_ready);
        c.emit(&[0x3d, 0x00, 0x10, 0x00, 0x00]);
        c.branch(Cond::Above, open_flags_ready);
        c.emit(&[0x81, 0xca, 0x00, 0x10, 0x10, 0x00]); // or edx, O_SYNC (0x101000)
        c.bind(open_flags_ready);
        c.emit(&[0x41, 0xba, 0x80, 0x01, 0x00, 0x00]); // mode 0600
        c.emit(&[0xb8, 0x01, 0x01, 0x00, 0x00, 0x0f, 0x05]);
        c.emit(&[0x48, 0x83, 0xf8, 0xef]); // -EEXIST
        c.branch(Cond::Equal, busy);
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Negative, create_failed);
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x10]);
        c.emit(&[
            0x48, 0x8b, 0x0c, 0x24, 0x8b, 0x11, 0x48, 0x89, 0x54, 0x24, 0x18,
        ]);
        c.emit(&[0x48, 0x8d, 0x71, 0x04, 0x48, 0x8b, 0x7c, 0x24, 0x10]);
        c.emit(&[0xb8, 0x01, 0x00, 0x00, 0x00, 0x0f, 0x05]);
        c.emit(&[0x48, 0x3b, 0x44, 0x24, 0x18]);
        c.branch(Cond::NotEqual, io);
        // The returned byte count equals the requested length. A successful
        // nonempty O_SYNC write has already synchronized data AND metadata.
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Equal, explicit_sync);
        c.emit(&[0x48, 0x3d, 0x00, 0x10, 0x00, 0x00]);
        c.branch(Cond::BelowEqual, close_temp);
        c.bind(explicit_sync);
        c.emit(&[
            0x48, 0x8b, 0x7c, 0x24, 0x10, 0xb8, 0x4a, 0x00, 0x00, 0x00, 0x0f, 0x05,
        ]); // fsync
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Negative, io);
        c.bind(close_temp);
        c.emit(&[
            0x48, 0x8b, 0x7c, 0x24, 0x10, 0xb8, 0x03, 0x00, 0x00, 0x00, 0x0f, 0x05,
        ]);
        // Linux closes the descriptor even if close reports an I/O error.
        // Never rename on close failure or close that descriptor twice.
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x10, 0xff, 0xff, 0xff, 0xff]);
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Negative, io);
        // renameat(AT_FDCWD, temp, AT_FDCWD, path)
        c.emit(&[0xbf, 0x9c, 0xff, 0xff, 0xff]);
        c.emit(&[0x48, 0x8b, 0x74, 0x24, 0x08, 0x48, 0x81, 0xc6]);
        c.emit(&TEMP.to_le_bytes());
        c.emit(&[0xba, 0x9c, 0xff, 0xff, 0xff]);
        c.emit(&[0x4c, 0x8b, 0x54, 0x24, 0x08, 0x49, 0x81, 0xc2]);
        c.emit(&PATH.to_le_bytes());
        c.emit(&[0xb8, 0x08, 0x01, 0x00, 0x00, 0x0f, 0x05]);
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Negative, io);
        self.ok_status(c);
        c.emit(&[0x31, 0xc0, 0x48, 0x83, 0xc4, 0x28, 0xc3]);
        c.bind(busy);
        c.emit(&[0x48, 0x83, 0xc4, 0x28]);
        self.fail(c, 14);
        c.bind(fail_path);
        c.emit(&[0x48, 0x83, 0xc4, 0x10]);
        self.fail(c, 4);
        c.bind(too_big);
        self.fail(c, 7);
        c.bind(create_failed);
        // No temporary file was created by us; do not unlink someone else’s.
        c.emit(&[0x48, 0x83, 0xc4, 0x28]);
        self.fail(c, 3);
        c.bind(io);
        c.emit(&[0x48, 0x83, 0x7c, 0x24, 0x10, 0xff]);
        let closed = c.label();
        c.branch(Cond::Equal, closed);
        c.emit(&[
            0x48, 0x8b, 0x7c, 0x24, 0x10, 0xb8, 0x03, 0x00, 0x00, 0x00, 0x0f, 0x05,
        ]);
        c.bind(closed);
        // unlinkat temp; ignore failure
        c.emit(&[0xbf, 0x9c, 0xff, 0xff, 0xff]);
        c.emit(&[0x48, 0x8b, 0x74, 0x24, 0x08, 0x48, 0x81, 0xc6]);
        c.emit(&TEMP.to_le_bytes());
        c.emit(&[0x31, 0xd2, 0xb8, 0x07, 0x01, 0x00, 0x00, 0x0f, 0x05]);
        c.emit(&[0x48, 0x83, 0xc4, 0x28]);
        self.fail(c, 3);
    }

    fn linux_temp_path(&self, c: &mut Code) {
        // PATH is NUL-terminated. Copy it to TEMP and append ".mikasa-tmp".
        c.emit(&[0x48, 0x8b, 0x74, 0x24, 0x08, 0x48, 0x81, 0xc6]);
        c.emit(&PATH.to_le_bytes());
        c.emit(&[0x48, 0x8b, 0x7c, 0x24, 0x08, 0x48, 0x81, 0xc7]);
        c.emit(&TEMP.to_le_bytes());
        let copy = c.label();
        let copied = c.label();
        c.bind(copy);
        c.emit(&[
            0x8a, 0x06, 0x88, 0x07, 0x48, 0xff, 0xc6, 0x48, 0xff, 0xc7, 0x84, 0xc0,
        ]);
        c.branch(Cond::NotEqual, copy);
        c.bind(copied);
        c.emit(&[0x48, 0xff, 0xcf]); // overwrite the copied NUL
        for byte in b".mikasa-tmp\0" {
            c.emit(&[0xc6, 0x07, *byte, 0x48, 0xff, 0xc7]);
        }
    }

    fn to_wide(&self, c: &mut Code, rt: &Runtime, fail: Label) {
        // Caller RSP is 16-byte aligned. Convert PATH into WIDE and leave the count in EAX.
        c.emit(&[0x48, 0x83, 0xec, 0x40]);
        c.emit(&[0xb9, 0xe9, 0xfd, 0x00, 0x00]); // CP_UTF8
        c.emit(&[0xba, 0x08, 0x00, 0x00, 0x00]); // MB_ERR_INVALID_CHARS
        self.base(c);
        c.emit(&[0x4c, 0x8d, 0x80]);
        c.emit(&PATH.to_le_bytes());
        c.emit(&[0x49, 0xc7, 0xc1, 0xff, 0xff, 0xff, 0xff]);
        self.base(c);
        c.emit(&[0x48, 0x05]);
        c.emit(&WIDE.to_le_bytes());
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x20]);
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x28]);
        c.emit(&(PATH_CAP as u32).to_le_bytes());
        c.call_import(rt.imports[WIN_UTF16]);
        c.emit(&[0x48, 0x83, 0xc4, 0x40, 0x85, 0xc0]);
        c.branch(Cond::Equal, fail);
    }

    fn win_last_error(&self, c: &mut Code, rt: &Runtime) {
        c.emit(&[0x48, 0x83, 0xec, 0x20]);
        c.call_import(rt.imports[6]);
        c.emit(&[0x48, 0x83, 0xc4, 0x20]);
    }

    fn windows_read(&self, c: &mut Code, rt: &Runtime) {
        let fail = c.label();
        let missing = c.label();
        let denied = c.label();
        let not_file = c.label();
        let too_big = c.label();
        let bad_utf8 = c.label();
        let attr_fail = c.label();
        // Frame: handle +0x08, max +0x10, length +0x18. RSP stays aligned for Win64 calls.
        c.emit(&[0x48, 0x83, 0xec, 0x58, 0x48, 0x89, 0x4c, 0x24, 0x10]);
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x08, 0, 0, 0, 0]);
        self.to_wide(c, rt, fail);
        c.emit(&[0x48, 0x83, 0xec, 0x20]);
        self.base(c);
        c.emit(&[0x48, 0x8d, 0x88]);
        c.emit(&WIDE.to_le_bytes());
        c.emit(&[0x31, 0xd2]);
        self.base(c);
        c.emit(&[0x4c, 0x8d, 0x80]);
        c.emit(&SCRATCH.to_le_bytes());
        c.call_import(rt.imports[WIN_ATTR]);
        c.emit(&[0x48, 0x83, 0xc4, 0x20, 0x85, 0xc0]);
        c.branch(Cond::Equal, attr_fail);
        self.base(c);
        c.emit(&[0x48, 0x05]);
        c.emit(&SCRATCH.to_le_bytes());
        c.emit(&[0x8b, 0x08, 0xf7, 0xc1, 0x00, 0x04, 0x00, 0x00]);
        c.branch(Cond::NotEqual, not_file);
        c.emit(&[0xf7, 0xc1, 0x10, 0x00, 0x00, 0x00]);
        c.branch(Cond::NotEqual, not_file);
        c.emit(&[0x8b, 0x48, 0x1c, 0x85, 0xc9]);
        c.branch(Cond::NotEqual, too_big);
        c.emit(&[0x8b, 0x40, 0x20, 0x48, 0x3b, 0x44, 0x24, 0x10]);
        c.branch(Cond::Above, too_big);
        c.emit(&[0x48, 0x83, 0xec, 0x40]);
        self.base(c);
        c.emit(&[0x48, 0x8d, 0x88]);
        c.emit(&WIDE.to_le_bytes());
        c.emit(&[
            0xba, 0x00, 0x00, 0x00, 0x80, 0x41, 0xb8, 0x01, 0x00, 0x00, 0x00,
        ]);
        c.emit(&[
            0x45, 0x31, 0xc9, 0x48, 0xc7, 0x44, 0x24, 0x20, 0x03, 0x00, 0x00, 0x00,
        ]);
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x28, 0x00, 0x00, 0x20, 0x00]);
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x30, 0, 0, 0, 0]);
        c.call_import(rt.imports[WIN_CREATE]);
        c.emit(&[0x48, 0x83, 0xc4, 0x40, 0x48, 0x83, 0xf8, 0xff]);
        c.branch(Cond::Equal, fail);
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x08]);
        c.emit(&[0x48, 0x83, 0xec, 0x30]);
        c.emit(&[0x48, 0x8b, 0x4c, 0x24, 0x38]);
        self.base(c);
        c.emit(&[0x48, 0x8d, 0x90]);
        c.emit(&READ.to_le_bytes());
        c.emit(&[0x44, 0x8b, 0x44, 0x24, 0x40, 0x41, 0xff, 0xc0]);
        c.emit(&[
            0x4c, 0x8d, 0x4c, 0x24, 0x28, 0x48, 0xc7, 0x44, 0x24, 0x20, 0, 0, 0, 0,
        ]);
        c.call_import(rt.imports[5]);
        c.emit(&[0x8b, 0x54, 0x24, 0x28, 0x48, 0x83, 0xc4, 0x30, 0x85, 0xc0]);
        c.branch(Cond::Equal, fail);
        c.emit(&[0x48, 0x89, 0x54, 0x24, 0x18]);
        c.emit(&[0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x4c, 0x24, 0x28]);
        c.call_import(rt.imports[WIN_CLOSE]);
        c.emit(&[
            0x48, 0x83, 0xc4, 0x20, 0x48, 0xc7, 0x44, 0x24, 0x08, 0, 0, 0, 0,
        ]);
        c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x18, 0x48, 0x3b, 0x44, 0x24, 0x10]);
        c.branch(Cond::Above, too_big);
        self.base(c);
        c.emit(&[0x48, 0x89, 0x04, 0x24]);
        self.utf8_ok(c, bad_utf8);
        self.alloc_read(c, fail);
        c.emit(&[0x48, 0x83, 0xc4, 0x58, 0xc3]);
        c.bind(attr_fail);
        self.win_last_error(c, rt);
        c.emit(&[0x83, 0xf8, 0x02]);
        c.branch(Cond::Equal, missing);
        c.emit(&[0x83, 0xf8, 0x03]);
        c.branch(Cond::Equal, missing);
        c.emit(&[0x83, 0xf8, 0x05]);
        c.branch(Cond::Equal, denied);
        c.jump(fail);
        for (label, code) in [
            (missing, 1),
            (denied, 2),
            (not_file, 6),
            (too_big, 7),
            (bad_utf8, 8),
            (fail, 3),
        ] {
            c.bind(label);
            c.emit(&[0x48, 0x83, 0x7c, 0x24, 0x08, 0x00]);
            let closed = c.label();
            c.branch(Cond::Equal, closed);
            c.emit(&[0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x4c, 0x24, 0x28]);
            c.call_import(rt.imports[WIN_CLOSE]);
            c.emit(&[0x48, 0x83, 0xc4, 0x20]);
            c.bind(closed);
            c.emit(&[0x48, 0x83, 0xc4, 0x58]);
            self.fail(c, code);
        }
    }

    fn windows_list(&self, c: &mut Code, rt: &Runtime) {
        let bad_limit = c.label();
        let fail_path = c.label();
        let missing = c.label();
        let denied = c.label();
        let not_dir = c.label();
        let io = c.label();
        let too_many = c.label();
        let too_long = c.label();
        let bad_name = c.label();
        let empty = c.label();
        let done = c.label();
        let next = c.label();
        let keep = c.label();
        let next_entry = c.label();
        c.emit(&[0x48, 0x85, 0xc9]);
        c.branch(Cond::Negative, bad_limit);
        c.emit(&[0x48, 0x81, 0xf9]);
        c.emit(&(LIST_CAP as u32).to_le_bytes());
        c.branch(Cond::Above, bad_limit);
        c.emit(&[0x51, 0x50]);
        self.copy_path(c, fail_path);
        c.emit(&[0x58, 0x59]);
        c.emit(&[0x48, 0x83, 0xec, 0x48, 0x48, 0x89, 0x4c, 0x24, 0x08]);
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x10, 0, 0, 0, 0]);
        self.to_wide(c, rt, io);
        c.emit(&[0x48, 0x83, 0xec, 0x20]);
        self.base(c);
        c.emit(&[0x48, 0x8d, 0x88]);
        c.emit(&WIDE.to_le_bytes());
        c.emit(&[0x31, 0xd2]);
        self.base(c);
        c.emit(&[0x4c, 0x8d, 0x80]);
        c.emit(&SCRATCH.to_le_bytes());
        c.call_import(rt.imports[WIN_ATTR]);
        c.emit(&[0x48, 0x83, 0xc4, 0x20, 0x85, 0xc0]);
        let attr_fail = c.label();
        c.branch(Cond::Equal, attr_fail);
        self.base(c);
        c.emit(&[0x48, 0x05]);
        c.emit(&SCRATCH.to_le_bytes());
        c.emit(&[0xf7, 0x00, 0x10, 0x00, 0x00, 0x00]);
        c.branch(Cond::Equal, not_dir);
        self.base(c);
        c.emit(&[0x48, 0xc7, 0x80]);
        c.emit(&LIST_COUNT.to_le_bytes());
        c.emit(&[0, 0, 0, 0]);
        c.emit(&[0x48, 0xc7, 0x40, 0x08, 0, 0, 0, 0]);
        self.append_star(c);
        c.emit(&[0x48, 0x83, 0xec, 0x20]);
        self.base(c);
        c.emit(&[0x48, 0x8d, 0x88]);
        c.emit(&WIDE.to_le_bytes());
        self.base(c);
        c.emit(&[0x48, 0x8d, 0x90]);
        c.emit(&FIND.to_le_bytes());
        c.call_import(rt.imports[WIN_FIND_FIRST]);
        c.emit(&[0x48, 0x83, 0xc4, 0x20, 0x48, 0x83, 0xf8, 0xff]);
        c.branch(Cond::Equal, empty);
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x10]);
        c.bind(next);
        self.base(c);
        c.emit(&[0x48, 0x8d, 0xb8]);
        c.emit(&(FIND + 44).to_le_bytes());
        c.emit(&[0x66, 0x83, 0x3f, 0x2e]);
        c.branch(Cond::NotEqual, keep);
        c.emit(&[0x66, 0x83, 0x7f, 0x02, 0x00]);
        c.branch(Cond::Equal, next_entry);
        c.emit(&[0x66, 0x83, 0x7f, 0x02, 0x2e]);
        c.branch(Cond::NotEqual, keep);
        c.emit(&[0x66, 0x83, 0x7f, 0x04, 0x00]);
        c.branch(Cond::Equal, next_entry);
        c.bind(keep);
        c.emit(&[0x48, 0x83, 0xec, 0x40]);
        c.emit(&[0xb9, 0xe9, 0xfd, 0x00, 0x00, 0xba, 0x80, 0x00, 0x00, 0x00]);
        self.base(c);
        c.emit(&[0x4c, 0x8d, 0x80]);
        c.emit(&(FIND + 44).to_le_bytes());
        c.emit(&[0x49, 0xc7, 0xc1, 0xff, 0xff, 0xff, 0xff]);
        self.base(c);
        c.emit(&[0x48, 0x05]);
        c.emit(&READ.to_le_bytes());
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x20]);
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x28, 0x00, 0x04, 0x00, 0x00]);
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x30, 0, 0, 0, 0]);
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x38, 0, 0, 0, 0]);
        c.call_import(rt.imports[WIN_UTF8]);
        c.emit(&[0x48, 0x83, 0xc4, 0x40, 0x85, 0xc0]);
        c.branch(Cond::Equal, bad_name);
        c.emit(&[0xff, 0xc8, 0x48, 0x89, 0x44, 0x24, 0x28]); // bytes without NUL
        self.base(c);
        c.emit(&[0x48, 0x8b, 0x90]);
        c.emit(&LIST_COUNT.to_le_bytes());
        c.emit(&[0x48, 0x3b, 0x54, 0x24, 0x08]);
        c.branch(Cond::AboveEqual, too_many);
        c.emit(&[
            0x48, 0x8b, 0x50, 0x08, 0x48, 0x03, 0x54, 0x24, 0x28, 0x48, 0x81, 0xfa,
        ]);
        c.emit(&(NAME_CAP as u32).to_le_bytes());
        c.branch(Cond::Above, too_long);
        c.emit(&[0x48, 0x8b, 0x50, 0x08, 0x48, 0x8d, 0xbc, 0x10]);
        c.emit(&NAMES.to_le_bytes());
        c.emit(&[0x8b, 0x4c, 0x24, 0x28, 0x89, 0x0f, 0x48, 0x83, 0xc7, 0x04]);
        c.emit(&[0x48, 0x8b, 0xf0, 0x48, 0x81, 0xc6]);
        c.emit(&READ.to_le_bytes());
        // rsi must be the converted name; base() left data in rax, then we used rax.
        self.base(c);
        c.emit(&[0x48, 0x8d, 0xb0]);
        c.emit(&READ.to_le_bytes());
        c.emit(&[0x8b, 0x4c, 0x24, 0x28, 0xfc, 0xf3, 0xa4]);
        self.base(c);
        c.emit(&[
            0x48, 0x8b, 0x48, 0x08, 0x48, 0x03, 0x4c, 0x24, 0x28, 0x48, 0x83, 0xc1, 0x04,
        ]);
        c.emit(&[0x48, 0x89, 0x48, 0x08]);
        c.emit(&[0x48, 0x8b, 0x90]);
        c.emit(&LIST_COUNT.to_le_bytes());
        c.emit(&[0x48, 0xff, 0xc2, 0x48, 0x89, 0x90]);
        c.emit(&LIST_COUNT.to_le_bytes());
        c.bind(next_entry);
        c.emit(&[0x48, 0x83, 0xec, 0x20]);
        c.emit(&[0x48, 0x8b, 0x4c, 0x24, 0x30]);
        self.base(c);
        c.emit(&[0x48, 0x8d, 0x90]);
        c.emit(&FIND.to_le_bytes());
        c.call_import(rt.imports[WIN_FIND_NEXT]);
        c.emit(&[0x48, 0x83, 0xc4, 0x20, 0x85, 0xc0]);
        c.branch(Cond::NotEqual, next);
        self.win_last_error(c, rt);
        c.emit(&[0x83, 0xf8, 0x12]);
        c.branch(Cond::NotEqual, io);
        c.jump(done);
        c.bind(empty);
        self.win_last_error(c, rt);
        c.emit(&[0x83, 0xf8, 0x02]);
        c.branch(Cond::Equal, done);
        c.emit(&[0x83, 0xf8, 0x12]);
        c.branch(Cond::NotEqual, io);
        c.bind(done);
        c.emit(&[0x48, 0x83, 0x7c, 0x24, 0x10, 0x00]);
        let closed = c.label();
        c.branch(Cond::Equal, closed);
        c.emit(&[0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x4c, 0x24, 0x30]);
        c.call_import(rt.imports[WIN_FIND_CLOSE]);
        c.emit(&[0x48, 0x83, 0xc4, 0x20]);
        c.bind(closed);
        self.sort_names(c);
        self.base(c);
        c.emit(&[0x48, 0x05]);
        c.emit(&LIST_COUNT.to_le_bytes());
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x38]);
        self.ok_status(c);
        c.emit(&[0x48, 0x8b, 0x44, 0x24, 0x38, 0x48, 0x83, 0xc4, 0x48, 0xc3]);
        c.bind(attr_fail);
        self.win_last_error(c, rt);
        c.emit(&[0x83, 0xf8, 0x02]);
        c.branch(Cond::Equal, missing);
        c.emit(&[0x83, 0xf8, 0x03]);
        c.branch(Cond::Equal, missing);
        c.emit(&[0x83, 0xf8, 0x05]);
        c.branch(Cond::Equal, denied);
        c.jump(io);
        c.bind(fail_path);
        c.emit(&[0x48, 0x83, 0xc4, 0x10]);
        self.fail(c, 4);
        c.bind(bad_limit);
        self.fail(c, 10);
        for (label, code) in [
            (missing, 1),
            (denied, 2),
            (not_dir, 9),
            (io, 3),
            (too_many, 11),
            (too_long, 12),
            (bad_name, 13),
        ] {
            c.bind(label);
            c.emit(&[0x48, 0x83, 0x7c, 0x24, 0x10, 0x00]);
            let closed = c.label();
            c.branch(Cond::Equal, closed);
            c.emit(&[0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x4c, 0x24, 0x30]);
            c.call_import(rt.imports[WIN_FIND_CLOSE]);
            c.emit(&[0x48, 0x83, 0xc4, 0x20]);
            c.bind(closed);
            c.emit(&[0x48, 0x83, 0xc4, 0x48]);
            self.fail(c, code);
        }
    }

    fn append_star(&self, c: &mut Code) {
        // EAX holds the UTF-16 count including NUL. Append L"\\*" before that NUL.
        let ready = c.label();
        c.emit(&[0x48, 0x83, 0xf8, 0x02]);
        c.branch(Cond::Below, ready);
        self.base(c);
        c.emit(&[0x48, 0x8d, 0x90]);
        c.emit(&WIDE.to_le_bytes());
        // reload count from the conversion result saved by caller? EAX was clobbered by base().
        // Recompute length by scanning.
        c.emit(&[0x48, 0x89, 0xd6, 0x31, 0xc9]);
        let scan = c.label();
        c.bind(scan);
        c.emit(&[0x66, 0x83, 0x3c, 0x4e, 0x00]);
        let scanned = c.label();
        c.branch(Cond::Equal, scanned);
        c.emit(&[0x48, 0xff, 0xc1]);
        c.jump(scan);
        c.bind(scanned);
        c.emit(&[0x48, 0x85, 0xc9]);
        c.branch(Cond::Equal, ready);
        c.emit(&[0x66, 0x8b, 0x44, 0x4e, 0xfe, 0x66, 0x83, 0xf8, 0x5c]);
        let slash = c.label();
        c.branch(Cond::Equal, slash);
        c.emit(&[0x66, 0x83, 0xf8, 0x2f]);
        c.branch(Cond::Equal, slash);
        // `C:` is the current directory of that drive, listed as `C:*`.
        let separate = c.label();
        c.emit(&[0x48, 0x83, 0xf9, 0x02]);
        c.branch(Cond::NotEqual, separate);
        c.emit(&[0x66, 0x83, 0xf8, 0x3a]);
        c.branch(Cond::Equal, slash);
        c.bind(separate);
        c.emit(&[0x66, 0xc7, 0x04, 0x4e, 0x5c, 0x00, 0x48, 0xff, 0xc1]);
        c.bind(slash);
        c.emit(&[
            0x66, 0xc7, 0x04, 0x4e, 0x2a, 0x00, 0x66, 0xc7, 0x44, 0x4e, 0x02, 0x00, 0x00,
        ]);
        c.bind(ready);
    }

    fn windows_write(&self, c: &mut Code, rt: &Runtime) {
        let fail = c.label();
        let too_big = c.label();
        let fail_path = c.label();
        let create_fail = c.label();
        c.emit(&[0x8b, 0x11, 0x48, 0x81, 0xfa]);
        c.emit(&(16u32 * 1024 * 1024).to_le_bytes());
        c.branch(Cond::Above, too_big);
        c.emit(&[0x51, 0x50]);
        self.copy_path(c, fail_path);
        c.emit(&[0x58, 0x59]);
        c.emit(&[0x48, 0x83, 0xec, 0x48, 0x48, 0x89, 0x0c, 0x24]);
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x08, 0, 0, 0, 0]);
        self.to_wide(c, rt, fail);
        self.windows_temp_path(c);
        c.emit(&[0x48, 0x83, 0xec, 0x40]);
        self.base(c);
        c.emit(&[0x48, 0x8d, 0x88]);
        c.emit(&TEMP.to_le_bytes());
        c.emit(&[
            0xba, 0x00, 0x00, 0x00, 0x40, 0x45, 0x31, 0xc0, 0x45, 0x31, 0xc9,
        ]);
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x20, 0x01, 0x00, 0x00, 0x00]); // CREATE_NEW
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x28, 0x80, 0x00, 0x00, 0x00]);
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 0x30, 0, 0, 0, 0]);
        c.call_import(rt.imports[WIN_CREATE]);
        c.emit(&[0x48, 0x83, 0xc4, 0x40, 0x48, 0x83, 0xf8, 0xff]);
        c.branch(Cond::Equal, create_fail);
        c.emit(&[0x48, 0x89, 0x44, 0x24, 0x08]);
        c.emit(&[0x48, 0x83, 0xec, 0x30]);
        c.emit(&[0x48, 0x8b, 0x4c, 0x24, 0x38, 0x48, 0x8b, 0x54, 0x24, 0x30]);
        c.emit(&[0x44, 0x8b, 0x02, 0x48, 0x8d, 0x52, 0x04]);
        c.emit(&[
            0x4c, 0x8d, 0x4c, 0x24, 0x28, 0x48, 0xc7, 0x44, 0x24, 0x20, 0, 0, 0, 0,
        ]);
        c.call_import(rt.imports[2]);
        c.emit(&[0x8b, 0x54, 0x24, 0x28, 0x48, 0x83, 0xc4, 0x30, 0x85, 0xc0]);
        c.branch(Cond::Equal, fail);
        c.emit(&[0x48, 0x8b, 0x04, 0x24, 0x39, 0x10]);
        c.branch(Cond::NotEqual, fail);
        c.emit(&[0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x4c, 0x24, 0x28]);
        c.call_import(rt.imports[WIN_FLUSH]);
        c.emit(&[0x48, 0x83, 0xc4, 0x20, 0x85, 0xc0]);
        c.branch(Cond::Equal, fail);
        c.emit(&[0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x4c, 0x24, 0x28]);
        c.call_import(rt.imports[WIN_CLOSE]);
        c.emit(&[
            0x48, 0x83, 0xc4, 0x20, 0x48, 0xc7, 0x44, 0x24, 0x08, 0, 0, 0, 0,
        ]);
        c.emit(&[0x48, 0x83, 0xec, 0x20]);
        self.base(c);
        c.emit(&[0x48, 0x8d, 0x88]);
        c.emit(&TEMP.to_le_bytes());
        self.base(c);
        c.emit(&[0x48, 0x8d, 0x90]);
        c.emit(&WIDE.to_le_bytes());
        c.emit(&[0x41, 0xb8, 0x01, 0x00, 0x00, 0x00]); // MOVEFILE_REPLACE_EXISTING
        c.call_import(rt.imports[WIN_MOVE]);
        c.emit(&[0x48, 0x83, 0xc4, 0x20, 0x85, 0xc0]);
        c.branch(Cond::Equal, fail);
        self.ok_status(c);
        c.emit(&[0x31, 0xc0, 0x48, 0x83, 0xc4, 0x48, 0xc3]);
        c.bind(fail_path);
        c.emit(&[0x48, 0x83, 0xc4, 0x10]);
        self.fail(c, 4);
        c.bind(too_big);
        self.fail(c, 7);
        // A missing directory or a refused one keeps its own status.
        c.bind(create_fail);
        self.win_last_error(c, rt);
        for (error, code) in [(2u8, 1u8), (3, 1), (5, 2)] {
            let next = c.label();
            c.emit(&[0x83, 0xf8, error]);
            c.branch(Cond::NotEqual, next);
            c.emit(&[0x48, 0x83, 0xc4, 0x48]);
            self.fail(c, code);
            c.bind(next);
        }
        c.emit(&[0x48, 0x83, 0xc4, 0x48]);
        self.fail(c, 3);
        c.bind(fail);
        c.emit(&[0x48, 0x83, 0x7c, 0x24, 0x08, 0x00]);
        let closed = c.label();
        c.branch(Cond::Equal, closed);
        c.emit(&[0x48, 0x83, 0xec, 0x20, 0x48, 0x8b, 0x4c, 0x24, 0x28]);
        c.call_import(rt.imports[WIN_CLOSE]);
        c.emit(&[0x48, 0x83, 0xc4, 0x20]);
        c.bind(closed);
        c.emit(&[0x48, 0x83, 0xec, 0x20]);
        self.base(c);
        c.emit(&[0x48, 0x8d, 0x88]);
        c.emit(&TEMP.to_le_bytes());
        c.call_import(rt.imports[WIN_DELETE]);
        c.emit(&[0x48, 0x83, 0xc4, 0x20, 0x48, 0x83, 0xc4, 0x48]);
        self.fail(c, 3);
    }

    fn windows_temp_path(&self, c: &mut Code) {
        self.base(c);
        c.emit(&[0x48, 0x8d, 0xb0]);
        c.emit(&WIDE.to_le_bytes());
        self.base(c);
        c.emit(&[0x48, 0x8d, 0xb8]);
        c.emit(&TEMP.to_le_bytes());
        let copy = c.label();
        c.bind(copy);
        c.emit(&[
            0x66, 0x8b, 0x06, 0x66, 0x89, 0x07, 0x48, 0x83, 0xc6, 0x02, 0x48, 0x83, 0xc7, 0x02,
        ]);
        c.emit(&[0x66, 0x85, 0xc0]);
        c.branch(Cond::NotEqual, copy);
        c.emit(&[0x48, 0x83, 0xef, 0x02]);
        for unit in ".mikasa-tmp".encode_utf16() {
            c.emit(&[
                0x66,
                0xc7,
                0x07,
                unit as u8,
                (unit >> 8) as u8,
                0x48,
                0x83,
                0xc7,
                0x02,
            ]);
        }
        c.emit(&[0x66, 0xc7, 0x07, 0, 0]);
    }
}
