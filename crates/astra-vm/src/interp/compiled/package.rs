//! A self-contained executable: the runtime with the compiled program in a
//! section of its own and the program's data after the last section.

use super::{Image, Meta};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const MAGIC: &[u8; 8] = b"MIKADYN1";
const TRAILER: usize = 32 + 32 + 8;
const DYNAMIC: u64 = 1;
const HOSTED: u64 = 2;
/// A dynamic program, compressed, behind a launcher that starts the shared runtime.
const LINKED: u64 = 3;
const NAME: usize = 32;

static SHARED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Later `executable` calls build a small launcher instead of embedding the runtime.
static COMPRESSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Builds executables that hold the whole program compressed with xz.
pub fn compress() {
    COMPRESSED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// `program` compressed behind the unpacking launcher.
fn compressed(program: &[u8], gui: bool) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let path = match std::env::var_os("MIKASA_UNPACK") {
        Some(path) => std::path::PathBuf::from(path),
        None => std::env::current_exe()
            .map_err(|e| format!("cannot find the launcher: {e}"))?
            .with_file_name(format!("mikasa-unpack{}", std::env::consts::EXE_SUFFIX)),
    };
    let mut image = std::fs::read(&path).map_err(|e| {
        format!(
            "{}: {e} (build it with cargo build -p astra-vm --bin mikasa-unpack)",
            path.display()
        )
    })?;
    if gui && !crate::native::pe::without_console(&mut image) {
        return Err("--gui requires a Windows executable".into());
    }
    let fail = |e: xz2::stream::Error| e.to_string();
    let options = xz2::stream::LzmaOptions::new_preset(9 | (1 << 31)).map_err(fail)?;
    let mut filters = xz2::stream::Filters::new();
    filters.x86().lzma2(&options);
    let stream = xz2::stream::Stream::new_stream_encoder(&filters, xz2::stream::Check::Crc32)
        .map_err(fail)?;
    let mut encoder = xz2::write::XzEncoder::new_stream(Vec::new(), stream);
    encoder.write_all(program).map_err(|e| e.to_string())?;
    let packed = encoder.finish().map_err(|e| e.to_string())?;
    image.extend_from_slice(&packed);
    image.extend_from_slice(&Sha256::digest(program));
    image.extend_from_slice(&(program.len() as u64).to_le_bytes());
    image.extend_from_slice(&(packed.len() as u64).to_le_bytes());
    image.extend_from_slice(b"MIKAXZ01");
    Ok(image)
}

pub fn share_runtime() {
    SHARED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The runtime a launcher needs beside it, named after its contents, with its bytes.
pub fn shared_runtime() -> Result<(String, Vec<u8>), String> {
    let bytes = runtime()?;
    let digest = Sha256::digest(&bytes);
    let tag: String = digest[..4].iter().map(|b| format!("{b:02x}")).collect();
    Ok((
        format!("mikasa-rt-{tag}{}", std::env::consts::EXE_SUFFIX),
        bytes,
    ))
}

fn linked(code: &[u8], meta: &[u8], gui: bool) -> Result<Vec<u8>, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find the launcher: {e}"))?;
    let stub = exe.with_file_name(format!("mikasa-stub{}", std::env::consts::EXE_SUFFIX));
    let mut image = std::fs::read(&stub).map_err(|e| {
        format!(
            "{}: {e} (build it with cargo build -p astra-vm --bin mikasa-stub)",
            stub.display()
        )
    })?;
    if gui && !crate::native::pe::without_console(&mut image) {
        return Err("--gui requires a Windows executable".into());
    }
    let (name, _) = shared_runtime()?;
    let mut field = [0u8; NAME];
    field[..name.len().min(NAME)].copy_from_slice(&name.as_bytes()[..name.len().min(NAME)]);
    image.extend_from_slice(&field);
    let packed = miniz_oxide::deflate::compress_to_vec(code, 8);
    let offset = image.len();
    image.extend_from_slice(&packed);
    image.extend_from_slice(meta);
    let mut hash = Sha256::new();
    hash.update(&packed);
    hash.update(meta);
    for n in [
        offset as u64,
        packed.len() as u64,
        meta.len() as u64,
        LINKED,
    ] {
        image.extend_from_slice(&n.to_le_bytes());
        hash.update(n.to_le_bytes());
    }
    image.extend_from_slice(&hash.finalize());
    image.extend_from_slice(MAGIC);
    Ok(image)
}

/// Present in every runtime that can start a packaged program.
#[used]
static MARK: [u8; 24] = *b"mikasa-dynamic-runtime-1";

pub fn supported() -> bool {
    cfg!(all(
        target_arch = "x86_64",
        any(windows, target_os = "linux")
    ))
}

fn runtime() -> Result<Vec<u8>, String> {
    // A tailored runtime (for example a `lean` build) replaces the default one.
    if let Some(path) = std::env::var_os("MIKASA_RT") {
        return std::fs::read(&path)
            .map_err(|e| format!("MIKASA_RT {}: {e}", Path::new(&path).display()));
    }
    let exe = std::env::current_exe().map_err(|e| format!("cannot find the runtime: {e}"))?;
    let sibling = exe.with_file_name(format!("mikasa-rt{}", std::env::consts::EXE_SUFFIX));
    if let Ok(bytes) = std::fs::read(&sibling) {
        if memchr::memmem::find(&bytes, &MARK).is_some() && !bytes.ends_with(MAGIC) {
            return Ok(bytes);
        }
    }
    std::fs::read(&exe).map_err(|e| format!("{}: {e}", exe.display()))
}

fn pack(code: &[u8], meta: &[u8], kind: u64, gui: bool) -> Result<Vec<u8>, String> {
    let mut image = runtime()?;
    let placed = if kind == DYNAMIC && cfg!(windows) {
        crate::native::pe::add_code_section(&mut image, code)
    } else {
        None
    };
    let offset = placed.unwrap_or_else(|| {
        let at = image.len();
        image.extend_from_slice(code);
        at
    });
    if gui && !crate::native::pe::without_console(&mut image) {
        return Err("--gui requires a Windows executable".into());
    }
    image.extend_from_slice(meta);
    let mut hash = Sha256::new();
    hash.update(code);
    hash.update(meta);
    for n in [offset as u64, code.len() as u64, meta.len() as u64, kind] {
        image.extend_from_slice(&n.to_le_bytes());
        hash.update(n.to_le_bytes());
    }
    image.extend_from_slice(&hash.finalize());
    image.extend_from_slice(MAGIC);
    crate::native::pe::seal(&mut image);
    Ok(image)
}

impl Image {
    /// An executable that runs this program without an installed toolchain.
    pub fn executable(&self, gui: bool) -> Result<Vec<u8>, String> {
        let meta = bincode::serialize(&self.meta).map_err(|e| e.to_string())?;
        let meta = miniz_oxide::deflate::compress_to_vec(&meta, 6);
        if SHARED.load(std::sync::atomic::Ordering::Relaxed) {
            return linked(&self.code, &meta, gui);
        }
        let program = pack(&self.code, &meta, DYNAMIC, gui)?;
        if COMPRESSED.load(std::sync::atomic::Ordering::Relaxed) {
            return compressed(&program, gui);
        }
        Ok(program)
    }
}

/// An executable that runs a statically compiled service image with its host.
pub fn hosted_executable(image: &[u8], gui: bool) -> Result<Vec<u8>, String> {
    pack(image, &[], HOSTED, gui)
}

enum Packed {
    Dynamic(Image),
    Hosted(Vec<u8>),
}

fn unpack(file: &Path) -> Option<Result<Packed, String>> {
    let mut file = std::fs::File::open(file).ok()?;
    let mut tail = [0u8; TRAILER];
    let len = file.seek(SeekFrom::End(0)).ok()?;
    if len < TRAILER as u64 {
        return None;
    }
    file.seek(SeekFrom::End(-(TRAILER as i64))).ok()?;
    file.read_exact(&mut tail).ok()?;
    if &tail[64..] != MAGIC {
        return None;
    }
    let word = |i: usize| u64::from_le_bytes(tail[i * 8..i * 8 + 8].try_into().unwrap());
    let (offset, code_len, meta_len, kind) = (word(0), word(1), word(2), word(3));
    let mut read = || -> Result<Packed, String> {
        let damaged = || "the compiled program is damaged".to_owned();
        let body = len - TRAILER as u64;
        let meta_at = body.checked_sub(meta_len).ok_or_else(damaged)?;
        // Resources added to a launcher move what follows it, so a linked program
        // is found from the end of the file.
        let offset = if kind == LINKED {
            meta_at.checked_sub(code_len).ok_or_else(damaged)?
        } else {
            offset
        };
        if offset.checked_add(code_len).is_none_or(|end| end > meta_at) {
            return Err(damaged());
        }
        let mut part = |at: u64, n: u64| -> Result<Vec<u8>, String> {
            let mut bytes = vec![0; n as usize];
            file.seek(SeekFrom::Start(at)).map_err(|_| damaged())?;
            file.read_exact(&mut bytes).map_err(|_| damaged())?;
            Ok(bytes)
        };
        let code = part(offset, code_len)?;
        let meta = part(meta_at, meta_len)?;
        let mut hash = Sha256::new();
        hash.update(&code);
        hash.update(&meta);
        hash.update(&tail[..32]);
        if hash.finalize()[..] != tail[32..64] {
            return Err(damaged());
        }
        match kind {
            HOSTED => Ok(Packed::Hosted(code)),
            DYNAMIC | LINKED => {
                let code = if kind == LINKED {
                    miniz_oxide::inflate::decompress_to_vec(&code).map_err(|_| damaged())?
                } else {
                    code
                };
                let meta = miniz_oxide::inflate::decompress_to_vec(&meta).map_err(|_| damaged())?;
                let meta: Meta = bincode::deserialize(&meta).map_err(|_| damaged())?;
                Ok(Packed::Dynamic(Image {
                    code,
                    meta,
                    faults: Vec::new(),
                }))
            }
            _ => Err(damaged()),
        }
    };
    Some(read())
}

/// Runs the program packaged in this executable, if there is one.
pub fn run_packed() -> Option<i32> {
    std::hint::black_box(&MARK);
    if !supported() {
        return None;
    }
    // A launcher names itself; the programs this one starts must not see it.
    let file = match std::env::var_os("MIKASA_IMAGE") {
        Some(path) => {
            std::env::remove_var("MIKASA_IMAGE");
            path.into()
        }
        None => std::env::current_exe().ok()?,
    };
    let packed = unpack(&file)?;
    let result = packed.and_then(|packed| match packed {
        Packed::Dynamic(image) => {
            let args = std::env::args_os()
                .skip(1)
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            super::run(image, args, 0)
        }
        #[cfg(feature = "lean")]
        Packed::Hosted(_) => Err("this runtime does not run hosted images".into()),
        #[cfg(not(feature = "lean"))]
        Packed::Hosted(image) => {
            let target = crate::native_cli::target(None)?;
            crate::hosted_native_services::run_image(image, target, false, 0).map(i32::from)
        }
    });
    Some(result.unwrap_or_else(|e| {
        eprintln!("mikasa: {e}");
        1
    }))
}
