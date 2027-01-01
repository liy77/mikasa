//! The launcher of a program built with `--compress`: the executable holds this
//! and the whole program compressed. The first start unpacks it into the user's
//! cache; later starts run that copy.
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;

const MAGIC: &[u8; 8] = b"MIKAXZ01";
/// SHA-256 of the program, its length, the compressed length and the magic.
const TRAILER: u64 = 32 + 8 + 8 + 8;

fn cache() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let root = if cfg!(windows) {
        var("LOCALAPPDATA")?
    } else {
        var("XDG_CACHE_HOME").or_else(|| Some(var("HOME")?.join(".cache")))?
    };
    Some(root.join("mikasa").join("run"))
}

fn unpacked(me: &Path) -> Result<PathBuf, String> {
    let fail = |e: std::io::Error| e.to_string();
    let mut file = std::fs::File::open(me).map_err(fail)?;
    let end = file.seek(SeekFrom::End(0)).map_err(fail)?;
    let mut tail = [0u8; TRAILER as usize];
    let start = end.checked_sub(TRAILER).ok_or("no packed program")?;
    file.seek(SeekFrom::Start(start)).map_err(fail)?;
    file.read_exact(&mut tail).map_err(fail)?;
    if &tail[48..] != MAGIC {
        return Err("no packed program".into());
    }
    let word = |at: usize| u64::from_le_bytes(tail[at..at + 8].try_into().unwrap());
    let (length, packed) = (word(32), word(40));
    let tag: String = tail[..16].iter().map(|b| format!("{b:02x}")).collect();
    let folder = cache().ok_or("no user cache folder")?.join(tag);
    let program = folder.join(me.file_name().ok_or("no file name")?);
    if std::fs::metadata(&program).is_ok_and(|m| m.len() == length) {
        return Ok(program);
    }
    let from = start.checked_sub(packed).ok_or("damaged program")?;
    file.seek(SeekFrom::Start(from)).map_err(fail)?;
    let mut bytes = Vec::with_capacity(length as usize);
    xz2::read::XzDecoder::new(file.take(packed))
        .read_to_end(&mut bytes)
        .map_err(fail)?;
    if bytes.len() as u64 != length {
        return Err("damaged program".into());
    }
    std::fs::create_dir_all(&folder).map_err(fail)?;
    // Write beside and rename, so a second start never sees half a file.
    let partial = folder.join(format!("{}.part", std::process::id()));
    std::fs::write(&partial, bytes).map_err(fail)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&partial, std::fs::Permissions::from_mode(0o755)).map_err(fail)?;
    }
    if let Err(error) = std::fs::rename(&partial, &program) {
        let _ = std::fs::remove_file(&partial);
        if !program.is_file() {
            return Err(error.to_string());
        }
    }
    Ok(program)
}

fn main() {
    let status = std::env::current_exe()
        .map_err(|e| e.to_string())
        .and_then(|me| {
            let program = unpacked(&me)?;
            Command::new(program)
                .args(std::env::args_os().skip(1))
                .env("MIKASA_LAUNCHER", me)
                .status()
                .map_err(|e| e.to_string())
        });
    match status {
        Ok(status) => std::process::exit(status.code().unwrap_or(1)),
        Err(error) => {
            eprintln!("mikasa: cannot start this program: {error}");
            std::process::exit(1);
        }
    }
}
