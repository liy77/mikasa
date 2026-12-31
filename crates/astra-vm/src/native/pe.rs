//! The parts of a PE32+ image that describe it to loaders, debuggers and
//! Windows itself: the MS-DOS header and stub, the unwind table, resources
//! and the checksum.

pub(super) fn u16_at(buf: &mut [u8], off: usize, n: u16) {
    buf[off..off + 2].copy_from_slice(&n.to_le_bytes());
}

pub(super) fn u32_at(buf: &mut [u8], off: usize, n: u32) {
    buf[off..off + 4].copy_from_slice(&n.to_le_bytes());
}

fn word(buf: &[u8], off: usize) -> Option<u32> {
    Some(u32::from_le_bytes(buf.get(off..off + 4)?.try_into().ok()?))
}

/// Where the `PE\0\0` signature starts, right after the MS-DOS program.
pub(super) const SIGNATURE: usize = 0x80;

/// 16-bit code at 0x40: prints the message after it and exits with status 1.
const STUB: [u8; 14] = [
    0x0e, // push cs
    0x1f, // pop ds
    0xba, 0x0e, 0x00, // mov dx, message
    0xb4, 0x09, // mov ah, 9
    0xcd, 0x21, // int 21h
    0xb8, 0x01, 0x4c, // mov ax, 4c01h
    0xcd, 0x21, // int 21h
];
const MESSAGE: &[u8] = b"This program cannot be run in DOS mode.\r\r\n$";

/// IMAGE_DOS_HEADER and the program that MS-DOS would run.
pub(super) fn dos_header(out: &mut [u8]) {
    out[..2].copy_from_slice(b"MZ");
    u16_at(out, 0x02, SIGNATURE as u16); // e_cblp: bytes in the last page
    u16_at(out, 0x04, 1); // e_cp: pages
    u16_at(out, 0x08, 4); // e_cparhdr: header paragraphs
    u16_at(out, 0x0c, 0xffff); // e_maxalloc
    u16_at(out, 0x10, 0xb8); // e_sp
    u16_at(out, 0x18, 0x40); // e_lfarlc
    u32_at(out, 0x3c, SIGNATURE as u32); // e_lfanew
    out[0x40..0x40 + STUB.len()].copy_from_slice(&STUB);
    let text = 0x40 + STUB.len();
    out[text..text + MESSAGE.len()].copy_from_slice(MESSAGE);
}

/// One function with the frame that `Code::prologue` builds.
#[derive(Clone, Copy, Debug)]
pub(super) struct Frame {
    pub start: usize,
    pub end: usize,
    pub saved: bool,
}

/// UNWIND_INFO for `push rbp; mov rbp, rsp`, after four saved registers when
/// `saved`. Unwinding from RBP needs no description of the allocation.
fn unwind_info(saved: bool) -> Vec<u8> {
    const PUSH: u8 = 0;
    const SET_FRAME: u8 = 3;
    let mut codes: Vec<(u8, u8)> = Vec::new();
    let mut at = 0;
    if saved {
        for (size, reg) in [(1, 3), (2, 12), (2, 13), (2, 14)] {
            at += size;
            codes.push((at, PUSH | (reg << 4)));
        }
    }
    codes.push((at + 1, PUSH | (5 << 4)));
    codes.push((at + 4, SET_FRAME));
    let mut info = vec![1, at + 4, codes.len() as u8, 5];
    for (offset, code) in codes.into_iter().rev() {
        info.extend([offset, code]);
    }
    info.resize(info.len().next_multiple_of(4), 0);
    info
}

/// Appends the RUNTIME_FUNCTION table and returns its RVA and size.
pub(super) fn unwind_table(
    data: &mut Vec<u8>,
    base: usize,
    text: usize,
    frames: &[Frame],
) -> Option<(usize, usize)> {
    if frames.is_empty() {
        return None;
    }
    data.resize(data.len().next_multiple_of(4), 0);
    let plain = base + data.len();
    data.extend(unwind_info(false));
    let saved = base + data.len();
    data.extend(unwind_info(true));
    let table = base + data.len();
    for frame in frames {
        data.extend(((text + frame.start) as u32).to_le_bytes());
        data.extend(((text + frame.end) as u32).to_le_bytes());
        let info = if frame.saved { saved } else { plain };
        data.extend((info as u32).to_le_bytes());
    }
    Some((table, frames.len() * 12))
}

const MANIFEST: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n",
    "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">",
    "<assemblyIdentity type=\"win32\" name=\"Mikasa.Program\" version=\"1.0.0.0\" processorArchitecture=\"amd64\"/>",
    "<trustInfo xmlns=\"urn:schemas-microsoft-com:asm.v3\"><security><requestedPrivileges>",
    "<requestedExecutionLevel level=\"asInvoker\" uiAccess=\"false\"/>",
    "</requestedPrivileges></security></trustInfo>",
    "<compatibility xmlns=\"urn:schemas-microsoft-com:compatibility.v1\"><application>",
    "<supportedOS Id=\"{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}\"/>",
    "</application></compatibility>",
    "<application xmlns=\"urn:schemas-microsoft-com:asm.v3\"><windowsSettings>",
    "<longPathAware xmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">true</longPathAware>",
    "</windowsSettings></application></assembly>\n"
);

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// One node of a VS_VERSIONINFO tree.
fn version_node(key: &str, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let length = if text { value.len() / 2 } else { value.len() };
    let mut node = vec![0, 0];
    node.extend((length as u16).to_le_bytes());
    node.extend(u16::from(text).to_le_bytes());
    node.extend(wide(key));
    node.resize(node.len().next_multiple_of(4), 0);
    node.extend(value);
    for child in children {
        node.resize(node.len().next_multiple_of(4), 0);
        node.extend(child);
    }
    let size = node.len() as u16;
    u16_at(&mut node, 0, size);
    node
}

fn version_info() -> Vec<u8> {
    let fixed: Vec<u8> = [
        0xfeef04bd_u32, // signature
        0x0001_0000,    // structure version
        0x0001_0000,    // file version 1.0
        0,
        0x0001_0000, // product version 1.0
        0,
        0x3f,
        0,
        0x0004_0004, // VOS_NT_WINDOWS32
        1,           // VFT_APP
        0,
        0,
        0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();
    let entry = |key: &str, value: &str| version_node(key, true, &wide(value), &[]);
    let strings = version_node(
        "StringFileInfo",
        true,
        &[],
        &[version_node(
            "040904B0",
            true,
            &[],
            &[
                entry("FileDescription", "Mikasa program"),
                entry("FileVersion", "1.0.0.0"),
                entry("ProductName", "Mikasa"),
                entry("ProductVersion", "1.0.0.0"),
            ],
        )],
    );
    let vars = version_node(
        "VarFileInfo",
        true,
        &[],
        &[version_node(
            "Translation",
            false,
            &0x04b0_0409_u32.to_le_bytes(),
            &[],
        )],
    );
    version_node("VS_VERSION_INFO", false, &fixed, &[strings, vars])
}

/// Appends a resource tree with version information and an application
/// manifest, and returns its RVA and size.
pub(super) fn resources(data: &mut Vec<u8>, base: usize) -> (usize, usize) {
    const DIRECTORY: usize = 24; // header and one entry
    let items: [(u32, Vec<u8>); 2] = [
        (16, version_info()),               // RT_VERSION
        (24, MANIFEST.as_bytes().to_vec()), // RT_MANIFEST
    ];
    data.resize(data.len().next_multiple_of(8), 0);
    let root = base + data.len();
    let root_size = 16 + 8 * items.len();
    let entries = root_size + 2 * DIRECTORY * items.len();
    let mut tree = vec![0; entries + 16 * items.len()];
    u16_at(&mut tree, 14, items.len() as u16);
    let directory = |tree: &mut Vec<u8>, at: usize, id: u32, to: usize| {
        u16_at(tree, at + 14, 1);
        u32_at(tree, at + 16, id);
        u32_at(tree, at + 20, to as u32);
    };
    for (i, (kind, bytes)) in items.iter().enumerate() {
        let names = root_size + 2 * DIRECTORY * i;
        let languages = names + DIRECTORY;
        let entry = entries + 16 * i;
        u32_at(&mut tree, 16 + 8 * i, *kind);
        u32_at(&mut tree, 20 + 8 * i, names as u32 | 0x8000_0000);
        directory(&mut tree, names, 1, languages | 0x8000_0000);
        directory(&mut tree, languages, 0x409, entry);
        let at = tree.len().next_multiple_of(8);
        tree.resize(at, 0);
        u32_at(&mut tree, entry, (root + at) as u32);
        u32_at(&mut tree, entry + 4, bytes.len() as u32);
        tree.extend(bytes);
    }
    let size = tree.len();
    data.extend(tree);
    (root, size)
}

/// The value `CheckSumMappedFile` computes for an image.
fn checksum(image: &[u8], field: usize) -> u32 {
    let mut sum = 0u64;
    for (i, pair) in image.chunks(2).enumerate() {
        let at = i * 2;
        if at == field || at == field + 2 {
            continue;
        }
        sum += u64::from(u16::from_le_bytes([pair[0], *pair.get(1).unwrap_or(&0)]));
        sum = (sum & 0xffff) + (sum >> 16);
    }
    sum = (sum & 0xffff) + (sum >> 16);
    (sum as u32).wrapping_add(image.len() as u32)
}

/// Writes the checksum of a PE image; other files stay as they are.
pub(crate) fn seal(image: &mut [u8]) {
    let Some(pe) = word(image, 0x3c).map(|at| at as usize) else {
        return;
    };
    if !image.starts_with(b"MZ") || image.get(pe..pe + 4) != Some(b"PE\0\0") {
        return;
    }
    let field = pe + 24 + 64;
    if image.len() >= field + 4 {
        let sum = checksum(image, field);
        u32_at(image, field, sum);
    }
}

/// Adds a section that holds `code` to a linked PE32+ image and returns the
/// file offset of that code. The section is executable and never writable.
pub(crate) fn add_code_section(image: &mut Vec<u8>, code: &[u8]) -> Option<usize> {
    let half = |image: &[u8], at: usize| Some(word(image, at)? & 0xffff);
    if !image.starts_with(b"MZ") {
        return None;
    }
    let pe = word(image, 0x3c)? as usize;
    if image.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let opt = pe + 24;
    if half(image, opt)? != 0x20b {
        return None;
    }
    // A signature covers the file as it was.
    if word(image, opt + 112 + 4 * 8)? != 0 {
        return None;
    }
    let count = half(image, pe + 6)? as usize;
    let sections = opt + half(image, pe + 20)? as usize;
    let page = word(image, opt + 32)? as usize;
    let align = word(image, opt + 36)? as usize;
    let size = word(image, opt + 56)? as usize;
    let headers = word(image, opt + 60)? as usize;
    let header = sections + count * 40;
    if count == 0 || page == 0 || align == 0 || header + 40 > headers {
        return None;
    }
    if image.get(header..header + 40)?.iter().any(|&b| b != 0) {
        return None;
    }
    let mut end = headers;
    for at in (0..count).map(|i| sections + i * 40) {
        let raw = word(image, at + 16)? as usize;
        if raw != 0 {
            end = end.max(word(image, at + 20)? as usize + raw);
        }
    }
    // Bytes after the last section belong to someone else.
    if image.len() > end {
        return None;
    }
    let raw_at = image.len().next_multiple_of(align);
    let raw = code.len().max(1).next_multiple_of(align);
    let rva = size.next_multiple_of(page);
    let total = u32::try_from(rva + raw.next_multiple_of(page)).ok()?;
    u16_at(image, pe + 6, count as u16 + 1);
    u32_at(image, opt + 56, total);
    let text = word(image, opt + 4)?;
    u32_at(image, opt + 4, text.wrapping_add(raw as u32));
    image[header..header + 6].copy_from_slice(b".mika\0");
    u32_at(image, header + 8, code.len().max(1) as u32);
    u32_at(image, header + 12, rva as u32);
    u32_at(image, header + 16, raw as u32);
    u32_at(image, header + 20, u32::try_from(raw_at).ok()?);
    u32_at(image, header + 36, 0x6000_0020);
    image.resize(raw_at + raw, 0);
    image[raw_at..raw_at + code.len()].copy_from_slice(code);
    Some(raw_at)
}

/// Marks a PE image as one that opens no console.
pub(crate) fn without_console(image: &mut [u8]) -> bool {
    let Some(pe) = word(image, 0x3c).map(|at| at as usize) else {
        return false;
    };
    if !image.starts_with(b"MZ") || image.get(pe..pe + 4) != Some(b"PE\0\0") {
        return false;
    }
    let field = pe + 24 + 68;
    if image.len() < field + 2 {
        return false;
    }
    u16_at(image, field, 2);
    true
}
