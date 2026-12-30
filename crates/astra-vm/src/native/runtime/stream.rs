//! Native byte streams. Programs see a single process-private, initially
//! zeroed memory bank of bytes, never pointers, borrowed addresses or arbitrary
//! file descriptors. Every access (including kernel copies) checks its range
//! with unsigned comparisons before adding an offset to the bank base.
use super::{Code, Cond, Label, Runtime};
mod os_code;
mod service;
use crate::native::{Target, Ty};
use mikasa_syntax::capabilities::Capability;

/// A closed set of supported native operations. Every operation has IO effects,
/// including observing bytes written elsewhere in the same process.
#[derive(Clone, Copy, Debug)]
#[repr(u8)]
pub(crate) enum StreamOp {
    Argc,
    ArgLoad,
    OpenArg,
    Read,
    StdinReady,
    ByteGet,
    ByteSet,
    Base64Pairs,
    Base64Unpairs,
    Move,
    Write,
    Exit,
    WriteOutput,
    Fill,
    EnvGet,
    ProcessRun,
    TcpConnect,
    TcpSend,
    TcpRecv,
    TcpClose,
    UdpConnect,
    UdpSend,
    UdpRecv,
    UdpClose,
    Service,
}

impl StreamOp {
    const ALL: [Self; 25] = [
        Self::Argc,
        Self::ArgLoad,
        Self::OpenArg,
        Self::Read,
        Self::StdinReady,
        Self::ByteGet,
        Self::ByteSet,
        Self::Base64Pairs,
        Self::Base64Unpairs,
        Self::Move,
        Self::Write,
        Self::Exit,
        Self::WriteOutput,
        Self::Fill,
        Self::EnvGet,
        Self::ProcessRun,
        Self::TcpConnect,
        Self::TcpSend,
        Self::TcpRecv,
        Self::TcpClose,
        Self::UdpConnect,
        Self::UdpSend,
        Self::UdpRecv,
        Self::UdpClose,
        Self::Service,
    ];
    pub(crate) const CAPACITY: u32 = crate::native_services::BANK_SIZE as u32;

    pub(crate) fn named(name: &str) -> Option<Self> {
        // Keep the lookup cheap on an ordinary scalar function call.
        Some(match name {
            "native_argc" => Self::Argc,
            "native_arg_load" => Self::ArgLoad,
            "native_open_arg" => Self::OpenArg,
            "native_read" => Self::Read,
            "native_stdin_ready" => Self::StdinReady,
            "native_byte_get" => Self::ByteGet,
            "native_byte_set" => Self::ByteSet,
            "native_base64_pairs" => Self::Base64Pairs,
            "native_base64_unpairs" => Self::Base64Unpairs,
            "native_move" => Self::Move,
            "native_write" => Self::Write,
            "native_hosted_write_output" => Self::WriteOutput,
            "native_exit" => Self::Exit,
            "native_buffer_fill" => Self::Fill,
            "native_env_get" => Self::EnvGet,
            "native_process_run" => Self::ProcessRun,
            "native_tcp_connect" => Self::TcpConnect,
            "native_tcp_send" => Self::TcpSend,
            "native_tcp_recv" => Self::TcpRecv,
            "native_tcp_close" => Self::TcpClose,
            "native_udp_connect" => Self::UdpConnect,
            "native_udp_send" => Self::UdpSend,
            "native_udp_recv" => Self::UdpRecv,
            "native_udp_close" => Self::UdpClose,
            "native_service" => Self::Service,
            _ => return None,
        })
    }

    pub(super) fn hosted_stdio(self) -> bool {
        matches!(
            self,
            Self::Read
                | Self::ByteGet
                | Self::ByteSet
                | Self::Base64Pairs
                | Self::Base64Unpairs
                | Self::Move
                | Self::Write
                | Self::WriteOutput
                | Self::Exit
        )
    }

    pub(crate) fn standalone_windows(self) -> bool {
        !matches!(self, Self::WriteOutput)
    }

    fn socket(self) -> bool {
        matches!(
            self,
            Self::TcpConnect
                | Self::TcpSend
                | Self::TcpRecv
                | Self::TcpClose
                | Self::UdpConnect
                | Self::UdpSend
                | Self::UdpRecv
                | Self::UdpClose
        )
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Argc => "native_argc",
            Self::ArgLoad => "native_arg_load",
            Self::OpenArg => "native_open_arg",
            Self::Read => "native_read",
            Self::StdinReady => "native_stdin_ready",
            Self::ByteGet => "native_byte_get",
            Self::ByteSet => "native_byte_set",
            Self::Base64Pairs => "native_base64_pairs",
            Self::Base64Unpairs => "native_base64_unpairs",
            Self::Move => "native_move",
            Self::Write => "native_write",
            Self::WriteOutput => "native_hosted_write_output",
            Self::Exit => "native_exit",
            Self::Fill => "native_buffer_fill",
            Self::EnvGet => "native_env_get",
            Self::ProcessRun => "native_process_run",
            Self::TcpConnect => "native_tcp_connect",
            Self::TcpSend => "native_tcp_send",
            Self::TcpRecv => "native_tcp_recv",
            Self::TcpClose => "native_tcp_close",
            Self::UdpConnect => "native_udp_connect",
            Self::UdpSend => "native_udp_send",
            Self::UdpRecv => "native_udp_recv",
            Self::UdpClose => "native_udp_close",
            Self::Service => "native_service",
        }
    }

    pub(crate) fn arity(self) -> usize {
        match self {
            Self::Argc | Self::StdinReady | Self::TcpClose | Self::UdpClose => 0,
            Self::OpenArg | Self::ByteGet | Self::Exit => 1,
            Self::Read
            | Self::ByteSet
            | Self::Write
            | Self::WriteOutput
            | Self::ProcessRun
            | Self::TcpConnect
            | Self::TcpSend
            | Self::TcpRecv
            | Self::UdpConnect
            | Self::UdpSend
            | Self::UdpRecv => 2,
            Self::ArgLoad | Self::Move | Self::Fill => 3,
            Self::EnvGet | Self::Base64Pairs | Self::Base64Unpairs => 4,
            Self::Service => 5,
        }
    }

    pub(crate) fn capabilities(self) -> &'static [Capability] {
        use Capability::{Env, Fs, Io, Net, Process};
        match self {
            Self::Service => &[Io, Net, Fs, Env, Process],
            Self::StdinReady => &[Io],
            Self::Argc | Self::ArgLoad => &[Env],
            Self::OpenArg => &[Fs, Env],
            Self::Exit => &[Process],
            Self::ProcessRun => &[Process, Env],
            Self::EnvGet => &[Env, Io],
            Self::TcpConnect | Self::TcpClose | Self::UdpConnect | Self::UdpClose => &[Net],
            Self::TcpSend | Self::TcpRecv | Self::UdpSend | Self::UdpRecv => &[Net, Io],
            Self::Read
            | Self::ByteGet
            | Self::ByteSet
            | Self::Base64Pairs
            | Self::Base64Unpairs
            | Self::Move
            | Self::Write
            | Self::WriteOutput
            | Self::Fill => &[Io],
        }
    }

    pub(in crate::native) fn result(self) -> Ty {
        match self {
            Self::Argc
            | Self::ArgLoad
            | Self::StdinReady
            | Self::Read
            | Self::ByteGet
            | Self::Base64Unpairs
            | Self::EnvGet
            | Self::ProcessRun
            | Self::TcpConnect
            | Self::TcpSend
            | Self::TcpRecv
            | Self::TcpClose
            | Self::UdpConnect
            | Self::UdpSend
            | Self::UdpRecv
            | Self::UdpClose
            | Self::Service => Ty::Int,
            _ => Ty::Unit,
        }
    }
}

// The bank starts after the saved initial stack pointer and the encoded input
// fd. 0 means inherited stdin; n>0 denotes the open file descriptor n-1.
const INPUT_FD: u8 = 8;
pub(crate) const BANK: u8 = 16;
/// Thirteen words and the buffer table, see hosted_native_services/mailbox.rs.
const MAILBOX_BYTES: u32 = crate::hosted_native_services::MAILBOX_LEN as u32;

pub(super) struct Stream {
    data: Label,
    op: [Option<Label>; StreamOp::ALL.len()],
    bad_buffer: Label,
    bad_byte: Label,
    bad_base64: Label,
    bad_status: Label,
    bad_arg: Label,
    long_arg: Label,
    open_error: Label,
    read_error: Label,
    socket_init: Label,
    service_init: Label,
    service_stdout: Label,
    service_read_exact: Label,
    service_error: Label,
}

impl Stream {
    pub(super) fn new(c: &mut Code) -> Self {
        Self {
            data: c.label(),
            op: [None; StreamOp::ALL.len()],
            bad_buffer: c.label(),
            bad_byte: c.label(),
            bad_base64: c.label(),
            bad_status: c.label(),
            bad_arg: c.label(),
            long_arg: c.label(),
            open_error: c.label(),
            read_error: c.label(),
            socket_init: c.label(),
            service_init: c.label(),
            service_stdout: c.label(),
            service_read_exact: c.label(),
            service_error: c.label(),
        }
    }

    pub(super) fn op(&mut self, c: &mut Code, op: StreamOp) -> Label {
        *self.op[op as usize].get_or_insert_with(|| c.label())
    }

    pub(super) fn uses(&self, op: StreamOp) -> bool {
        self.op[op as usize].is_some()
    }

    pub(super) fn uses_args(&self) -> bool {
        [StreamOp::Argc, StreamOp::ArgLoad, StreamOp::OpenArg]
            .into_iter()
            .any(|op| self.uses(op))
    }

    fn uses_sockets(&self) -> bool {
        StreamOp::ALL.iter().any(|op| op.socket() && self.uses(*op))
    }

    pub(super) fn windows_imports(&self) -> u64 {
        use super::*;
        let mut mask = 0u64;
        let mut need = |indexes: &[usize]| {
            for &index in indexes {
                mask |= 1 << index;
            }
        };
        if self.uses(StreamOp::Service) {
            need(&[WIN_READ, WIN_PEEK_PIPE, WIN_SLEEP]);
        }
        if self.uses(StreamOp::StdinReady) {
            need(&[WIN_PEEK_PIPE]);
        }
        if self.uses(StreamOp::Read) {
            need(&[WIN_READ, WIN_LAST_ERROR]);
        }
        if self.uses(StreamOp::EnvGet) {
            need(&[
                WIN_GET_ENVIRONMENT,
                WIN_SET_LAST_ERROR,
                WIN_LAST_ERROR,
                WIN_MB_TO_WIDE,
                WIN_WIDE_TO_MB,
            ]);
        }
        if self.uses(StreamOp::ProcessRun) {
            need(&[
                WIN_CREATE_PROCESS,
                WIN_GET_EXIT_CODE,
                WIN_WAIT_THREAD,
                WIN_CLOSE_HANDLE,
                WIN_LAST_ERROR,
                WIN_MB_TO_WIDE,
            ]);
        }
        if self.uses_sockets() {
            need(&[WIN_LOAD_LIBRARY, WIN_GET_PROC]);
        }
        if self.uses_args() {
            mask |= super::os_ext_code::ARGS_WINDOWS_IMPORTS;
        }
        if self.uses(StreamOp::OpenArg) {
            mask |= super::os_ext_code::OPEN_WINDOWS_IMPORTS;
        }
        mask
    }

    pub(super) fn data(&self) -> (Label, u32) {
        // Additional scratch is private and outside the indexable byte bank.
        let extra = if self.uses_sockets() {
            8192 + 65536 + 128
        } else if self.uses(StreamOp::EnvGet) {
            8192 + 65536
        } else if self.uses(StreamOp::ProcessRun) {
            8192
        } else {
            0
        };
        // Then the mailbox of a Windows guest. The last sixteen bytes are where the mailbox is and
        // how much of the bank the next service call sends.
        let mailbox = if self.uses(StreamOp::Service) {
            MAILBOX_BYTES
        } else {
            128
        };
        (
            self.data,
            u32::from(BANK) + StreamOp::CAPACITY + extra + mailbox + 16,
        )
    }

    fn mailbox_offset(&self) -> u32 {
        self.service_length_offset() - 8 - MAILBOX_BYTES
    }

    fn service_length_offset(&self) -> u32 {
        self.data().1 - 8
    }

    pub(super) fn emit_entry(&self, c: &mut Code, start: Label, rt: &Runtime) {
        if rt.target == Target::WindowsX64 && self.uses_args() {
            // Windows passes one command line. Split it into the same table.
            let built = c.label();
            c.emit(&[0x48, 0x83, 0xec, 8]);
            c.call(built);
            c.emit(&[0x48, 0x83, 0xc4, 8]);
            let resume = c.label();
            c.jump(resume);
            c.bind(built);
            super::os_ext_code::args_windows(c, rt, self.data, self.long_arg);
            c.bind(resume);
        }
        if rt.target == Target::LinuxX64 {
            // The Linux x86-64 process enters with RSP 16-byte aligned. Only the
            // runtime's CALL from entry moved it. argc and argv are still live
            // above the initial stack pointer; language frames grow below it.
            c.emit(&[0x48, 0x8d, 0x44, 0x24, 8]); // lea rax,[rsp+8]
            c.emit(&[0x48, 0x89, 0x05]); // mov [rip+data],rax
            c.relative(self.data);
        }
        if self.uses(StreamOp::Service) {
            c.emit(&[0x48, 0x83, 0xec, 8]);
            c.call(self.service_init);
            c.emit(&[0x48, 0x83, 0xc4, 8]);
        }
        c.jump(start);
    }

    fn base(&self, c: &mut Code) {
        c.emit(&[0x4c, 0x8d, 0x05]); // lea r8,[rip+data]
        c.relative(self.data);
    }

    // RAX: offset, RCX: len -> RSI: byte address, RDX: len. The ranges
    // include the zero-size range at the end. Validate before forming RSI.
    fn range(&self, c: &mut Code) {
        c.emit(&[0x48, 0x3d]); // cmp rax,capacity
        c.emit(&StreamOp::CAPACITY.to_le_bytes());
        c.branch(Cond::Above, self.bad_buffer);
        c.emit(&[0xba]); // mov edx,capacity
        c.emit(&StreamOp::CAPACITY.to_le_bytes());
        c.emit(&[0x48, 0x29, 0xc2, 0x48, 0x39, 0xd1]); // sub rdx,rax; cmp rcx,rdx
        c.branch(Cond::Above, self.bad_buffer);
        c.emit(&[0x49, 0x8d, 0x74, 0x00, BANK]); // lea rsi,[r8+rax+BANK]
        c.emit(&[0x48, 0x89, 0xca]); // mov rdx,rcx
    }

    fn byte_offset(&self, c: &mut Code) {
        c.emit(&[0x48, 0x3d]); // cmp rax,capacity
        c.emit(&StreamOp::CAPACITY.to_le_bytes());
        c.branch(Cond::AboveEqual, self.bad_buffer);
    }

    // RAX: user argument index (0 = first after argv[0]) -> RSI: NUL-terminated
    // argument pointer from the kernel-built process stack; clobbers RDX.
    fn arg_ptr(&self, c: &mut Code) {
        c.emit(&[0x49, 0x8b, 0x30, 0x48, 0x8b, 0x16]); // mov rsi,[r8]; mov rdx,[rsi]
        c.emit(&[0x48, 0x85, 0xd2]); // test rdx,rdx
        c.branch(Cond::Equal, self.bad_arg);
        c.emit(&[0x48, 0xff, 0xca, 0x48, 0x39, 0xd0]); // dec rdx; cmp rax,rdx
        c.branch(Cond::AboveEqual, self.bad_arg);
        c.emit(&[0x48, 0x8b, 0x74, 0xc6, 16]); // mov rsi,[rsi+rax*8+16]
    }

    fn checked_byte(&self, c: &mut Code, error: Label) {
        c.emit(&[0x48, 0x81, 0xf9, 255, 0, 0, 0]); // cmp rcx,255
        c.branch(Cond::Above, error);
    }

    pub(super) fn emit(&self, c: &mut Code, rt: &Runtime) {
        for op in StreamOp::ALL {
            let Some(label) = self.op[op as usize] else {
                continue;
            };
            c.bind(label);
            match op {
                StreamOp::Service => {
                    service::invoke(self, c, rt);
                    continue;
                }
                StreamOp::Argc => {
                    self.base(c);
                    c.emit(&[0x49, 0x8b, 0x00, 0x48, 0x8b, 0x00]); // rax = *initial_rsp
                    let done = c.label();
                    c.emit(&[0x48, 0x85, 0xc0]);
                    c.branch(Cond::Equal, done);
                    c.emit(&[0x48, 0xff, 0xc8]); // dec rax
                    c.bind(done);
                }
                StreamOp::ArgLoad => self.emit_arg_load(c),
                StreamOp::OpenArg => match rt.target {
                    Target::LinuxX64 => self.emit_open(c),
                    Target::WindowsX64 => {
                        super::os_ext_code::open_windows(
                            c,
                            rt,
                            self.data,
                            self.bad_arg,
                            self.open_error,
                        );
                        continue;
                    }
                },
                // A closed pipe must wake the caller so it can observe EOF.
                StreamOp::StdinReady => match rt.target {
                    Target::LinuxX64 => {
                        // poll([{fd: 0, events: POLLIN}], 1, 0)
                        c.emit(&[0x6a, 0, 0xc6, 0x44, 0x24, 4, 1]);
                        c.emit(&[0x48, 0x89, 0xe7, 0xbe, 1, 0, 0, 0, 0x31, 0xd2]);
                        c.emit(&[0xb8, 7, 0, 0, 0, 0x0f, 0x05, 0x48, 0x83, 0xc4, 8]);
                    }
                    Target::WindowsX64 => {
                        // PeekNamedPipe(stdin, NULL, 0, NULL, &available, NULL).
                        c.emit(&[0x48, 0x83, 0xec, 56, 0xb9, 0xf6, 0xff, 0xff, 0xff]);
                        c.call_import(rt.imports[1]);
                        c.emit(&[
                            0x48, 0x89, 0xc1, 0x31, 0xd2, 0x45, 0x31, 0xc0, 0x45, 0x31, 0xc9,
                        ]);
                        c.emit(&[0x48, 0x8d, 0x44, 0x24, 48, 0x48, 0x89, 0x44, 0x24, 32]);
                        c.emit(&[0x48, 0x89, 0x54, 0x24, 40]);
                        c.call_import(rt.imports[super::WIN_PEEK_PIPE]);
                        // -1 on broken or unsupported handle, 0/1 otherwise.
                        c.emit(&[0x85, 0xc0, 0x48, 0xc7, 0xc0, 0xff, 0xff, 0xff, 0xff]);
                        let done = c.label();
                        c.branch(Cond::Equal, done);
                        c.emit(&[0x31, 0xc0, 0x83, 0x7c, 0x24, 48, 0, 0x0f, 0x95, 0xc0]);
                        c.bind(done);
                        c.emit(&[0x48, 0x83, 0xc4, 56]);
                    }
                },
                StreamOp::Read => match rt.target {
                    Target::LinuxX64 => self.emit_read(c),
                    Target::WindowsX64 => self.emit_windows_read(c, rt),
                },
                StreamOp::ByteGet => self.emit_byte_get(c),
                StreamOp::ByteSet => self.emit_byte_set(c),
                StreamOp::Base64Pairs => self.emit_base64_pairs(c),
                StreamOp::Base64Unpairs => self.emit_base64_unpairs(c),
                StreamOp::Move => self.emit_move(c),
                StreamOp::Write | StreamOp::WriteOutput => {
                    self.base(c);
                    self.range(c);
                    let fd = if matches!(op, StreamOp::WriteOutput) {
                        2
                    } else {
                        1
                    };
                    c.emit(&[0xbf, fd, 0, 0, 0, 0x48, 0x83, 0xec, 8]); // fixed channel; align RSP
                    c.call(rt.write);
                    c.emit(&[0x48, 0x83, 0xc4, 8, 0x31, 0xc0]); // Unit
                }
                StreamOp::Fill => {
                    os_code::fill(self, c);
                    continue;
                }
                StreamOp::EnvGet => {
                    match rt.target {
                        Target::LinuxX64 => os_code::env_linux(self, c),
                        Target::WindowsX64 => os_code::env_windows(self, c, rt),
                    }
                    continue;
                }
                StreamOp::ProcessRun => {
                    match rt.target {
                        Target::LinuxX64 => os_code::process_linux(self, c),
                        Target::WindowsX64 => os_code::process_windows(self, c, rt),
                    }
                    continue;
                }
                StreamOp::TcpConnect
                | StreamOp::TcpSend
                | StreamOp::TcpRecv
                | StreamOp::TcpClose
                | StreamOp::UdpConnect
                | StreamOp::UdpSend
                | StreamOp::UdpRecv
                | StreamOp::UdpClose => {
                    self.emit_socket(c, rt, op);
                    continue;
                }
                StreamOp::Exit => {
                    c.emit(&[0x48, 0x89, 0xc1]); // mov rcx,rax
                    self.checked_byte(c, self.bad_status);
                    match rt.target {
                        Target::LinuxX64 => c.emit(&[0x89, 0xc7, 0xb8, 60, 0, 0, 0, 0x0f, 0x05]),
                        Target::WindowsX64 => {
                            // ECX already holds the checked 0..=255 status.
                            // 32-byte Win64 home area, plus 8 for alignment.
                            c.emit(&[0x48, 0x83, 0xec, 40]);
                            c.call_import(rt.imports[0]); // ExitProcess
                        }
                    }
                    c.emit(&[0x0f, 0x0b]); // neither exit may fall through
                    continue;
                }
            }
            c.emit(&[0xc3]);
        }

        if self.uses(StreamOp::Service) {
            service::emit_helpers(self, c, rt);
        }
        if self.uses_sockets() && rt.target == Target::WindowsX64 {
            c.bind(self.socket_init);
            self.emit_windows_socket_init(c, rt);
        }

        for (label, message) in [
            (
                self.bad_buffer,
                "astra: native byte bank range out of bounds\n",
            ),
            (self.bad_byte, "astra: native byte value out of range\n"),
            (self.bad_status, "astra: native exit status out of range\n"),
            (self.bad_arg, "astra: native argument index out of bounds\n"),
            (self.long_arg, "astra: native argument exceeds byte limit\n"),
            (self.open_error, "astra: native input open failed\n"),
            (self.read_error, "astra: native input read failed\n"),
        ] {
            c.bind(label);
            c.emit(&[0x48, 0x83, 0xe4, 0xf0]); // trap never returns; align calls
            c.string(message);
            c.emit(&[0xbf, 2, 0, 0, 0]); // stderr
            rt.string(c);
            rt.exit(c, 2);
        }
        if self.uses(StreamOp::Base64Pairs) || self.uses(StreamOp::Base64Unpairs) {
            c.bind(self.bad_base64);
            c.emit(&[0x48, 0x83, 0xe4, 0xf0]);
            c.string("astra: invalid native base64 block length\n");
            c.emit(&[0xbf, 2, 0, 0, 0]);
            rt.string(c);
            rt.exit(c, 2);
        }
    }

    pub(super) fn framed_stdout(&self) -> Option<Label> {
        self.uses(StreamOp::Service).then_some(self.service_stdout)
    }

    fn emit_windows_socket_init(&self, c: &mut Code, rt: &Runtime) {
        os_code::wsa_init(self, c, rt);
    }

    fn emit_socket(&self, c: &mut Code, rt: &Runtime, op: StreamOp) {
        use StreamOp::*;
        match (rt.target, op) {
            (Target::LinuxX64, TcpConnect) => os_code::tcp_connect_linux(self, c),
            (Target::LinuxX64, TcpSend) => os_code::tcp_send_linux(self, c),
            (Target::LinuxX64, TcpRecv) => os_code::tcp_recv_linux(self, c),
            (Target::LinuxX64, TcpClose) => os_code::tcp_close_linux(self, c),
            (Target::LinuxX64, UdpConnect) => os_code::udp_connect_linux(self, c),
            (Target::LinuxX64, UdpSend) => os_code::udp_send_linux(self, c),
            (Target::LinuxX64, UdpRecv) => os_code::udp_recv_linux(self, c),
            (Target::LinuxX64, UdpClose) => os_code::udp_close_linux(self, c),
            (Target::WindowsX64, TcpConnect) => {
                os_code::tcp_connect_windows(self, c, self.socket_init)
            }
            (Target::WindowsX64, TcpSend) => os_code::tcp_send_windows(self, c),
            (Target::WindowsX64, TcpRecv) => os_code::tcp_recv_windows(self, c),
            (Target::WindowsX64, TcpClose) => os_code::tcp_close_windows(self, c),
            (Target::WindowsX64, UdpConnect) => {
                os_code::udp_connect_windows(self, c, self.socket_init)
            }
            (Target::WindowsX64, UdpSend) => os_code::udp_send_windows(self, c),
            (Target::WindowsX64, UdpRecv) => os_code::udp_recv_windows(self, c),
            (Target::WindowsX64, UdpClose) => os_code::udp_close_windows(self, c),
            _ => unreachable!(),
        }
    }

    pub(super) fn emit_byte_get(&self, c: &mut Code) {
        self.byte_offset(c);
        self.base(c);
        c.emit(&[0x41, 0x0f, 0xb6, 0x44, 0x00, BANK]); // movzx eax,[r8+rax+BANK]
    }

    pub(super) fn emit_byte_set(&self, c: &mut Code) {
        self.byte_offset(c);
        self.checked_byte(c, self.bad_byte);
        self.base(c);
        c.emit(&[0x41, 0x88, 0x4c, 0x00, BANK]); // mov [r8+rax+BANK],cl
        c.emit(&[0x31, 0xc0]); // Unit
    }

    // Encode complete triplets using a caller-supplied table of 4096 pairs.
    // Source, destination, and the 8192-byte table are checked before any
    // writes. Destination may not overlap either input range.
    fn emit_base64_pairs(&self, c: &mut Code) {
        c.emit(&[
            0x49, 0x8b, 0x00, // rax = source offset
            0x4d, 0x8b, 0x50, 0xf8, // r10 = destination offset
            0x49, 0x8b, 0x48, 0xf0, // rcx = input length
            0x4d, 0x8b, 0x58, 0xe8, // r11 = table offset
            0x49, 0x89, 0xc9, // r9 = input length
            0x41, 0x53, // save table offset
        ]);
        self.base(c);
        self.range(c);
        c.emit(&[
            0x48, 0x89, 0xf7, // rdi = source address
            0x4c, 0x89, 0xc8, 0x31, 0xd2, // rax = length; edx = 0
            0xb9, 0x03, 0, 0, 0, 0x48, 0xf7, 0xf1, // divide by 3
            0x48, 0x85, 0xd2,
        ]);
        c.branch(Cond::NotEqual, self.bad_base64);
        c.emit(&[
            0x48, 0xc1, 0xe0, 0x02, 0x48, 0x89, 0xc1, // rcx = output length
            0x4c, 0x89, 0xd0, // rax = destination offset
        ]);
        self.range(c);
        c.emit(&[
            0x49, 0x89, 0xf2, // r10 = destination address
            0x49, 0x89, 0xd3, // r11 = output length
            0x58, // rax = table offset
            0xb9, 0x00, 0x20, 0, 0, // rcx = table size
        ]);
        self.range(c); // rsi = table address
        let done = c.label();
        let source_disjoint = c.label();
        let table_disjoint = c.label();
        c.emit(&[0x4d, 0x85, 0xc9]); // test input length
        c.branch(Cond::Equal, done);
        c.emit(&[0x4a, 0x8d, 0x04, 0x0f, 0x49, 0x39, 0xc2]); // dst >= src + n
        c.branch(Cond::AboveEqual, source_disjoint);
        c.emit(&[0x4b, 0x8d, 0x04, 0x1a, 0x48, 0x39, 0xc7]); // src >= dst + out
        c.branch(Cond::AboveEqual, source_disjoint);
        c.jump(self.bad_buffer);
        c.bind(source_disjoint);
        c.emit(&[0x48, 0x8d, 0x86, 0x00, 0x20, 0, 0, 0x49, 0x39, 0xc2]);
        c.branch(Cond::AboveEqual, table_disjoint); // dst >= table + 8192
        c.emit(&[0x4b, 0x8d, 0x04, 0x1a, 0x48, 0x39, 0xc6]); // table >= dst + out
        c.branch(Cond::AboveEqual, table_disjoint);
        c.jump(self.bad_buffer);
        c.bind(table_disjoint);
        let next = c.label();
        c.bind(next);
        c.emit(&[
            0x0f, 0xb6, 0x07, 0xc1, 0xe0, 0x10, // first byte << 16
            0x0f, 0xb6, 0x4f, 0x01, 0xc1, 0xe1, 0x08, 0x09, 0xc8, 0x0f, 0xb6, 0x4f, 0x02, 0x09,
            0xc8, // assemble 24 bits
            0x89, 0xc1, 0xc1, 0xe8, 0x0c, 0x81, 0xe1, 0xff, 0x0f, 0, 0, 0x0f, 0xb7, 0x04, 0x46,
            0x0f, 0xb7, 0x0c, 0x4e, // lookup pairs
            0x66, 0x41, 0x89, 0x02, 0x66, 0x41, 0x89, 0x4a, 0x02, 0x48, 0x83, 0xc7, 0x03, 0x49,
            0x83, 0xc2, 0x04, 0x49, 0x83, 0xe9, 0x03,
        ]);
        c.branch(Cond::NotEqual, next);
        c.bind(done);
        c.emit(&[0x31, 0xc0]); // Unit
    }

    // Decode ordinary quartets until an invalid pair or padding appears.
    // Return the number of input bytes consumed; the caller handles that tail.
    fn emit_base64_unpairs(&self, c: &mut Code) {
        c.emit(&[
            0x49, 0x8b, 0x00, 0x4d, 0x8b, 0x50, 0xf8, // source and destination offsets
            0x49, 0x8b, 0x48, 0xf0, 0x4d, 0x8b, 0x58, 0xe8, // length and table
            0x49, 0x89, 0xc9, 0x41, 0x53, // save length and table offset
        ]);
        self.base(c);
        self.range(c);
        c.emit(&[0x48, 0x89, 0xf7]); // rdi = source address
        c.emit(&[0x49, 0xf7, 0xc1, 0x03, 0, 0, 0]); // test length % 4
        c.branch(Cond::NotEqual, self.bad_base64);
        c.emit(&[
            0x4c, 0x89, 0xc8, 0x48, 0xc1, 0xe8, 0x02, 0x48, 0x8d, 0x0c, 0x40, 0x4c, 0x89,
            0xd0, // rcx = maximum output length; rax = destination
        ]);
        self.range(c);
        c.emit(&[
            0x49, 0x89, 0xf2, 0x49, 0x89, 0xd3, // destination address and length
            0x58, 0xb9, 0, 0, 0x02, 0, // table offset; 131072-byte table
        ]);
        self.range(c); // rsi = table address
        let done = c.label();
        let source_disjoint = c.label();
        let table_disjoint = c.label();
        c.emit(&[0x4d, 0x89, 0xc8, 0x4d, 0x85, 0xc9]); // r8 = original length
        c.branch(Cond::Equal, done);
        c.emit(&[0x4a, 0x8d, 0x04, 0x0f, 0x49, 0x39, 0xc2]);
        c.branch(Cond::AboveEqual, source_disjoint);
        c.emit(&[0x4b, 0x8d, 0x04, 0x1a, 0x48, 0x39, 0xc7]);
        c.branch(Cond::AboveEqual, source_disjoint);
        c.jump(self.bad_buffer);
        c.bind(source_disjoint);
        c.emit(&[0x48, 0x8d, 0x86, 0, 0, 0x02, 0, 0x49, 0x39, 0xc2]);
        c.branch(Cond::AboveEqual, table_disjoint);
        c.emit(&[0x4b, 0x8d, 0x04, 0x1a, 0x48, 0x39, 0xc6]);
        c.branch(Cond::AboveEqual, table_disjoint);
        c.jump(self.bad_buffer);
        c.bind(table_disjoint);
        let next = c.label();
        c.bind(next);
        c.emit(&[
            0x0f, 0xb7, 0x07, 0x0f, 0xb7, 0x4f, 0x02, // read two byte pairs
            0x0f, 0xb7, 0x04, 0x46, 0x0f, 0xb7, 0x0c, 0x4e, // lookup values
            0x3d, 0xff, 0x0f, 0, 0, // first must be a 12-bit pair
        ]);
        c.branch(Cond::Above, done);
        c.emit(&[0x81, 0xf9, 0xff, 0x0f, 0, 0]);
        c.branch(Cond::Above, done);
        c.emit(&[
            0x89, 0xc2, 0xc1, 0xe8, 0x04, 0x41, 0x88, 0x02, // output byte 1
            0x83, 0xe2, 0x0f, 0xc1, 0xe2, 0x04, 0x89, 0xc8, 0xc1, 0xe8, 0x08, 0x09, 0xc2, 0x41,
            0x88, 0x52, 0x01, 0x41, 0x88, 0x4a, 0x02, 0x48, 0x83, 0xc7, 0x04, 0x49, 0x83, 0xc2,
            0x03, 0x49, 0x83, 0xe9, 0x04,
        ]);
        c.branch(Cond::NotEqual, next);
        c.bind(done);
        c.emit(&[0x4c, 0x89, 0xc0, 0x4c, 0x29, 0xc8]); // consumed = original - remaining
    }

    fn emit_move(&self, c: &mut Code) {
        c.emit(&[
            0x4d, 0x8b, 0x08, 0x4d, 0x8b, 0x50, 0xf8, 0x49, 0x8b, 0x48, 0xf0,
        ]);
        // r9 = destination; r10 = source; rcx = length.
        self.base(c);
        c.emit(&[0x4c, 0x89, 0xc8]); // mov rax,r9
        self.range(c);
        c.emit(&[0x48, 0x89, 0xf7, 0x4c, 0x89, 0xd0]); // mov rdi,rsi; mov rax,r10
        self.range(c);
        let forward = c.label();
        let done = c.label();
        c.emit(&[0x48, 0x39, 0xfe]); // cmp rsi,rdi
        c.branch(Cond::AboveEqual, forward); // src >= dst, including same range
        c.emit(&[0x48, 0x8d, 0x14, 0x0e, 0x48, 0x39, 0xd7]); // rdx=src+len; cmp rdi,rdx
        c.branch(Cond::AboveEqual, forward); // dst >= src + len, no overlap
                                             // Only this branch overlaps towards higher addresses, implying len>0.
        c.emit(&[0x48, 0x8d, 0x74, 0x0e, 0xff, 0x48, 0x8d, 0x7c, 0x0f, 0xff]);
        c.emit(&[0xfd, 0xf3, 0xa4, 0xfc]); // std; rep movsb; cld
        c.jump(done);
        c.bind(forward);
        c.emit(&[0xf3, 0xa4]); // rep movsb (DF clear)
        c.bind(done);
        c.emit(&[0x31, 0xc0]); // Unit
    }

    fn emit_arg_load(&self, c: &mut Code) {
        c.emit(&[
            0x4d, 0x8b, 0x08, 0x49, 0x8b, 0x40, 0xf8, 0x49, 0x8b, 0x48, 0xf0,
        ]);
        // r9 = index; rax = offset; rcx = limit (three-argument calling convention).
        self.base(c);
        self.range(c);
        c.emit(&[0x48, 0x89, 0xf7, 0x4c, 0x89, 0xc8]); // mov rdi,rsi; mov rax,r9
        self.arg_ptr(c);
        c.emit(&[0x31, 0xc0]);
        let copy = c.label();
        let done = c.label();
        c.bind(copy);
        // Kernel argument bytes are valid through the terminating NUL.
        c.emit(&[0x8a, 0x14, 0x06, 0x84, 0xd2]); // mov dl,[rsi+rax]; test dl,dl
        c.branch(Cond::Equal, done);
        c.emit(&[0x48, 0x39, 0xc8]); // cmp rax,rcx
        c.branch(Cond::AboveEqual, self.long_arg);
        c.emit(&[0x88, 0x14, 0x07, 0x48, 0xff, 0xc0]); // [rdi+rax]=dl; inc rax
        c.jump(copy);
        c.bind(done);
    }

    fn emit_open(&self, c: &mut Code) {
        self.base(c);
        self.arg_ptr(c);
        let retry = c.label();
        let done = c.label();
        c.emit(&[0xbf, 156, 255, 255, 255]); // edi=AT_FDCWD
        c.emit(&[0xba, 0, 1, 8, 0, 0x45, 0x31, 0xd2]); // edx=O_RDONLY|O_CLOEXEC|O_NOCTTY; mode=0
        c.bind(retry);
        c.emit(&[0xb8, 1, 1, 0, 0, 0x0f, 0x05]); // SYS_openat
        c.emit(&[0x48, 0x83, 0xf8, 0xfc]);
        c.branch(Cond::Equal, retry);
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Negative, self.open_error);
        c.emit(&[0x41, 0x8b, 0x78, INPUT_FD]); // load previous encoded fd
        c.emit(&[0xff, 0xc0, 0x41, 0x89, 0x40, INPUT_FD]); // store new fd + 1
        c.emit(&[0x85, 0xff]);
        c.branch(Cond::Equal, done);
        c.emit(&[0xff, 0xcf, 0xb8, 3, 0, 0, 0, 0x0f, 0x05]); // SYS_close(previous fd)
        c.bind(done);
        c.emit(&[0x31, 0xc0]); // Unit
    }

    fn emit_windows_read(&self, c: &mut Code, rt: &Runtime) {
        self.base(c);
        self.range(c);
        let empty = c.label();
        let success = c.label();
        let eof = c.label();
        let done = c.label();
        c.emit(&[0x48, 0x85, 0xd2]); // test rdx,rdx; zero length is valid at bank end
        c.branch(Cond::Equal, empty);

        // The private call arrived with RSP 8 mod 16. Win64 homes 0..32,
        // fifth arg at 32, bytes-read DWORD at 40, pointer at 48, count at 56.
        c.emit(&[0x48, 0x83, 0xec, 72]);
        c.emit(&[0x48, 0x89, 0x74, 0x24, 48, 0x48, 0x89, 0x54, 0x24, 56]);
        let chosen = c.label();
        if self.uses(StreamOp::OpenArg) {
            c.emit(&[0x49, 0x8b, 0x40, INPUT_FD, 0x48, 0x85, 0xc0]); // rax = opened file
            c.branch(Cond::NotEqual, chosen);
        }
        c.emit(&[0xb9, 0xf6, 0xff, 0xff, 0xff]); // ecx = STD_INPUT_HANDLE (-10)
        c.call_import(rt.imports[1]); // GetStdHandle
        c.bind(chosen);
        c.emit(&[0x48, 0x85, 0xc0]); // NULL: no inherited handle
        c.branch(Cond::Equal, self.read_error);
        c.emit(&[0x48, 0x83, 0xf8, 0xff]); // INVALID_HANDLE_VALUE
        c.branch(Cond::Equal, self.read_error);
        c.emit(&[0x48, 0x89, 0xc1, 0x48, 0x8b, 0x54, 0x24, 48]); // rcx=handle, rdx=buffer
        c.emit(&[0x44, 0x8b, 0x44, 0x24, 56, 0x4c, 0x8d, 0x4c, 0x24, 40]); // r8d=len, r9=&n
        c.emit(&[0xc7, 0x44, 0x24, 40, 0, 0, 0, 0]); // bytes-read DWORD initially zero
        c.emit(&[0x48, 0xc7, 0x44, 0x24, 32, 0, 0, 0, 0]); // OVERLAPPED = null
        c.call_import(rt.imports[super::WIN_READ]); // ReadFile
        c.emit(&[0x85, 0xc0]); // Win32 BOOL
        c.branch(Cond::NotEqual, success);
        c.call_import(rt.imports[super::WIN_LAST_ERROR]);
        c.emit(&[0x83, 0xf8, 109]); // ERROR_BROKEN_PIPE
        c.branch(Cond::Equal, eof);
        c.emit(&[0x83, 0xf8, 38]); // ERROR_HANDLE_EOF
        c.branch(Cond::NotEqual, self.read_error);
        c.bind(eof);
        c.emit(&[0x31, 0xc0]); // return EOF (0), same as successful zero-byte read
        c.jump(done);
        c.bind(success);
        c.emit(&[0x8b, 0x44, 0x24, 40, 0x3b, 0x44, 0x24, 56]); // u32 actual <= requested
        c.branch(Cond::Above, self.read_error);
        c.bind(done);
        c.emit(&[0x48, 0x83, 0xc4, 72]);
        let returned = c.label();
        c.jump(returned);
        c.bind(empty);
        c.emit(&[0x31, 0xc0]);
        c.bind(returned);
    }

    fn emit_read(&self, c: &mut Code) {
        self.base(c);
        self.range(c);
        let retry = c.label();
        c.emit(&[0x41, 0x8b, 0x78, INPUT_FD, 0x85, 0xff]); // mov edi,[r8+INPUT_FD]; test edi,edi
        c.branch(Cond::Equal, retry);
        c.emit(&[0xff, 0xcf]); // dec edi: decode an owned file descriptor
        c.bind(retry);
        c.emit(&[0x31, 0xc0, 0x0f, 0x05]); // SYS_read
        c.emit(&[0x48, 0x83, 0xf8, 0xfc]);
        c.branch(Cond::Equal, retry);
        c.emit(&[0x48, 0x85, 0xc0]);
        c.branch(Cond::Negative, self.read_error);
    }
}
