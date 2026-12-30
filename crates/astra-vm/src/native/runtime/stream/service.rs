//! Dedicated inherited pipe protocol for native service programs. This code
//! emits machine instructions, not a source or bytecode interpreter. The
//! checked source's byte bank remains private to the child; bounded live ranges
//! cross the pipe, never addresses. Runtime output is a separate frame type.
use super::{Code, Cond, Runtime, Stream, StreamOp, BANK};
use crate::native::runtime::{WIN_PEEK_PIPE, WIN_READ, WIN_SLEEP};
use crate::{hosted_native_services as protocol, native::Target};

fn imm64(c: &mut Code, value: [u8; 8]) {
    c.emit(&[0x48, 0xb8]); // mov rax,imm64
    c.emit(&value);
}
fn write_stack(c: &mut Code, rt: &Runtime, len: u8) {
    c.emit(&[0xbf, 1, 0, 0, 0, 0x48, 0x89, 0xe6, 0xba, len, 0, 0, 0]);
    c.call(rt.raw_write);
}
fn data_ptr(stream: &Stream, c: &mut Code) {
    c.emit(&[0x48, 0x8d, 0x35]); // lea rsi,[rip+data]
    c.relative(stream.data);
}

// Fast path: scalar calls on Linux, every call on Windows. The mailbox state machine is documented in
// hosted_native_services/mailbox.rs. Aligned loads and stores have acquire
// and release ordering on x86-64. The locked transitions arbitrate timeouts.
fn mailbox_ptr(stream: &Stream, c: &mut Code, missing: super::Label) {
    data_ptr(stream, c);
    c.emit(&[0x4c, 0x8b, 0x96]); // mov r10,[rsi+mailbox]
    c.emit(&(stream.service_length_offset() - 8).to_le_bytes());
    c.emit(&[0x4d, 0x85, 0xd2]);
    c.branch(Cond::Equal, missing);
}
// Answers the size, place and liveness of a buffer from the table the host keeps in the
// mailbox. Anything missing or out of range goes to the host, which reports the error.
fn buffer_lookup(c: &mut Code) {
    let miss = c.label();
    let length = c.label();
    let live = c.label();
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 8]); // rax = op
    c.emit(&[0x48, 0x2d]); // sub rax,751
    c.emit(&751u32.to_le_bytes());
    c.emit(&[0x48, 0x83, 0xf8, 4]); // 751..=755
    c.branch(Cond::Above, miss);
    c.emit(&[0x49, 0x89, 0xc3]); // r11 = op - 751
    imm64(c, protocol::TABLE_MARK);
    c.emit(&[0x49, 0x39, 0x42, protocol::TABLE_MARK_AT as u8]); // cmp [r10+mark],rax
    c.branch(Cond::NotEqual, miss);
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 16, 0x48, 0x85, 0xc0]); // rax = handle
    c.branch(Cond::LessEqual, miss);
    c.emit(&[0x89, 0xc1, 0x81, 0xe1]); // ecx = handle & mask
    c.emit(&(protocol::TABLE_SLOTS - 1).to_le_bytes());
    c.emit(&[0xc1, 0xe1, 4]); // shl ecx,4
    c.emit(&[0x49, 0x8d, 0x8c, 0x0a]); // lea rcx,[r10+rcx+table]
    c.emit(&protocol::TABLE_AT.to_le_bytes());
    c.emit(&[0x48, 0x3b, 0x01]); // cmp rax,[rcx]
    c.branch(Cond::NotEqual, miss);
    c.emit(&[0x4d, 0x85, 0xdb]);
    c.branch(Cond::Equal, length);
    c.emit(&[0x49, 0x83, 0xfb, 4]);
    c.branch(Cond::Equal, live);
    c.emit(&[0x49, 0x83, 0xfb, 1]);
    c.branch(Cond::NotEqual, miss);
    c.emit(&[0x8b, 0x51, 12]); // edx = length
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 24]); // rax = offset
    c.emit(&[0x48, 0x39, 0xd0]); // cmp rax,rdx
    c.branch(Cond::Above, miss);
    c.emit(&[0x48, 0x29, 0xc2]); // rdx -= offset
    c.emit(&[0x48, 0x39, 0x54, 0x24, 32]); // cmp [rsp+32],rdx
    c.branch(Cond::Above, miss);
    c.emit(&[0x8b, 0x51, 8, 0x48, 0x01, 0xd0]); // rax += start
    c.emit(&[0x48, 0x83, 0xc4, 56, 0xc3]);
    c.bind(length);
    c.emit(&[0x8b, 0x41, 12, 0x48, 0x83, 0xc4, 56, 0xc3]);
    c.bind(live);
    c.emit(&[0xb8, 1, 0, 0, 0, 0x48, 0x83, 0xc4, 56, 0xc3]);
    c.bind(miss);
}

fn try_submit(
    stream: &Stream,
    c: &mut Code,
    target: Target,
    pipe: super::Label,
    read: super::Label,
    validate: super::Label,
) {
    mailbox_ptr(stream, c, pipe);
    buffer_lookup(c);
    // The last buffered response has immutable metadata. Only a live,
    // matching handle and zero trailing arguments can use this shortcut.
    // Streams, stale handles, and other requests always use the host.
    let normal = c.label();
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 16, 0x48, 0x85, 0xc0]); // rax = first argument
    c.branch(Cond::LessEqual, normal);
    c.emit(&[0x49, 0x3b, 0x42, 56]); // compare with published handle
    c.branch(Cond::NotEqual, normal);
    c.emit(&[
        0x48, 0x8b, 0x44, 0x24, 24, 0x48, 0x0b, 0x44, 0x24, 32, 0x48, 0x0b, 0x44, 0x24, 40,
    ]);
    c.branch(Cond::NotEqual, normal);
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 8]);
    for (op, offset) in [(656u32, 64), (662, 72), (681, 80), (663, 88)] {
        let next = c.label();
        c.emit(&[0x48, 0x3d]);
        c.emit(&op.to_le_bytes());
        c.branch(Cond::NotEqual, next);
        c.emit(&[0x49, 0x8b, 0x42, offset, 0x48, 0x83, 0xc4, 56, 0xc3]);
        c.bind(next);
    }
    // Acknowledge the close only if the broker still owns an active
    // offer for this exact id. Otherwise issue the ordinary RPC.
    c.emit(&[0x48, 0x3d]);
    c.emit(&659u32.to_le_bytes());
    c.branch(Cond::NotEqual, normal);
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 16, 0x31, 0xd2]); // rax=id, edx=0
    c.emit(&[0xf0, 0x49, 0x0f, 0xb1, 0x52, 96]); // lock cmpxchg [r10+96],rdx
    c.branch(Cond::NotEqual, normal);
    c.emit(&[0x49, 0x89, 0x52, 56, 0x31, 0xc0, 0x48, 0x83, 0xc4, 56, 0xc3]); // invalidate and return 0
    c.bind(normal);
    c.emit(&[0x49, 0x83, 0x3a, 1]); // armed?
    c.branch(Cond::NotEqual, pipe);
    for i in 0..5u8 {
        c.emit(&[
            0x48,
            0x8b,
            0x44,
            0x24,
            8 + i * 8,
            0x49,
            0x89,
            0x42,
            16 + i * 8,
        ]);
    }
    // A previous pipe reply means the service outlasted the spin window.
    // Park early on the next call. Probe periodically so a transient stall
    // does not permanently force short calls through the pipe. Offset 104
    // is private guest scratch in the Linux 4096-byte mailbox page.
    if target == Target::LinuxX64 {
        // A dense PAUSE loop can cause the hypervisor to deschedule a
        // vCPU even when the reply is ready. Bound both the number of
        // polls and the number of PAUSE instructions in a wait.
        // A buffered HTTP response often just misses the ordinary window.
        // Let send / send_checked wait longer, keeping the short path for
        // consecutive slow replies and the original budget for other RPCs.
        let http = c.label();
        let ordinary = c.label();
        let ready = c.label();
        for op in [655u32, 679] {
            c.emit(&[0x48, 0x81, 0x7c, 0x24, 8]); // cmp qword [rsp+8], op
            c.emit(&op.to_le_bytes());
            c.branch(Cond::Equal, http);
        }
        c.jump(ordinary);
        for (entry, polls, mask) in [(http, 393216u32, 7u8), (ordinary, 131072, 63)] {
            c.bind(entry);
            c.emit(&[0xb9]); // mov ecx, polls
            c.emit(&polls.to_le_bytes());
            c.emit(&[0x49, 0x83, 0x7a, 8, 2]); // previous reply via pipe?
            c.branch(Cond::NotEqual, ready);
            c.emit(&[0x41, 0xfe, 0x42, 104]); // inc byte [r10+104]
            c.emit(&[0x41, 0xf6, 0x42, 104, mask]);
            c.branch(Cond::Equal, ready);
            c.emit(&[0xb9, 0, 4, 0, 0]); // park after 1024 polls
            c.jump(ready);
        }
        c.bind(ready);
    } else {
        c.emit(&[0xb9, 0, 32, 0, 0]); // ecx = 8192
    }
    c.emit(&[0x49, 0xc7, 0x42, 8, 0, 0, 0, 0]); // response pending
    c.emit(&[
        0xb8, 1, 0, 0, 0, 0xba, 2, 0, 0, 0, 0xf0, 0x49, 0x0f, 0xb1, 0x12,
    ]); // lock cmpxchg [r10],rdx
    c.branch(Cond::NotEqual, pipe);
    let wait = c.label();
    let done = c.label();
    c.bind(wait);
    c.emit(&[0x49, 0x83, 0x7a, 8, 1]);
    c.branch(Cond::Equal, done);
    if target == Target::LinuxX64 {
        let step = c.label();
        c.emit(&[0xf6, 0xc1, 127]); // test cl,127
        c.branch(Cond::NotEqual, step);
        c.emit(&[0xf3, 0x90]); // pause once per 128 polls
        c.bind(step);
    } else {
        c.emit(&[0xf3, 0x90]);
    }
    c.emit(&[0xff, 0xc9]);
    c.branch(Cond::NotEqual, wait);
    c.emit(&[0x31, 0xc0, 0xf0, 0x49, 0x0f, 0xb1, 0x52, 8]); // response 0 -> 2
    c.branch(Cond::Equal, read);
    c.bind(done);
    for i in 0..5u8 {
        c.emit(&[0x49, 0x8b, 0x42, 16 + i * 8, 0x48, 0x89, 0x44, 0x24, i * 8]);
    }
    c.jump(validate);
}

pub(super) fn invoke(stream: &Stream, c: &mut Code, rt: &Runtime) {
    // R8 points to the descending checked five-word argument pack. Copy it
    // into the wire's contiguous, little-endian fixed header. RSP aligns at
    // calls after the 56-byte private scratch (48-byte header + padding).
    c.emit(&[0x48, 0x83, 0xec, 56]);
    imm64(c, protocol::CALL);
    c.emit(&[0x48, 0x89, 0x04, 0x24]);
    for i in 0..5u8 {
        c.emit(&[0x49, 0x8b, 0x40, 0u8.wrapping_sub(i * 8)]); // rax=[r8-i*8]
        c.emit(&[0x48, 0x89, 0x44, 0x24, (i + 1) * 8]);
    }
    let validate = c.label();
    let read_reply = c.label();
    // A bank shared with the launcher has no bytes to send.
    let pipe = c.label();
    if rt.target == Target::LinuxX64 {
        data_ptr(stream, c);
        c.emit(&[0x48, 0x83, 0xbe]); // cmp qword [rsi+length],0
        c.emit(&stream.service_length_offset().to_le_bytes());
        c.emit(&[0]);
        c.branch(Cond::NotEqual, pipe);
    }
    try_submit(stream, c, rt.target, pipe, read_reply, validate);
    c.bind(pipe);
    // Scalar-only operations (see native_services::scalar_only) send no bank.
    let sent = c.label();
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 8]); // rax = op
    let mut previous = 0;
    for &(lo, hi) in crate::native_services::SCALAR_RANGES {
        // Unsigned (op - lo) < (hi - lo). Keep the running difference
        // in rax; the frame on the stack retains the original opcode.
        c.emit(&[0x48, 0x2d]);
        c.emit(&(lo - previous).to_le_bytes());
        c.emit(&[0x48, 0x3d]);
        c.emit(&(hi - lo).to_le_bytes());
        c.branch(Cond::Below, sent);
        previous = lo;
    }
    write_stack(c, rt, 48);
    data_ptr(stream, c);
    c.emit(&[0x48, 0x8b, 0x96]); // mov rdx,[rsi+length]
    c.emit(&stream.service_length_offset().to_le_bytes());
    c.emit(&[0x48, 0x83, 0xc6, BANK]); // add rsi,BANK
    c.emit(&[0xbf, 1, 0, 0, 0]);
    c.call(rt.raw_write);
    c.jump(read_reply);
    c.bind(sent);
    if rt.target == Target::LinuxX64 {
        let pipe = c.label();
        data_ptr(stream, c);
        c.emit(&[0x48, 0x83, 0xbe]); // cmp qword [rsi+length],0
        c.emit(&stream.service_length_offset().to_le_bytes());
        c.emit(&[0]);
        c.branch(Cond::Equal, pipe);
        try_submit(stream, c, rt.target, pipe, read_reply, validate);
        c.bind(pipe);
    }
    write_stack(c, rt, 48);
    c.bind(read_reply);
    // Response: 40-byte header (magic, value, bank offset, bytes following,
    // bytes to send next time) and then those bytes.
    c.emit(&[0x48, 0x89, 0xe6, 0xba, 40, 0, 0, 0]);
    c.call(stream.service_read_exact);
    c.bind(validate);
    imm64(c, protocol::RESPONSE);
    c.emit(&[0x48, 0x39, 0x04, 0x24]);
    c.branch(Cond::NotEqual, stream.service_error);
    // Validate all three reply lengths before forming a pointer or installing
    // the next extent. Even a malformed private pipe reply must fail closed.
    // A bank shared with the launcher never crosses the pipe: its extent is 0 from the
    // greeting on, and only then may a reply ask for 0.
    let shared = c.label();
    let extent_ok = c.label();
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 32]); // rax=next
    data_ptr(stream, c);
    c.emit(&[0x48, 0x8b, 0x8e]); // mov rcx,[rsi+length]
    c.emit(&stream.service_length_offset().to_le_bytes());
    c.emit(&[0x48, 0x85, 0xc9]); // test rcx,rcx
    c.branch(Cond::Equal, shared);
    c.emit(&[0x48, 0x3d]); // cmp rax,floor
    c.emit(&(crate::native_services::BANK_FLOOR as u32).to_le_bytes());
    c.branch(Cond::Below, stream.service_error);
    c.jump(extent_ok);
    c.bind(shared);
    c.emit(&[0x48, 0x85, 0xc0]); // test rax,rax
    c.branch(Cond::NotEqual, stream.service_error);
    c.bind(extent_ok);
    c.emit(&[0x48, 0x3d]);
    c.emit(&StreamOp::CAPACITY.to_le_bytes());
    c.branch(Cond::Above, stream.service_error);
    c.emit(&[0x48, 0x8b, 0x4c, 0x24, 16, 0xba]); // rcx=offset; edx=capacity
    c.emit(&StreamOp::CAPACITY.to_le_bytes());
    c.emit(&[0x48, 0x39, 0xd1]); // cmp rcx,rdx
    c.branch(Cond::Above, stream.service_error);
    c.emit(&[0x48, 0x29, 0xca, 0x48, 0x39, 0x54, 0x24, 24]); // capacity-offset, cmp following
    c.branch(Cond::Above, stream.service_error);
    data_ptr(stream, c);
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 32, 0x48, 0x89, 0x86]); // rax=next; [rsi+length]=rax
    c.emit(&stream.service_length_offset().to_le_bytes());
    c.emit(&[0x48, 0x83, 0xc6, BANK, 0x48, 0x03, 0x74, 0x24, 16]); // rsi=bank+offset
    let done = c.label();
    c.emit(&[0x48, 0x8b, 0x54, 0x24, 24, 0x48, 0x85, 0xd2]); // rdx=following; test
    c.branch(Cond::Equal, done);
    c.call(stream.service_read_exact);
    c.bind(done);
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 8, 0x48, 0x83, 0xc4, 56, 0xc3]);
}

pub(super) fn emit_helpers(stream: &Stream, c: &mut Code, rt: &Runtime) {
    c.bind(stream.service_stdout);
    // Only stdout (fd 1) reaches this entry. Keep the actual output source
    // and length outside the byte bank, then write header plus original bytes.
    c.emit(&[
        0x48, 0x83, 0xec, 40, 0x48, 0x89, 0x74, 0x24, 16, 0x48, 0x89, 0x54, 0x24, 8,
    ]);
    // Preserve the order of stdout relative to later requests.
    let plain = c.label();
    mailbox_ptr(stream, c, plain);
    c.emit(&[0x31, 0xc0, 0x49, 0x87, 0x02]); // xchg [r10],rax
    c.bind(plain);
    imm64(c, protocol::OUTPUT);
    c.emit(&[0x48, 0x89, 0x04, 0x24]);
    write_stack(c, rt, 16);
    c.emit(&[
        0x48, 0x8b, 0x74, 0x24, 16, 0x48, 0x8b, 0x54, 0x24, 8, 0xbf, 1, 0, 0, 0,
    ]);
    c.call(rt.raw_write);
    c.emit(&[0x48, 0x83, 0xc4, 40, 0xc3]);

    c.bind(stream.service_init);
    c.emit(&[0x48, 0x8d, 0x05]); // lea rax,[rip+data]
    c.relative(stream.data);
    c.emit(&[0x48, 0xc7, 0x80]); // mov qword [rax+length],floor
    c.emit(&stream.service_length_offset().to_le_bytes());
    c.emit(&(crate::native_services::BANK_FLOOR as u32).to_le_bytes());
    match rt.target {
        Target::LinuxX64 => linux_hello(stream, c, rt),
        Target::WindowsX64 => windows_hello(stream, c, rt),
    }
    c.bind(stream.service_read_exact);
    match rt.target {
        Target::LinuxX64 => linux_read_exact(stream, c),
        Target::WindowsX64 => windows_read_exact(stream, c, rt),
    }
    c.bind(stream.service_error);
    c.emit(&[0x48, 0x83, 0xe4, 0xf0]);
    c.string(
        "astra: native service protocol unavailable; run the source with astra native-services\n",
    );
    c.emit(&[0xbf, 2, 0, 0, 0]);
    rt.string(c);
    rt.exit(c, 2);
}

fn linux_hello(stream: &Stream, c: &mut Code, rt: &Runtime) {
    // Poll stdin once (5s maximum) before reading the fixed 8-byte hello.
    // The launcher writes the whole hello at once. A terminal, EOF, partial
    // or incorrect hello cannot leak an RPC frame onto ordinary stdout.
    c.emit(&[0x48, 0x83, 0xec, 24]);
    c.emit(&[0x48, 0xc7, 0x04, 0x24, 0, 0, 0, 0]); // pollfd.fd = 0
    c.emit(&[0x66, 0xc7, 0x44, 0x24, 4, 1, 0]); // POLLIN
    c.emit(&[
        0x48, 0x89, 0xe7, 0xbe, 1, 0, 0, 0, 0xba, 0x88, 0x13, 0, 0, 0xb8, 7, 0, 0, 0, 0x0f, 0x05,
    ]);
    c.emit(&[0x48, 0x85, 0xc0]);
    c.branch(Cond::LessEqual, stream.service_error);
    c.emit(&[
        0x31, 0xff, 0x48, 0x8d, 0x74, 0x24, 8, 0xba, 8, 0, 0, 0, 0x31, 0xc0, 0x0f, 0x05,
    ]);
    c.emit(&[0x48, 0x83, 0xf8, 8]);
    c.branch(Cond::NotEqual, stream.service_error);
    let standard = c.label();
    let acknowledge = c.label();
    c.emit(&[0x81, 0x7c, 0x24, 8, b'M', b'K', b'M', b'1']);
    c.branch(Cond::NotEqual, standard);
    // A long enough file also carries the bank, which replaces the guest's own pages.
    let short = c.label();
    c.emit(&[
        0x8b, 0x7c, 0x24, 12, 0x31, 0xf6, 0xba, 2, 0, 0, 0, 0xb8, 8, 0, 0, 0, 0x0f, 0x05,
    ]); // lseek(fd,0,SEEK_END)
    c.emit(&[0x48, 0x3d]);
    c.emit(&(protocol::LINUX_MAIL_LEN + protocol::LINUX_BANK_LEN).to_le_bytes());
    c.branch(Cond::NotEqual, short);
    c.emit(&[0x44, 0x8b, 0x44, 0x24, 12, 0x31, 0xff, 0xbe]); // r8d=fd, edi=0, esi=len
    c.emit(&protocol::LINUX_MAIL_LEN.to_le_bytes());
    c.emit(&[
        0xba, 3, 0, 0, 0, 0x41, 0xba, 1, 0, 0, 0, 0x45, 0x31, 0xc9, 0xb8, 9, 0, 0, 0, 0x0f, 0x05,
    ]);
    c.emit(&[0x48, 0x85, 0xc0]);
    c.branch(Cond::LessEqual, short);
    c.emit(&[0x48, 0x89, 0x44, 0x24, 16]); // keep the mailbox
    data_ptr(stream, c);
    c.emit(&[0x48, 0x8b, 0x06, 0x48, 0x89, 0x04, 0x24]); // keep the initial stack pointer
    c.emit(&[0x48, 0x89, 0xf7, 0xbe]); // rdi=data, esi=len
    c.emit(&protocol::LINUX_BANK_LEN.to_le_bytes());
    c.emit(&[0xba, 3, 0, 0, 0, 0x41, 0xba, 0x11, 0, 0, 0, 0x41, 0xb9]); // MAP_SHARED|MAP_FIXED
    c.emit(&protocol::LINUX_MAIL_LEN.to_le_bytes());
    c.emit(&[0xb8, 9, 0, 0, 0, 0x0f, 0x05]);
    c.emit(&[0x48, 0x39, 0xf8]); // cmp rax,rdi
    c.branch(Cond::NotEqual, stream.service_error);
    c.emit(&[0x48, 0x8b, 0x04, 0x24, 0x48, 0x89, 0x07]); // restore the stack pointer
    c.emit(&[0x48, 0x8b, 0x44, 0x24, 16, 0x48, 0x89, 0x87]); // [rdi+mailbox]=rax
    c.emit(&(stream.service_length_offset() - 8).to_le_bytes());
    c.emit(&[0x48, 0xc7, 0x87]); // mov qword [rdi+length],0
    c.emit(&stream.service_length_offset().to_le_bytes());
    c.emit(&[0, 0, 0, 0]);
    c.emit(&[0x48, 0x89, 0xc2]); // rdx = mailbox
    imm64(c, protocol::TABLE_MARK);
    c.emit(&[0x48, 0x89, 0x42, protocol::TABLE_MARK_AT as u8]);
    c.emit(&[0x44, 0x89, 0xc7, 0xb8, 3, 0, 0, 0, 0x0f, 0x05]); // close(fd)
    imm64(c, protocol::ACK_MAIL);
    c.jump(acknowledge);
    c.bind(short);
    // mmap(NULL,4096,PROT_READ|PROT_WRITE,MAP_SHARED,fd,0).
    c.emit(&[
        0x44, 0x8b, 0x44, 0x24, 12, 0x31, 0xff, 0xbe, 0, 16, 0, 0, 0xba, 3, 0, 0, 0, 0x41, 0xba, 1,
        0, 0, 0, 0x45, 0x31, 0xc9, 0xb8, 9, 0, 0, 0, 0x0f, 0x05,
    ]);
    c.emit(&[0x48, 0x85, 0xc0]);
    let mapped = c.label();
    c.branch(Cond::Greater, mapped);
    imm64(c, protocol::ACK);
    c.jump(acknowledge);
    c.bind(mapped);
    data_ptr(stream, c);
    c.emit(&[0x48, 0x89, 0x86]);
    c.emit(&(stream.service_length_offset() - 8).to_le_bytes());
    c.emit(&[0x44, 0x89, 0xc7, 0xb8, 3, 0, 0, 0, 0x0f, 0x05]); // close(fd)
    imm64(c, protocol::ACK_MAIL);
    c.jump(acknowledge);
    c.bind(standard);
    imm64(c, protocol::HELLO);
    c.emit(&[0x48, 0x39, 0x44, 0x24, 8]);
    c.branch(Cond::NotEqual, stream.service_error);
    imm64(c, protocol::ACK);
    c.bind(acknowledge);
    c.emit(&[0x48, 0x89, 0x04, 0x24]);
    write_stack(c, rt, 8);
    c.emit(&[0x48, 0x83, 0xc4, 24, 0xc3]);
}

fn windows_hello(stream: &Stream, c: &mut Code, rt: &Runtime) {
    // PeekNamedPipe refuses a non-pipe stdin. Wait at most 5s for the full
    // hello; no ReadFile is attempted on an interactive console.
    c.emit(&[0x48, 0x83, 0xec, 88, 0xb9, 0xf6, 0xff, 0xff, 0xff]);
    c.call_import(rt.imports[1]); // GetStdHandle(STD_INPUT_HANDLE)
    c.emit(&[
        0x48, 0x89, 0x44, 0x24, 48, 0xc7, 0x44, 0x24, 64, 100, 0, 0, 0,
    ]);
    let retry = c.label();
    let ready = c.label();
    c.bind(retry);
    c.emit(&[
        0x48, 0x8b, 0x4c, 0x24, 48, 0x31, 0xd2, 0x45, 0x31, 0xc0, 0x45, 0x31, 0xc9,
    ]);
    c.emit(&[
        0x48, 0x8d, 0x44, 0x24, 56, 0x48, 0x89, 0x44, 0x24, 32, 0x48, 0xc7, 0x44, 0x24, 40, 0, 0,
        0, 0,
    ]);
    c.call_import(rt.imports[WIN_PEEK_PIPE]);
    c.emit(&[0x85, 0xc0]);
    c.branch(Cond::Equal, stream.service_error);
    c.emit(&[0x83, 0x7c, 0x24, 56, 8]);
    c.branch(Cond::AboveEqual, ready);
    c.emit(&[0xff, 0x4c, 0x24, 64]);
    c.branch(Cond::Equal, stream.service_error);
    c.emit(&[0xb9, 50, 0, 0, 0]);
    c.call_import(rt.imports[WIN_SLEEP]);
    c.jump(retry);
    c.bind(ready);
    c.emit(&[0x48, 0x8d, 0x74, 0x24, 72, 0xba, 8, 0, 0, 0]);
    c.call(stream.service_read_exact);
    let private = c.label();
    let greeted = c.label();
    imm64(c, protocol::HELLO);
    c.emit(&[0x48, 0x39, 0x44, 0x24, 72]);
    c.branch(Cond::Equal, private);
    imm64(c, protocol::HELLO_SHARED);
    c.emit(&[0x48, 0x39, 0x44, 0x24, 72]);
    c.branch(Cond::NotEqual, stream.service_error);
    // The launcher maps the bank of this very image: calls carry no bytes.
    data_ptr(stream, c);
    c.emit(&[0x48, 0xc7, 0x86]); // mov qword [rsi+length],0
    c.emit(&stream.service_length_offset().to_le_bytes());
    c.emit(&[0, 0, 0, 0]);
    // The mailbox is in that section too. The first word of the data, which only
    // Linux uses otherwise, tells the launcher where.
    c.emit(&[0x48, 0x8d, 0x86]); // lea rax,[rsi+mailbox]
    c.emit(&stream.mailbox_offset().to_le_bytes());
    c.emit(&[0x48, 0x89, 0x86]); // mov [rsi+length-8],rax
    c.emit(&(stream.service_length_offset() - 8).to_le_bytes());
    c.emit(&[0x48, 0x89, 0xc2]); // rdx = mailbox
    imm64(c, protocol::TABLE_MARK);
    c.emit(&[0x48, 0x89, 0x42, protocol::TABLE_MARK_AT as u8]);
    c.emit(&[0x48, 0xc7, 0x06]); // mov qword [rsi],mailbox
    c.emit(&stream.mailbox_offset().to_le_bytes());
    imm64(c, protocol::ACK_MAIL);
    c.jump(greeted);
    c.bind(private);
    imm64(c, protocol::ACK);
    c.bind(greeted);
    c.emit(&[0x48, 0x89, 0x04, 0x24]);
    write_stack(c, rt, 8);
    c.emit(&[0x48, 0x83, 0xc4, 88, 0xc3]);
}

fn linux_read_exact(stream: &Stream, c: &mut Code) {
    let retry = c.label();
    c.bind(retry);
    c.emit(&[0x31, 0xff, 0x31, 0xc0, 0x0f, 0x05]);
    c.emit(&[0x48, 0x83, 0xf8, 0xfc]);
    c.branch(Cond::Equal, retry);
    c.emit(&[0x48, 0x85, 0xc0]);
    c.branch(Cond::LessEqual, stream.service_error);
    c.emit(&[0x48, 0x39, 0xd0]);
    c.branch(Cond::Above, stream.service_error);
    c.emit(&[0x48, 0x01, 0xc6, 0x48, 0x29, 0xc2]);
    c.branch(Cond::NotEqual, retry);
    c.emit(&[0xc3]);
}

fn windows_read_exact(stream: &Stream, c: &mut Code, rt: &Runtime) {
    // Home area + OVERLAPPED + bytes-read + HANDLE + pointer + count.
    c.emit(&[
        0x48, 0x83, 0xec, 72, 0x48, 0x89, 0x74, 0x24, 56, 0x48, 0x89, 0x54, 0x24, 64,
    ]);
    c.emit(&[0xb9, 0xf6, 0xff, 0xff, 0xff]);
    c.call_import(rt.imports[1]);
    c.emit(&[0x48, 0x89, 0x44, 0x24, 48]);
    let retry = c.label();
    c.bind(retry);
    c.emit(&[0x48, 0x8b, 0x4c, 0x24, 48, 0x48, 0x8b, 0x54, 0x24, 56]);
    c.emit(&[0x44, 0x8b, 0x44, 0x24, 64, 0x4c, 0x8d, 0x4c, 0x24, 40]);
    c.emit(&[0x48, 0xc7, 0x44, 0x24, 32, 0, 0, 0, 0]);
    c.call_import(rt.imports[WIN_READ]);
    c.emit(&[0x85, 0xc0]);
    c.branch(Cond::Equal, stream.service_error);
    c.emit(&[0x8b, 0x44, 0x24, 40, 0x85, 0xc0]);
    c.branch(Cond::Equal, stream.service_error);
    c.emit(&[0x48, 0x3b, 0x44, 0x24, 64]);
    c.branch(Cond::Above, stream.service_error);
    c.emit(&[0x48, 0x01, 0x44, 0x24, 56, 0x48, 0x29, 0x44, 0x24, 64]);
    c.branch(Cond::NotEqual, retry);
    c.emit(&[0x48, 0x83, 0xc4, 72, 0xc3]);
}
