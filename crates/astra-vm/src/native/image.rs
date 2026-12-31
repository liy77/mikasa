//! Executable containers. There are no absolute addresses in the code: branches,
//! constants and the Windows import-address table all use RIP-relative fixups.
use super::pe::{self, u16_at, u32_at};
use super::runtime::VECTOR_STATE_BYTES;
use super::runtime::{
    TimeImports, WIN_CREATE_THREAD, WIN_CURRENT_THREAD, WIN_IMPORT_COUNT, WIN_QPC, WIN_QPF,
    WIN_SET_LAST_ERROR, WIN_SLEEP, WIN_SYSTEM_TIME, WIN_WAIT_THREAD,
};
use super::x64::{Code, Label};

fn u64_at(buf: &mut [u8], off: usize, n: u64) {
    buf[off..off + 8].copy_from_slice(&n.to_le_bytes());
}

/// Static PIE: RX load, optional zeroed RW runtime state, NX stack, no linker.
pub(super) struct ImageState {
    pub stream: Option<(Label, u32)>,
    pub vector_budget: Option<Label>,
    pub strings: Option<(Label, u32)>,
    pub files: Option<(Label, u32)>,
    pub atomic: Option<(Label, u32)>,
    pub statics: Option<(Label, u32)>,
    pub threads: Option<(Label, u32)>,
    pub time: TimeImports,
}

pub(super) fn elf(mut code: Code, state: ImageState) -> Result<Vec<u8>, String> {
    let ImageState {
        stream,
        vector_budget,
        strings,
        files,
        atomic,
        statics,
        threads,
        time: _,
    } = state;
    let has_data = stream.is_some()
        || vector_budget.is_some()
        || strings.is_some()
        || files.is_some()
        || atomic.is_some()
        || statics.is_some()
        || threads.is_some();
    let headers = if has_data { 3 } else { 2 };
    let entry = 64 + headers * 56;
    let data_at = (entry + code.len()).next_multiple_of(PAGE);
    let mut data_size = 0;
    if let Some((label, size)) = stream {
        code.bind_at(label, data_at - entry);
        data_size = size;
    }
    if let Some(label) = vector_budget {
        data_size = data_size.next_multiple_of(8);
        code.bind_at(label, data_at - entry + data_size as usize);
        data_size += VECTOR_STATE_BYTES;
    }
    if let Some((label, size)) = strings {
        data_size = data_size.next_multiple_of(8);
        code.bind_at(label, data_at - entry + data_size as usize);
        data_size += size;
    }
    if let Some((label, size)) = files {
        data_size = data_size.next_multiple_of(8);
        code.bind_at(label, data_at - entry + data_size as usize);
        data_size += size;
    }
    if let Some((label, size)) = atomic {
        data_size = data_size.next_multiple_of(8);
        code.bind_at(label, data_at - entry + data_size as usize);
        data_size += size;
    }
    if let Some((label, size)) = statics {
        data_size = data_size.next_multiple_of(8);
        code.bind_at(label, data_at - entry + data_size as usize);
        data_size += size;
    }
    if let Some((label, size)) = threads {
        data_size = data_size.next_multiple_of(16);
        code.bind_at(label, data_at - entry + data_size as usize);
        data_size += size;
    }
    let text = code.link()?;
    let size = (entry + text.len()) as u64;
    let mut out = vec![0; entry];
    out[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    u16_at(&mut out, 16, 3); // ET_DYN
    u16_at(&mut out, 18, 62); // EM_X86_64
    u32_at(&mut out, 20, 1);
    u64_at(&mut out, 24, entry as u64);
    u64_at(&mut out, 32, 64);
    u16_at(&mut out, 52, 64);
    u16_at(&mut out, 54, 56);
    u16_at(&mut out, 56, headers as u16);
    u32_at(&mut out, 64, 1); // PT_LOAD
    u32_at(&mut out, 68, 5); // read + execute
    u64_at(&mut out, 96, size);
    u64_at(&mut out, 104, size);
    u64_at(&mut out, 112, 4096);
    let mut stack = 120;
    if has_data {
        // The kernel zero-fills this segment and grants it no execute access.
        u32_at(&mut out, 120, 1); // PT_LOAD
        u32_at(&mut out, 124, 6); // read + write

        // p_offset is zero: p_filesz is zero, and data_at is page-aligned.
        // No file bytes are needed for the anonymous zero-filled segment.
        u64_at(&mut out, 136, data_at as u64); // virtual address
        u64_at(&mut out, 160, u64::from(data_size)); // memory size
        u64_at(&mut out, 168, PAGE as u64);
        stack += 56;
    }
    u32_at(&mut out, stack, 0x6474e551); // PT_GNU_STACK
    u32_at(&mut out, stack + 4, 6); // read + write
    u64_at(&mut out, stack + 48, 16);
    out.extend_from_slice(&text);
    Ok(out)
}

const PAGE: usize = 4096;
const FILE_ALIGN: usize = 512;

/// PE32+ for Windows x64, subsystem CONSOLE. The image only depends on
/// KERNEL32; the loader can write its thunk table without making code writable.
pub(super) fn pe(
    mut code: Code,
    imports: [Label; WIN_IMPORT_COUNT],
    stream_imports: u64,
    state: ImageState,
) -> Result<Vec<u8>, String> {
    let ImageState {
        stream,
        vector_budget,
        strings,
        files,
        atomic,
        statics,
        threads,
        time,
    } = state;
    let fs = files.is_some();
    if code.len() > i32::MAX as usize - 2 * PAGE {
        return Err("native image exceeds 2 GiB".into());
    }
    let text_size = code.len();
    let raw_text = text_size.next_multiple_of(FILE_ALIGN);
    let data_rva = (PAGE + text_size).next_multiple_of(PAGE);
    let raw_data = FILE_ALIGN + raw_text;
    // Import directory (two 20-byte descriptors), INT and IAT (both terminated).
    let import_names = [
        "ExitProcess",
        "GetStdHandle",
        "WriteFile",
        "VirtualAlloc",
        "VirtualFree",
        "ReadFile",
        "GetLastError",
        "CreateFileW",
        "CloseHandle",
        "GetFileAttributesExW",
        "FindFirstFileW",
        "FindNextFileW",
        "FindClose",
        "DeleteFileW",
        "MoveFileExW",
        "FlushFileBuffers",
        "MultiByteToWideChar",
        "WideCharToMultiByte",
        "CreateThread",
        "WaitForSingleObject",
        "Sleep",
        "GetCurrentThreadId",
        "GetSystemTimePreciseAsFileTime",
        "QueryPerformanceCounter",
        "QueryPerformanceFrequency",
        "SetLastError",
        "GetEnvironmentVariableW",
        "CreateProcessW",
        "GetExitCodeProcess",
        "LoadLibraryExA",
        "GetProcAddress",
        "PeekNamedPipe",
        "GetCommandLineW",
        "GetFileInformationByHandle",
        "CreateDirectoryW",
        "RemoveDirectoryW",
        "CopyFileW",
    ];
    let needed = |index: usize| {
        stream_imports & (1u64 << index) != 0
            || match index {
                0..=2 => true,
                3..=4 => vector_budget.is_some(),
                5..=6 => fs,
                WIN_CREATE_THREAD | WIN_WAIT_THREAD | WIN_CURRENT_THREAD => false,
                WIN_SLEEP => threads.is_some() || time.sleep,
                WIN_SYSTEM_TIME => time.wall,
                WIN_QPC | WIN_QPF => time.mono,
                WIN_SET_LAST_ERROR.. => false,
                _ => fs,
            }
    };
    let count = (0..WIN_IMPORT_COUNT).filter(|&index| needed(index)).count();
    let thunk_bytes = (count + 1) * 8;
    let iat_offset = 40 + thunk_bytes;
    let mut data = vec![0; iat_offset + thunk_bytes];
    u32_at(&mut data, 0, (data_rva + 40) as u32);
    let dll_rva = data_rva + data.len();
    u32_at(&mut data, 12, dll_rva as u32);
    u32_at(&mut data, 16, (data_rva + iat_offset) as u32);
    data.extend_from_slice(b"KERNEL32.dll\0");
    for (idx, (import, name)) in import_names
        .iter()
        .enumerate()
        .filter(|(import, _)| needed(*import))
        .enumerate()
    {
        data.resize(data.len().next_multiple_of(2), 0);
        let name_rva = (data_rva + data.len()) as u64;
        data.extend_from_slice(&[0, 0]); // import hint
        data.extend_from_slice(name.as_bytes());
        data.push(0);
        let slot = iat_offset + idx * 8;
        u64_at(&mut data, 40 + idx * 8, name_rva);
        u64_at(&mut data, slot, name_rva);
        code.bind_at(imports[import], data_rva - PAGE + slot);
    }
    // A valid base-relocation block containing only no-ops. The image has
    // no fixups but should still be relocatable under mandatory ASLR.
    data.resize(data.len().next_multiple_of(4), 0);
    let reloc_rva = data_rva + data.len();
    data.extend_from_slice(&(PAGE as u32).to_le_bytes());
    data.extend_from_slice(&12u32.to_le_bytes());
    data.extend_from_slice(&[0; 4]); // two IMAGE_REL_BASED_ABSOLUTE entries
    let unwind = pe::unwind_table(&mut data, data_rva, PAGE, &code.frames());
    let (resources, resources_size) = pe::resources(&mut data, data_rva);
    if let Some(label) = vector_budget {
        let budget = data.len().next_multiple_of(8);
        data.resize(budget + VECTOR_STATE_BYTES as usize, 0);
        code.bind_at(label, data_rva - PAGE + budget);
    }

    let raw_imports = data.len().next_multiple_of(FILE_ALIGN);
    let bss_rva = (data_rva + data.len().max(raw_imports)).next_multiple_of(PAGE);
    let mut bank_size = if let Some((label, size)) = stream {
        code.bind_at(label, bss_rva - PAGE);
        size as usize
    } else {
        0
    };
    if let Some((label, size)) = strings {
        bank_size = bank_size.next_multiple_of(8);
        code.bind_at(label, bss_rva - PAGE + bank_size);
        bank_size += size as usize;
    }
    if let Some((label, size)) = files {
        bank_size = bank_size.next_multiple_of(8);
        code.bind_at(label, bss_rva - PAGE + bank_size);
        bank_size += size as usize;
    }
    if let Some((label, size)) = atomic {
        bank_size = bank_size.next_multiple_of(8);
        code.bind_at(label, bss_rva - PAGE + bank_size);
        bank_size += size as usize;
    }
    if let Some((label, size)) = statics {
        bank_size = bank_size.next_multiple_of(8);
        code.bind_at(label, bss_rva - PAGE + bank_size);
        bank_size += size as usize;
    }
    if let Some((label, size)) = threads {
        bank_size = bank_size.next_multiple_of(16);
        code.bind_at(label, bss_rva - PAGE + bank_size);
        bank_size += size as usize;
    }
    let image_size = (bss_rva + bank_size).next_multiple_of(PAGE);

    let mut out = vec![0; FILE_ALIGN];
    pe::dos_header(&mut out);
    out[pe::SIGNATURE..pe::SIGNATURE + 4].copy_from_slice(b"PE\0\0");
    u16_at(&mut out, 0x84, 0x8664); // AMD64
    u16_at(&mut out, 0x86, 2 + u16::from(bank_size != 0)); // section count
    u16_at(&mut out, 0x94, 240); // optional header size
    u16_at(&mut out, 0x96, 0x22); // executable, large-address-aware
    let opt = &mut out[0x98..0x98 + 240];
    u16_at(opt, 0, 0x20b); // PE32+
    opt[2] = 14; // linker version
    u32_at(opt, 4, raw_text as u32);
    u32_at(opt, 8, raw_imports as u32);
    u32_at(opt, 12, bank_size as u32);
    u32_at(opt, 16, PAGE as u32); // entry point
    u32_at(opt, 20, PAGE as u32); // code base
    u64_at(opt, 24, 0x140000000);
    u32_at(opt, 32, PAGE as u32);
    u32_at(opt, 36, FILE_ALIGN as u32);
    u16_at(opt, 40, 6); // OS minimum 6.0
    u16_at(opt, 44, 1); // image version 1.0
    u16_at(opt, 48, 6); // subsystem 6.0
    u32_at(opt, 56, image_size as u32);
    u32_at(opt, 60, FILE_ALIGN as u32);
    u16_at(opt, 68, 3); // IMAGE_SUBSYSTEM_WINDOWS_CUI
    u16_at(opt, 70, 0x160); // high entropy, dynamic base, NX compatible
    u64_at(opt, 72, 1 << 20); // stack reserve
    u64_at(opt, 80, PAGE as u64);
    u64_at(opt, 88, 1 << 20); // heap reserve
    u64_at(opt, 96, PAGE as u64);
    u32_at(opt, 108, 16); // data directories
    u32_at(opt, 120, data_rva as u32); // imports
    u32_at(opt, 124, 40);
    u32_at(opt, 128, resources as u32);
    u32_at(opt, 132, resources_size as u32);
    if let Some((table, size)) = unwind {
        u32_at(opt, 136, table as u32); // exception table
        u32_at(opt, 140, size as u32);
    }
    u32_at(opt, 152, reloc_rva as u32);
    u32_at(opt, 156, 12);
    u32_at(opt, 208, (data_rva + iat_offset) as u32);
    u32_at(opt, 212, thunk_bytes as u32);

    let text = &mut out[0x188..0x188 + 40];
    text[..5].copy_from_slice(b".text");
    u32_at(text, 8, text_size as u32);
    u32_at(text, 12, PAGE as u32);
    u32_at(text, 16, raw_text as u32);
    u32_at(text, 20, FILE_ALIGN as u32);
    u32_at(text, 36, 0x60000020); // code RX
    let idata = &mut out[0x188 + 40..0x188 + 80];
    idata[..6].copy_from_slice(b".idata");
    u32_at(idata, 8, data.len() as u32);
    u32_at(idata, 12, data_rva as u32);
    u32_at(idata, 16, raw_imports as u32);
    u32_at(idata, 20, raw_data as u32);
    u32_at(idata, 36, 0xc0000040); // initialized data RW, no execute

    if bank_size != 0 {
        let bss = &mut out[0x188 + 80..0x188 + 120];
        bss[..4].copy_from_slice(b".bss");
        u32_at(bss, 8, bank_size as u32);
        u32_at(bss, 12, bss_rva as u32);
        // No file bytes, zero-filled private bank with write/read but never execute.
        u32_at(bss, 36, 0xc0000080);
    }

    out.extend_from_slice(&code.link()?);
    out.resize(raw_data, 0);
    out.extend_from_slice(&data);
    out.resize(raw_data + raw_imports, 0);
    pe::seal(&mut out);
    Ok(out)
}
