//! The same on-disk KV format/locking implementation as ordinary VM/Rust.
//! Hosted services are trusted host operations, not a filesystem sandbox.
#[path = "../../../../std/kv_store.rs"]
#[allow(dead_code)]
mod store;

const INVALID: i64 = -3;
const FAILED: i64 = -5;
const MISSING: i64 = -2;
const SMALL: i64 = -6;

fn region(bank: &[u8], offset: i64, len: i64) -> Result<&[u8], i64> {
    let start = usize::try_from(offset).map_err(|_| INVALID)?;
    let len = usize::try_from(len).map_err(|_| INVALID)?;
    let end = start.checked_add(len).ok_or(INVALID)?;
    bank.get(start..end).ok_or(INVALID)
}

fn text(bank: &[u8], offset: i64, len: i64, max: usize) -> Result<&str, i64> {
    let bytes = region(bank, offset, len)?;
    if bytes.len() > max {
        return Err(INVALID);
    }
    std::str::from_utf8(bytes).map_err(|_| INVALID)
}

fn call(op: i64, [desc, size, out, capacity]: [i64; 4], bank: &mut [u8]) -> Result<i64, i64> {
    if size != 64 {
        return Err(INVALID);
    }
    let mut words = [0i64; 8];
    for (word, bytes) in words
        .iter_mut()
        .zip(region(bank, desc, size)?.chunks_exact(8))
    {
        *word = i64::from_le_bytes(bytes.try_into().map_err(|_| INVALID)?);
    }
    let [p, pn, k, kn, v, vn, e, en] = words;
    let path = text(bank, p, pn, 4096)?;
    let key = text(bank, k, kn, store::MAX_KEY)?;
    let value = text(bank, v, vn, store::MAX_VALUE)?;
    let expected = text(bank, e, en, store::MAX_VALUE)?;
    if path.is_empty() || path.contains('\0') || (key.is_empty() && op != 1534) {
        return Err(INVALID);
    }
    match op {
        1530 if vn == 0 && en == 0 => {
            // Validate output before touching the store; missing/short reads never write.
            region(bank, out, capacity)?;
            let result = store::get(path, key).map_err(|_| FAILED)?.ok_or(MISSING)?;
            if result.len() > capacity as usize {
                return Err(SMALL);
            }
            let at = usize::try_from(out).map_err(|_| INVALID)?;
            bank[at..at + result.len()].copy_from_slice(result.as_bytes());
            Ok(result.len() as i64)
        }
        1531 if en == 0 && out == 0 && capacity == 0 => {
            store::put(path, key, value).map_err(|_| FAILED)?;
            Ok(0)
        }
        1532 if vn == 0 && en == 0 && out == 0 && capacity == 0 => {
            let previous = store::delete(path, key).map_err(|_| FAILED)?;
            Ok(i64::from(previous.is_some()))
        }
        1533 if out == 0 && capacity == 0 => Ok(i64::from(
            store::compare_exchange(path, key, expected, value).map_err(|_| FAILED)?,
        )),
        1534 if vn == 0 && en == 0 && out == 0 && capacity == 0 => {
            store::count_prefix(path, key).map_err(|_| FAILED)
        }
        1535 if en == 0 && out == 0 && capacity == 0 => Ok(i64::from(
            store::put_if_absent(path, key, value).map_err(|_| FAILED)?,
        )),
        _ => Err(INVALID),
    }
}

pub(super) fn invoke(op: i64, args: [i64; 4], bank: &mut [u8]) -> i64 {
    call(op, args, bank).unwrap_or_else(|error| error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn native_kv_persist_cas_invalid_buffers_and_missing() {
        let dir = std::env::temp_dir().join(format!(
            "mikasa-kv-service-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let scratch = Scratch(dir);
        let path = scratch.0.join("test.db");
        let mut bank = vec![0x55; 8192];
        let desc = |path: &str, key: &str, value: &str, expected: &str, bank: &mut [u8]| {
            let mut cursor = 64usize;
            for (i, bytes) in [
                path.as_bytes(),
                key.as_bytes(),
                value.as_bytes(),
                expected.as_bytes(),
            ]
            .iter()
            .enumerate()
            {
                bank[i * 16..i * 16 + 8].copy_from_slice(&(cursor as i64).to_le_bytes());
                bank[i * 16 + 8..i * 16 + 16].copy_from_slice(&(bytes.len() as i64).to_le_bytes());
                bank[cursor..cursor + bytes.len()].copy_from_slice(bytes);
                cursor += bytes.len();
            }
        };
        let p = path.to_str().unwrap();
        desc(p, "key", "café", "", &mut bank);
        assert_eq!(invoke(1531, [0, 64, 0, 0], &mut bank), 0);
        assert_eq!(store::get(p, "key").unwrap().as_deref(), Some("café"));
        desc(p, "key", "wrong", "", &mut bank);
        assert_eq!(invoke(1535, [0, 64, 0, 0], &mut bank), 0);
        desc(p, "key2", "", "", &mut bank);
        assert_eq!(invoke(1535, [0, 64, 0, 0], &mut bank), 1);
        desc(p, "key", "", "", &mut bank);
        assert_eq!(invoke(1534, [0, 64, 0, 0], &mut bank), 2);
        desc(p, "", "", "", &mut bank);
        assert_eq!(invoke(1534, [0, 64, 0, 0], &mut bank), 2);
        desc(p, "key", "", "", &mut bank);
        assert_eq!(invoke(1530, [0, 64, 7000, 5], &mut bank), 5);
        assert_eq!(&bank[7000..7005], "café".as_bytes());
        let unchanged = bank.clone();
        assert_eq!(invoke(1530, [0, 64, 7000, 4], &mut bank), SMALL);
        assert_eq!(invoke(1530, [0, 64, 8191, 100], &mut bank), INVALID);
        assert!(bank == unchanged);
        desc(p, "key", "updated", "wrong", &mut bank);
        assert_eq!(invoke(1533, [0, 64, 0, 0], &mut bank), 0);
        desc(p, "key", "updated", "café", &mut bank);
        assert_eq!(invoke(1533, [0, 64, 0, 0], &mut bank), 1);
        assert_eq!(store::get(p, "key").unwrap().as_deref(), Some("updated"));
        desc(p, "key", "", "", &mut bank);
        assert_eq!(invoke(1532, [0, 64, 0, 0], &mut bank), 1);
        assert_eq!(invoke(1532, [0, 64, 0, 0], &mut bank), 0);
        assert_eq!(invoke(1530, [0, 64, 7000, 5], &mut bank), MISSING);
    }
}
