//! The launcher of a program built with `--shared-runtime`: the executable holds
//! this and the compressed program, and the runtime is one file beside it.
//! Standard library only, so it stays small.
use std::io::{Read, Seek, SeekFrom};
use std::process::Command;

const TRAILER: u64 = 32 + 32 + 8;
const NAME: u64 = 32;

fn runtime(me: &std::path::Path) -> Option<String> {
    let mut file = std::fs::File::open(me).ok()?;
    let end = file.seek(SeekFrom::End(0)).ok()?;
    let mut tail = [0u8; TRAILER as usize];
    file.seek(SeekFrom::Start(end.checked_sub(TRAILER)?)).ok()?;
    file.read_exact(&mut tail).ok()?;
    if &tail[64..] != b"MIKADYN1" {
        return None;
    }
    let word = |i: usize| u64::from_le_bytes(tail[i * 8..i * 8 + 8].try_into().unwrap());
    let at = end.checked_sub(TRAILER + word(2).checked_add(word(1))?.checked_add(NAME)?)?;
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut name = [0u8; NAME as usize];
    file.read_exact(&mut name).ok()?;
    let name = std::str::from_utf8(&name).ok()?.trim_end_matches('\0');
    // A bare file name: the runtime is looked for beside the program only.
    (!name.is_empty() && !name.contains(['/', '\\', ':'])).then(|| name.to_owned())
}

fn main() {
    let status = std::env::current_exe().ok().and_then(|me| {
        let path = me.with_file_name(runtime(&me)?);
        match Command::new(&path)
            .args(std::env::args_os().skip(1))
            .env("MIKASA_IMAGE", &me)
            .status()
        {
            Ok(status) => status.code(),
            Err(e) => {
                eprintln!("mikasa: cannot start the runtime {}: {e}", path.display());
                None
            }
        }
    });
    std::process::exit(status.unwrap_or(1));
}
