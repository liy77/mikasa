//! Freestanding, position-independent x86-64 runtime for emitted programs.
//! Private ABI: every call site has RSP aligned to 16 bytes, RBP points at
//! the current fixed frame, R15 is the lower stack budget. RBX and R12..R14
//! are reserved for scalar slots and preserved across calls. Other registers
//! may be clobbered. The entry never returns to the OS loader.
use super::x64::{Code, Cond, Label};
use super::Target;

mod files;
mod float;
mod host_code;
mod os_ext_code;
mod stream;
mod strings;
mod time;
mod vector;
use crate::native_ir::vector::VecOp;
use files::Files;
pub(crate) use files::FsOp;
use stream::Stream;
pub(crate) use stream::StreamOp;
pub(crate) use stream::BANK as SERVICE_BANK;
use strings::Strings;
use time::Time;
pub(super) use time::TimeImports;
use vector::Heap;
pub(super) use vector::STATE_BYTES as VECTOR_STATE_BYTES;

const WIN_ALLOC: usize = 3;
const WIN_FREE: usize = 4;
const WIN_READ: usize = 5;
const WIN_LAST_ERROR: usize = 6;
pub(super) const WIN_CREATE_THREAD: usize = files::WIN_FS_IMPORTS;
pub(super) const WIN_WAIT_THREAD: usize = WIN_CREATE_THREAD + 1;
pub(super) const WIN_SLEEP: usize = WIN_CREATE_THREAD + 2;
pub(super) const WIN_CURRENT_THREAD: usize = WIN_CREATE_THREAD + 3;
pub(super) const WIN_SYSTEM_TIME: usize = WIN_CURRENT_THREAD + 1;
pub(super) const WIN_QPC: usize = WIN_SYSTEM_TIME + 1;
pub(super) const WIN_QPF: usize = WIN_QPC + 1;
// Additional closed OS I/O imports. Keep the appended range contiguous.
pub(super) const WIN_CLOSE_HANDLE: usize = 8;
pub(super) const WIN_MB_TO_WIDE: usize = 16;
pub(super) const WIN_WIDE_TO_MB: usize = 17;
pub(super) const WIN_SET_LAST_ERROR: usize = WIN_QPF + 1;
pub(super) const WIN_GET_ENVIRONMENT: usize = WIN_SET_LAST_ERROR + 1;
pub(super) const WIN_CREATE_PROCESS: usize = WIN_GET_ENVIRONMENT + 1;
pub(super) const WIN_GET_EXIT_CODE: usize = WIN_CREATE_PROCESS + 1;
pub(super) const WIN_LOAD_LIBRARY: usize = WIN_GET_EXIT_CODE + 1;
pub(super) const WIN_GET_PROC: usize = WIN_LOAD_LIBRARY + 1;
pub(super) const WIN_PEEK_PIPE: usize = WIN_GET_PROC + 1;
pub(super) const WIN_COMMAND_LINE: usize = WIN_PEEK_PIPE + 1;
pub(super) const WIN_HANDLE_INFO: usize = WIN_COMMAND_LINE + 1;
pub(super) const WIN_CREATE_DIR: usize = WIN_HANDLE_INFO + 1;
pub(super) const WIN_REMOVE_DIR: usize = WIN_CREATE_DIR + 1;
pub(super) const WIN_COPY_FILE: usize = WIN_REMOVE_DIR + 1;
pub(super) const WIN_IMPORT_COUNT: usize = WIN_COPY_FILE + 1;
// Names the generated blocks of os_ext_code.rs use for earlier imports.
const WIN_WRITE_FILE: usize = 2;
const WIN_CREATE_FILE: usize = 7;
const WIN_ATTRIBUTES: usize = 9;
const WIN_DELETE_FILE: usize = 13;
const WIN_MOVE_FILE: usize = 14;

pub(super) struct Runtime {
    target: Target,
    hosted_stream: bool,
    pub imports: [Label; WIN_IMPORT_COUNT],
    pub arithmetic_error: Label,
    atomic_error: Option<Label>,
    /// Where a broken contract of each named function stops the program.
    contract_errors: Vec<(String, Label)>,
    pub stack_error: Label,
    pub number: Label,
    pub text_mark: Label,
    pub text_release: Label,
    /// Forgets the text packed since the mark, but keeps the text itself.
    pub text_unpin: Label,
    /// Release that is skipped when text was packed into a value since the mark.
    pub text_release_kept: Label,
    pub text_pin: Label,
    float_number: Option<Label>,
    write: Label,
    raw_write: Label,
    io_error: Label,
    stream: Option<Stream>,
    vectors: Option<Heap>,
    strings: Option<Strings>,
    files: Option<Files>,
    time: Option<Time>,
}

impl Runtime {
    pub fn new(c: &mut Code, target: Target, hosted_stream: bool) -> Self {
        Self {
            target,
            hosted_stream,
            imports: std::array::from_fn(|_| c.label()),
            arithmetic_error: c.label(),
            atomic_error: None,
            contract_errors: Vec::new(),
            stack_error: c.label(),
            number: c.label(),
            text_mark: c.label(),
            text_release: c.label(),
            text_unpin: c.label(),
            text_release_kept: c.label(),
            text_pin: c.label(),
            float_number: None,
            write: c.label(),
            raw_write: c.label(),
            io_error: c.label(),
            stream: None,
            vectors: None,
            strings: None,
            files: None,
            time: None,
        }
    }

    pub fn target(&self) -> Target {
        self.target
    }

    pub fn contract_labels(&self) -> Vec<Label> {
        self.contract_errors
            .iter()
            .map(|(_, label)| *label)
            .collect()
    }

    /// The stop for a contract of `function` that does not hold.
    pub fn contract_error(&mut self, c: &mut Code, function: &str) -> Label {
        if let Some((_, label)) = self
            .contract_errors
            .iter()
            .find(|(name, _)| name == function)
        {
            return *label;
        }
        let label = c.label();
        self.contract_errors.push((function.to_owned(), label));
        label
    }

    pub fn time_entry(&mut self, c: &mut Code, op: crate::native_time::TimeOp) -> Label {
        self.time
            .get_or_insert_with(Time::default)
            .entry(c, op, self.target)
    }

    pub(super) fn time_imports(&self) -> TimeImports {
        self.time.as_ref().map(Time::imports).unwrap_or_default()
    }

    pub fn host_entry(&mut self, c: &mut Code, text: bool) -> Result<Label, String> {
        if self.hosted_stream {
            return Err("`@std` host operations are not allowed in hosted stdin/stdout".into());
        }
        let cut = self.string_wide(c, false);
        self.fs_entry(c, FsOp::Status);
        Ok(self.files.as_mut().unwrap().host(c, cut, text))
    }

    pub fn fs_entry(&mut self, c: &mut Code, op: FsOp) -> Label {
        self.strings
            .get_or_insert_with(Strings::default)
            .allow_file_text(c);
        let strings = self
            .strings
            .as_ref()
            .and_then(Strings::arena_label)
            .unwrap();
        self.files
            .get_or_insert_with(|| Files::new(c, strings))
            .entry(c, op)
    }

    pub fn fs_data(&self) -> Option<(Label, u32)> {
        self.files.as_ref().map(Files::data)
    }

    pub fn vector_op(&mut self, c: &mut Code, op: VecOp) -> Label {
        self.vectors.get_or_insert_with(|| Heap::new(c)).op(c, op)
    }

    /// Inlines the common path of a vector operation; false when it has none.
    pub fn vector_inline(&mut self, c: &mut Code, op: VecOp) -> bool {
        self.vectors
            .get_or_insert_with(|| Heap::new(c))
            .emit_inline(c, op)
    }

    pub fn vector_data(&self) -> Option<Label> {
        self.vectors.as_ref().and_then(Heap::data)
    }

    pub fn concat(&mut self, c: &mut Code) {
        self.strings.get_or_insert_with(Strings::default).concat(c);
    }

    pub fn string_slice(&mut self, c: &mut Code) -> Label {
        self.strings.get_or_insert_with(Strings::default).slice(c)
    }

    pub fn string_wide(&mut self, c: &mut Code, from_bytes: bool) -> Label {
        self.strings
            .get_or_insert_with(Strings::default)
            .wide(c, from_bytes)
    }

    pub fn string_from_bytes(&mut self, c: &mut Code, csv: bool) -> Label {
        self.strings
            .get_or_insert_with(Strings::default)
            .bytes_to_string_entry(c, csv)
    }

    pub fn compare_strings(&mut self, c: &mut Code) {
        self.strings.get_or_insert_with(Strings::default).compare(c);
    }

    /// The entries whose calls can change what a text checkpoint restores.
    pub fn text_writers(&self) -> Vec<Label> {
        let mut all: Vec<Label> = self.strings.iter().flat_map(Strings::writers).collect();
        all.push(self.text_pin);
        all.extend(self.files.iter().flat_map(Files::entries));
        all
    }

    pub fn has_text_arena(&self) -> bool {
        self.strings
            .as_ref()
            .and_then(Strings::arena_label)
            .is_some()
    }

    pub fn string_data(&self) -> Option<(Label, u32)> {
        self.strings.as_ref().and_then(Strings::data)
    }

    pub fn stream_op(&mut self, c: &mut Code, op: StreamOp) -> Result<Label, String> {
        Ok(self.ensure_stream(c, op)?.op(c, op))
    }

    fn ensure_stream(&mut self, c: &mut Code, op: StreamOp) -> Result<&mut Stream, String> {
        if !self.hosted_stream && matches!(op, StreamOp::WriteOutput) {
            return Err("native_hosted_write_output requires a closed hosted adapter".into());
        }
        if self.hosted_stream && !op.hosted_stdio() {
            return Err(format!(
                "`{}` is not allowed in hosted stdin/stdout",
                op.name()
            ));
        }
        if self.target == Target::WindowsX64 && !self.hosted_stream && !op.standalone_windows() {
            return Err(format!(
                "`{}` requires native Linux x86-64 (or a closed hosted adapter)",
                op.name()
            ));
        }
        let stream = self.stream.get_or_insert_with(|| Stream::new(c));
        if (matches!(op, StreamOp::Service)
            && (stream.uses(StreamOp::StdinReady)
                || stream.uses(StreamOp::Read)
                || stream.uses(StreamOp::OpenArg)
                || stream.uses(StreamOp::ProcessRun)))
            || (stream.uses(StreamOp::Service)
                && matches!(
                    op,
                    StreamOp::StdinReady
                        | StreamOp::Read
                        | StreamOp::OpenArg
                        | StreamOp::ProcessRun
                ))
        {
            return Err("native_service reserves stdin/stdout for the host; raw native_read/open_arg/process_run cannot coexist".into());
        }
        Ok(stream)
    }

    pub fn stream_byte_get(&mut self, c: &mut Code) -> Result<(), String> {
        self.ensure_stream(c, StreamOp::ByteGet)?.emit_byte_get(c);
        Ok(())
    }

    pub fn stream_byte_set(&mut self, c: &mut Code) -> Result<(), String> {
        self.ensure_stream(c, StreamOp::ByteSet)?.emit_byte_set(c);
        Ok(())
    }

    pub fn stream_entry(
        &self,
        c: &mut Code,
        entry: Label,
        start: Label,
        start_pos: usize,
    ) -> Option<(Label, u32)> {
        let mut entry = entry;
        if let (Target::LinuxX64, Some(slot)) =
            (self.target, self.files.as_ref().and_then(Files::host_slot))
        {
            // Arguments and environment sit above the return address of this call.
            c.bind(entry);
            c.emit(&[0x48, 0x8d, 0x44, 0x24, 8]); // lea rax,[rsp+8]
            c.emit(&[0x48, 0x8d, 0x0d]); // lea rcx,[rip+data]
            c.relative(slot.0);
            c.emit(&[0x48, 0x89, 0x81]); // mov [rcx+slot],rax
            c.emit(&slot.1.to_le_bytes());
            entry = c.label();
            c.jump(entry);
        }
        match &self.stream {
            Some(stream)
                if self.target == Target::LinuxX64
                    || stream.uses(StreamOp::Service)
                    || stream.uses_args() =>
            {
                c.bind(entry);
                stream.emit_entry(c, start, self);
                Some(stream.data())
            }
            stream => {
                c.bind_at(entry, start_pos);
                stream.as_ref().map(Stream::data)
            }
        }
    }

    pub fn size_service_text(&mut self) {
        if self.has_service() {
            if let Some(strings) = &mut self.strings {
                strings.allow_service_text();
            }
        }
    }

    pub fn has_service(&self) -> bool {
        self.stream
            .as_ref()
            .is_some_and(|stream| stream.uses(StreamOp::Service))
    }

    pub fn has_host(&self) -> bool {
        self.files.as_ref().and_then(Files::host_slot).is_some()
    }

    pub fn has_stream(&self) -> bool {
        self.stream.is_some()
    }

    pub fn stream_imports(&self) -> u64 {
        self.stream.as_ref().map_or(0, Stream::windows_imports)
            | self.files.as_ref().map_or(0, Files::windows_imports)
    }

    pub fn entry(&self, c: &mut Code, start: Label) {
        c.emit(&[0x48, 0x83, 0xe4, 0xf0]); // and rsp,-16
        c.emit(&[0x4c, 0x8d, 0xbc, 0x24]); // lea r15,[rsp-512 KiB]
        c.emit(&(-512_i32 * 1024).to_le_bytes());
        c.call(start);
        self.exit(c, 0);
    }

    pub(super) fn exit(&self, c: &mut Code, status: u8) {
        match self.target {
            Target::LinuxX64 => {
                c.emit(&[0xbf, status, 0, 0, 0]); // mov edi,status
                c.emit(&[0xb8, 231, 0, 0, 0, 0x0f, 0x05]); // SYS_exit_group
            }
            Target::WindowsX64 => {
                c.emit(&[0xb9, status, 0, 0, 0]); // mov ecx,status
                c.emit(&[0x48, 0x83, 0xec, 0x20]); // 32-byte home area
                c.call_import(self.imports[0]);
            }
        }
        c.emit(&[0x0f, 0x0b]); // no fall-through if exit unexpectedly returns
    }

    /// The string in RAX is a pointer to a u32 length and UTF-8 bytes.
    /// EDI contains 1 for stdout or 2 for stderr.
    pub fn string(&self, c: &mut Code) {
        c.emit(&[0x8b, 0x10, 0x48, 0x8d, 0x70, 0x04]); // mov edx,[rax]; lea rsi,[rax+4]
        c.call(self.write);
    }

    pub fn atomic_index_error(&mut self, c: &mut Code) -> Label {
        *self.atomic_error.get_or_insert_with(|| c.label())
    }

    pub fn emit(&self, c: &mut Code, reclaim_text: bool) {
        let arena = self
            .strings
            .as_ref()
            .and_then(Strings::arena_label)
            .filter(|_| reclaim_text);
        // Results, enums and structs keep text as packed handles inside
        // vectors. `pinned` (the word after the arena bytes) is the highest
        // position a packed handle may point below.
        let pinned = self
            .strings
            .as_ref()
            .and_then(Strings::pin_offset)
            .unwrap_or(0);
        // RAX = the mark: the arena position in the low half, `pinned` in the high one.
        // Every release takes it back in RAX.
        c.bind(self.text_mark);
        if let Some(data) = arena {
            c.emit(&[0x4c, 0x8d, 0x1d]); // lea r11,[rip+data]
            c.relative(data);
            c.emit(&[0x41, 0x8b, 0x83]); // mov eax,[r11+pinned]
            c.emit(&pinned.to_le_bytes());
            c.emit(&[0x48, 0xc1, 0xe0, 0x20]); // shl rax,32
            c.emit(&[0x45, 0x8b, 0x13]); // mov r10d,[r11]
            c.emit(&[0x4c, 0x09, 0xd0]); // or rax,r10
        }
        c.emit(&[0xc3]);
        for (label, text) in [(self.text_release, true), (self.text_unpin, false)] {
            c.bind(label);
            if let Some(data) = arena {
                c.emit(&[0x4c, 0x8d, 0x1d]);
                c.relative(data);
                if text {
                    c.emit(&[0x41, 0x89, 0x03]); // mov [r11],eax
                }
                c.emit(&[0x48, 0xc1, 0xe8, 0x20]); // shr rax,32
                c.emit(&[0x41, 0x89, 0x83]); // mov [r11+pinned],eax
                c.emit(&pinned.to_le_bytes());
            }
            c.emit(&[0xc3]);
        }
        c.bind(self.text_release_kept);
        if let Some(data) = arena {
            c.emit(&[0x4c, 0x8d, 0x1d]);
            c.relative(data);
            c.emit(&[0x41, 0x39, 0x83]); // cmp [r11+pinned],eax
            c.emit(&pinned.to_le_bytes());
            c.emit(&[0x77, 0x03]); // ja keep
            c.emit(&[0x41, 0x89, 0x03]); // mov [r11],eax
        }
        c.emit(&[0xc3]);
        // RAX (the value being packed) is preserved.
        c.bind(self.text_pin);
        if let Some(data) = arena {
            c.emit(&[0x4c, 0x8d, 0x1d]);
            c.relative(data);
            c.emit(&[0x45, 0x8b, 0x13]); // mov r10d,[r11]
            c.emit(&[0x45, 0x89, 0x93]); // mov [r11+pinned],r10d
            c.emit(&pinned.to_le_bytes());
        }
        c.emit(&[0xc3]);
        for (label, message) in [
            (
                self.arithmetic_error,
                "astra: integer overflow or division by zero\n",
            ),
            (self.stack_error, "astra: native stack budget exceeded\n"),
        ] {
            c.bind(label);
            c.string(message);
            c.emit(&[0xbf, 2, 0, 0, 0]); // stderr
            self.string(c);
            self.exit(c, 1);
        }
        for (name, label) in &self.contract_errors {
            c.bind(*label);
            c.string(&format!("astra: a contract of `{name}` does not hold\n"));
            c.emit(&[0xbf, 2, 0, 0, 0]); // stderr
            self.string(c);
            self.exit(c, 1);
        }
        if let Some(label) = self.atomic_error {
            c.bind(label);
            c.string("astra: atomic index must be 0..63\n");
            c.emit(&[0xbf, 2, 0, 0, 0]); // stderr
            self.string(c);
            self.exit(c, 1);
        }
        c.bind(self.io_error);
        c.emit(&[0x48, 0x83, 0xe4, 0xf0]); // failure can arise at either stack alignment
        self.exit(c, 2);

        self.emit_decimal(c);
        if let Some(entry) = self.float_number {
            self.emit_float_decimal(c, entry);
        }
        c.bind(self.write);
        if let Some(stdout) = self.stream.as_ref().and_then(Stream::framed_stdout) {
            // stdout events are framed; stderr remains the inherited channel.
            c.emit(&[0x83, 0xff, 1]); // cmp edi,1
            c.branch(Cond::Equal, stdout);
        }
        c.bind(self.raw_write);
        let done = c.label();
        c.emit(&[0x48, 0x85, 0xd2]); // test rdx,rdx
        c.branch(Cond::Equal, done);
        match self.target {
            Target::LinuxX64 => self.emit_linux_write(c),
            Target::WindowsX64 => self.emit_windows_write(c),
        }
        c.bind(done);
        c.emit(&[0xc3]);
        if let Some(stream) = &self.stream {
            stream.emit(c, self);
        }
        if let Some(vectors) = &self.vectors {
            vectors.emit(c, self);
        }
        if let Some(strings) = &self.strings {
            strings.emit(c, self);
        }
        if let Some(files) = &self.files {
            files.emit(c, self);
        }
        if let Some(time) = &self.time {
            time.emit(c, self);
        }
    }

    fn emit_decimal(&self, c: &mut Code) {
        c.bind(self.number);
        let digits = c.label();
        let write = c.label();
        c.emit(&[0x48, 0x83, 0xec, 40, 0x48, 0x8d, 0x74, 0x24, 32]); // 32-byte buffer, aligned
        c.emit(&[0x49, 0x89, 0xc0, 0xb9, 10, 0, 0, 0]); // r8 = signed input; ecx = 10
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::NonNegative, digits);
        // Unsigned magnitude: wrapping NEG of i64::MIN is exactly 2^63.
        c.emit(&[0x48, 0xf7, 0xd8]);
        c.bind(digits);
        c.emit(&[0x31, 0xd2, 0x48, 0xf7, 0xf1]); // xor edx,edx; div rcx
        c.emit(&[0x80, 0xc2, b'0', 0x48, 0xff, 0xce, 0x88, 0x16]); // *--rsi = '0' + dl
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::NotEqual, digits);
        c.emit(&[0x4d, 0x85, 0xc0]); // test r8,r8
        c.branch(Cond::NonNegative, write);
        c.emit(&[0x48, 0xff, 0xce, 0xc6, 0x06, b'-']);
        c.bind(write);
        c.emit(&[0x48, 0x8d, 0x54, 0x24, 32, 0x48, 0x29, 0xf2]); // rdx = buffer_end - rsi
        c.call(self.write);
        c.emit(&[0x48, 0x83, 0xc4, 40, 0xc3]);
    }

    fn emit_linux_write(&self, c: &mut Code) {
        let retry = c.label();
        c.bind(retry);
        c.emit(&[0xb8, 1, 0, 0, 0, 0x0f, 0x05]); // SYS_write(fd,ptr,len)
        c.emit(&[0x48, 0x83, 0xf8, 0xfc]);
        c.branch(Cond::Equal, retry); // EINTR
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::LessEqual, self.io_error);
        c.emit(&[0x48, 0x01, 0xc6, 0x48, 0x29, 0xc2]); // ptr += n; len -= n
        c.branch(Cond::NotEqual, retry);
    }

    fn emit_windows_write(&self, c: &mut Code) {
        let retry = c.label();
        // Win64: [0..32) home space, +32 fifth parameter (OVERLAPPED*),
        // +40 bytes written, +48 HANDLE, +56 pointer, +64 remaining count.
        c.emit(&[0x48, 0x83, 0xec, 72]);
        c.emit(&[0x48, 0x89, 0x74, 0x24, 56, 0x48, 0x89, 0x54, 0x24, 64]);
        c.emit(&[0xb9, 0xf6, 0xff, 0xff, 0xff, 0x29, 0xf9]); // ecx = -10 - fd
        c.call_import(self.imports[1]); // GetStdHandle
        c.emit(&[0x48, 0x89, 0x44, 0x24, 48]);
        c.bind(retry);
        c.emit(&[0x48, 0x8b, 0x4c, 0x24, 48, 0x48, 0x8b, 0x54, 0x24, 56]); // rcx,rdx
        c.emit(&[0x44, 0x8b, 0x44, 0x24, 64, 0x4c, 0x8d, 0x4c, 0x24, 40]); // r8d,r9
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 32, 0, 0, 0, 0]); // null OVERLAPPED
        c.call_import(self.imports[2]); // WriteFile
        c.emit(&[0x85, 0xc0]);
        c.branch(Cond::Equal, self.io_error);
        c.emit(&[0x8b, 0x44, 0x24, 40, 0x85, 0xc0]);
        c.branch(Cond::Equal, self.io_error);
        c.emit(&[0x48, 0x01, 0x44, 0x24, 56, 0x48, 0x29, 0x44, 0x24, 64]);
        c.branch(Cond::NotEqual, retry);
        c.emit(&[0x48, 0x83, 0xc4, 72]);
    }
}
