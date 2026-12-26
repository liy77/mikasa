// Shared native implementation of the Mikasa kv module. Keep this std-only.
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAGIC: &[u8; 8] = b"MKA-KV\x01\0";
pub(crate) const MAX_DB: usize = 16 * 1024 * 1024;
pub(crate) const MAX_KEY: usize = 4096;
pub(crate) const MAX_VALUE: usize = 1024 * 1024;
pub(crate) const MAX_ENTRIES: usize = 100_000;
const LOCK_SUFFIX: &str = ".mikasa-kv.lock";
const TMP_MARKER: &str = ".mikasa-kv.tmp.";
static TEMP_ID: AtomicU64 = AtomicU64::new(0);
type Rows = BTreeMap<String, String>;

fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

fn valid_key(key: &str) -> io::Result<()> {
    if key.is_empty() || key.len() > MAX_KEY {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "kv key must contain 1 to 4096 UTF-8 bytes",
        ));
    }
    Ok(())
}

fn valid_value(value: &str) -> io::Result<()> {
    if value.len() > MAX_VALUE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "kv value exceeds 1 MiB",
        ));
    }
    Ok(())
}

fn suffix(path: &Path, tail: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(tail);
    name.into()
}

fn db_path(path: &str) -> io::Result<PathBuf> {
    let path = Path::new(path);
    let name = path
        .file_name()
        .and_then(|x| x.to_str())
        .filter(|x| !x.ends_with(LOCK_SUFFIX) && !x.contains(TMP_MARKER))
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "invalid kv database filename")
        })?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(parent.canonicalize()?.join(name))
}

fn regular_or_missing(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(()),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "kv requires a regular file, not a link or device",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn private_file() -> OpenOptions {
    #[allow(unused_mut)]
    let mut opts = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts
}

fn lock(path: &Path, exclusive: bool) -> io::Result<File> {
    let name = suffix(path, LOCK_SUFFIX);
    regular_or_missing(&name)?;
    let f = private_file()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(name)?;
    if exclusive {
        f.lock()?;
    } else {
        f.lock_shared()?;
    }
    Ok(f)
}

// Non-cryptographic integrity check over the versioned payload.
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    })
}

fn take<'a>(data: &mut &'a [u8], size: usize) -> io::Result<&'a [u8]> {
    let (front, rest) = data
        .split_at_checked(size)
        .ok_or_else(|| invalid("truncated kv record"))?;
    *data = rest;
    Ok(front)
}

fn read32(data: &mut &[u8]) -> io::Result<usize> {
    Ok(u32::from_le_bytes(take(data, 4)?.try_into().expect("4 bytes")) as usize)
}

fn decode(bytes: &[u8]) -> io::Result<Rows> {
    let (payload, sum) = bytes
        .split_at_checked(bytes.len().saturating_sub(8))
        .filter(|(_, sum)| sum.len() == 8)
        .ok_or_else(|| invalid("invalid kv header"))?;
    if checksum(payload).to_le_bytes() != sum {
        return Err(invalid("invalid kv checksum"));
    }
    let mut data = payload
        .strip_prefix(MAGIC)
        .ok_or_else(|| invalid("unknown kv format"))?;
    let count = read32(&mut data)?;
    if count > MAX_ENTRIES {
        return Err(invalid("too many kv records"));
    }
    let utf8 = |b| String::from_utf8(b).map_err(|_| invalid("invalid UTF-8 in kv record"));
    let mut rows = BTreeMap::new();
    for _ in 0..count {
        let kn = read32(&mut data)?;
        let vn = read32(&mut data)?;
        if kn == 0 || kn > MAX_KEY || vn > MAX_VALUE {
            return Err(invalid("invalid kv record size"));
        }
        let key = utf8(take(&mut data, kn)?.to_vec())?;
        let value = utf8(take(&mut data, vn)?.to_vec())?;
        if rows
            .last_key_value()
            .is_some_and(|(previous, _)| previous >= &key)
        {
            return Err(invalid("invalid kv key order"));
        }
        rows.insert(key, value);
    }
    if !data.is_empty() {
        return Err(invalid("trailing data in kv database"));
    }
    Ok(rows)
}

fn encode(rows: &Rows) -> io::Result<Vec<u8>> {
    if rows.len() > MAX_ENTRIES {
        return Err(invalid("too many kv records"));
    }
    let size = rows.iter().try_fold(MAGIC.len() + 4 + 8, |n, (k, v)| {
        n.checked_add(8 + k.len() + v.len())
            .filter(|x| *x <= MAX_DB)
            .ok_or_else(|| invalid("kv database exceeds 16 MiB"))
    })?;
    let mut buffer = Vec::with_capacity(size);
    buffer.extend(MAGIC);
    buffer.extend((rows.len() as u32).to_le_bytes());
    for (key, value) in rows {
        buffer.extend((key.len() as u32).to_le_bytes());
        buffer.extend((value.len() as u32).to_le_bytes());
        buffer.extend(key.as_bytes());
        buffer.extend(value.as_bytes());
    }
    buffer.extend(checksum(&buffer).to_le_bytes());
    Ok(buffer)
}

fn load(path: &Path) -> io::Result<Rows> {
    regular_or_missing(path)?;
    let file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Rows::new()),
        Err(err) => return Err(err),
    };
    let mut bytes = Vec::new();
    file.take(MAX_DB as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_DB {
        return Err(invalid("kv database exceeds 16 MiB"));
    }
    decode(&bytes)
}

fn persist(path: &Path, rows: &Rows) -> io::Result<()> {
    let bytes = encode(rows)?;
    for _ in 0..64 {
        let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let tmp = suffix(path, &format!("{TMP_MARKER}{}.{id}", std::process::id()));
        let mut file = match private_file().write(true).create_new(true).open(&tmp) {
            Ok(f) => f,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        };
        let written = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);
        let result = written.and_then(|()| fs::rename(&tmp, path));
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        } else {
            // The rename has committed; parent sync makes it persistent on
            // filesystems that support directory fsync. A sync error is an
            // ambiguous durability result, not a rollback.
            #[cfg(unix)]
            File::open(path.parent().expect("canonical parent"))?.sync_all()?;
        }
        return result;
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "kv could not create a unique snapshot",
    ))
}

fn operate<T>(
    path: &str,
    exclusive: bool,
    action: impl FnOnce(&Path, Rows) -> io::Result<T>,
) -> Result<T, String> {
    let result = (|| {
        let path = db_path(path)?;
        let _lock = lock(&path, exclusive)?;
        let rows = load(&path)?;
        action(&path, rows)
    })();
    result.map_err(|e: io::Error| format!("kv {path}: {e}"))
}

/// Read one UTF-8 value. An absent database or key is not an error.
pub fn get(path: &str, key: &str) -> Result<Option<String>, String> {
    valid_key(key).map_err(|e| e.to_string())?;
    operate(path, false, |_, mut rows| Ok(rows.remove(key)))
}

/// Insert or replace one key, returning its previous value.
pub fn put(path: &str, key: &str, value: &str) -> Result<Option<String>, String> {
    valid_key(key)
        .and_then(|()| valid_value(value))
        .map_err(|e| e.to_string())?;
    operate(path, true, |path, mut rows| {
        if rows.get(key).is_some_and(|old| old == value) {
            return Ok(Some(value.into()));
        }
        let previous = rows.insert(key.into(), value.into());
        persist(path, &rows)?;
        Ok(previous)
    })
}

/// Remove a key, returning its previous value.
pub fn delete(path: &str, key: &str) -> Result<Option<String>, String> {
    valid_key(key).map_err(|e| e.to_string())?;
    operate(path, true, |path, mut rows| {
        let previous = rows.remove(key);
        if previous.is_some() {
            persist(path, &rows)?;
        }
        Ok(previous)
    })
}

/// Atomically replace a key if its current value exactly matches expected.
pub fn compare_exchange(
    path: &str,
    key: &str,
    expected: &str,
    value: &str,
) -> Result<bool, String> {
    valid_key(key)
        .and_then(|()| valid_value(expected))
        .and_then(|()| valid_value(value))
        .map_err(|e| e.to_string())?;
    operate(path, true, |path, mut rows| {
        if rows.get(key).is_none_or(|old| old != expected) {
            return Ok(false);
        }
        if expected != value {
            rows.insert(key.into(), value.into());
            persist(path, &rows)?;
        }
        Ok(true)
    })
}

/// Atomically insert or replace a batch. Last occurrence of a key wins.
pub fn put_many(path: &str, entries: Vec<(String, String)>) -> Result<(), String> {
    if entries.len() > MAX_ENTRIES {
        return Err("too many kv batch entries".into());
    }
    let mut bytes = 0usize;
    for (key, value) in &entries {
        valid_key(key)
            .and_then(|()| valid_value(value))
            .map_err(|e| e.to_string())?;
        bytes = bytes
            .checked_add(8 + key.len() + value.len())
            .filter(|n| *n <= MAX_DB)
            .ok_or("kv batch exceeds 16 MiB")?;
    }
    if entries.is_empty() {
        return Ok(());
    }
    operate(path, true, |path, mut rows| {
        let mut changed = false;
        for (key, value) in entries {
            if rows.get(&key) != Some(&value) {
                rows.insert(key, value);
                changed = true;
            }
        }
        if changed {
            persist(path, &rows)?;
        }
        Ok(())
    })
}

/// Count keys with a UTF-8 prefix without cloning their values.
/// An empty prefix counts every key.
#[allow(dead_code)]
pub(crate) fn count_prefix(path: &str, prefix: &str) -> Result<i64, String> {
    if prefix.len() > MAX_KEY {
        return Err("kv prefix exceeds 4096 UTF-8 bytes".into());
    }
    operate(path, false, |_, rows| {
        Ok(rows
            .range(prefix.to_owned()..)
            .take_while(|(key, _)| key.starts_with(prefix))
            .count() as i64)
    })
}

/// Insert only if absent under the existing exclusive lock.
#[allow(dead_code)]
pub(crate) fn put_if_absent(path: &str, key: &str, value: &str) -> Result<bool, String> {
    valid_key(key)
        .and_then(|()| valid_value(value))
        .map_err(|e| e.to_string())?;
    operate(path, true, |path, mut rows| {
        if rows.contains_key(key) {
            return Ok(false);
        }
        rows.insert(key.into(), value.into());
        persist(path, &rows)?;
        Ok(true)
    })
}
