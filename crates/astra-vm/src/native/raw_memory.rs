//! Raw memory for `unsafe` blocks of the static compiler: what a runtime written
//! in Mikasa is built from. An address is an `int`; nothing here is checked.
use super::x64::Code;
use super::{Label, Target};

/// The operation and the number of its operands.
pub(crate) fn arity(name: &str) -> Option<usize> {
    match name {
        "mem_alloc" | "mem_read" | "mem_read_byte" => Some(1),
        "mem_free" | "mem_write" | "mem_write_byte" => Some(2),
        _ => None,
    }
}

/// Lowers `name`, with its first operand in RAX and its second in RCX, leaving
/// the result in RAX. `alloc` and `free` are the Windows imports.
pub(super) fn emit(c: &mut Code, target: Target, name: &str, alloc: Label, free: Label) {
    // Calls keep the stack pointer of the caller, aligned for Win64 around them.
    const ENTER: &[u8] = &[
        0x49, 0x89, 0xe3, // mov r11,rsp
        0x48, 0x83, 0xe4, 0xf0, // and rsp,-16
        0x41, 0x53, 0x41, 0x53, // push r11 twice
        0x48, 0x83, 0xec, 0x20, // sub rsp,32
    ];
    const LEAVE: &[u8] = &[0x48, 0x83, 0xc4, 0x28, 0x5c]; // add rsp,40; pop rsp
    match name {
        "mem_read" => c.emit(&[0x48, 0x8b, 0x00]), // mov rax,[rax]
        "mem_read_byte" => c.emit(&[0x0f, 0xb6, 0x00]), // movzx eax,byte [rax]
        "mem_write" => c.emit(&[0x48, 0x89, 0x08, 0x31, 0xc0]), // mov [rax],rcx
        "mem_write_byte" => c.emit(&[0x88, 0x08, 0x31, 0xc0]), // mov [rax],cl
        "mem_alloc" => match target {
            Target::WindowsX64 => {
                c.emit(&[0x48, 0x89, 0xc2]); // mov rdx,rax (size)
                c.emit(ENTER);
                c.emit(&[0x31, 0xc9]); // address 0
                c.emit(&[0x41, 0xb8, 0x00, 0x30, 0x00, 0x00]); // reserve | commit
                c.emit(&[0x41, 0xb9, 0x04, 0x00, 0x00, 0x00]); // read and write
                c.call_import(alloc);
                c.emit(LEAVE);
            }
            Target::LinuxX64 => {
                c.emit(&[0x57, 0x56]); // push rdi, rsi
                c.emit(&[0x48, 0x89, 0xc6, 0x31, 0xff]); // rsi=size, rdi=0
                c.emit(&[0xba, 3, 0, 0, 0]); // read and write
                c.emit(&[0x41, 0xba, 0x22, 0, 0, 0]); // private, anonymous
                c.emit(&[0x49, 0xc7, 0xc0, 0xff, 0xff, 0xff, 0xff, 0x45, 0x31, 0xc9]);
                c.emit(&[0xb8, 9, 0, 0, 0, 0x0f, 0x05]); // mmap
                                                         // A failure is a small negative value; give 0 as Windows does.
                c.emit(&[0x48, 0x3d, 0x01, 0xf0, 0xff, 0xff, 0x72, 0x02, 0x31, 0xc0]);
                c.emit(&[0x5e, 0x5f]);
            }
        },
        _ => match target {
            Target::WindowsX64 => {
                c.emit(&[0x49, 0x89, 0xc2]); // mov r10,rax
                c.emit(ENTER);
                c.emit(&[0x4c, 0x89, 0xd1, 0x31, 0xd2]); // rcx=address, size 0
                c.emit(&[0x41, 0xb8, 0x00, 0x80, 0x00, 0x00]); // release
                c.call_import(free);
                c.emit(LEAVE);
                c.emit(&[0x31, 0xc0]);
            }
            Target::LinuxX64 => {
                c.emit(&[0x57, 0x56]);
                c.emit(&[0x48, 0x89, 0xc7, 0x48, 0x89, 0xce]); // rdi, rsi=size
                c.emit(&[0xb8, 11, 0, 0, 0, 0x0f, 0x05]); // munmap
                c.emit(&[0x5e, 0x5f, 0x31, 0xc0]);
            }
        },
    }
}
