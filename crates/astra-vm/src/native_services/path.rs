//! Lexical UTF-8 paths, not filesystem access or a containment/security check.
#[path = "../../../../std/path_lexical.rs"]
mod shared_path;
use shared_path::{ENCODING, INVALID, LIMIT, TOO_LONG};
const TOO_SMALL: i64 = -6;

fn slice(bank: &[u8], offset: i64, len: i64) -> Result<&[u8], i64> {
    let start = usize::try_from(offset).map_err(|_| INVALID)?;
    let len = usize::try_from(len).map_err(|_| INVALID)?;
    if len > LIMIT {
        return Err(TOO_LONG);
    }
    let end = start.checked_add(len).ok_or(INVALID)?;
    bank.get(start..end).ok_or(INVALID)
}

fn text(bank: &[u8], offset: i64, len: i64) -> Result<&str, i64> {
    let bytes = slice(bank, offset, len)?;
    if bytes.contains(&0) {
        return Err(INVALID);
    }
    std::str::from_utf8(bytes).map_err(|_| ENCODING)
}

fn output(bank: &mut [u8], offset: i64, cap: i64, data: &str) -> Result<i64, i64> {
    if data.len() > LIMIT {
        return Err(TOO_LONG);
    }
    let start = usize::try_from(offset).map_err(|_| INVALID)?;
    let cap = usize::try_from(cap).map_err(|_| INVALID)?;
    let end = start.checked_add(cap).ok_or(INVALID)?;
    if end > bank.len() {
        return Err(INVALID);
    }
    if data.len() > cap {
        return Err(TOO_SMALL);
    }
    bank[start..start + data.len()].copy_from_slice(data.as_bytes());
    Ok(data.len() as i64)
}

fn operation(op: i64, [a, b, c, d]: [i64; 4], bank: &mut [u8]) -> Result<i64, i64> {
    let value = if op == 744 {
        if a != 0 || b != 0 {
            return Err(INVALID);
        }
        shared_path::separator().to_owned()
    } else if op == 741 {
        let desc = slice(bank, a, b)?;
        if desc.len() != 32 {
            return Err(INVALID);
        }
        let word = |i: usize| i64::from_le_bytes(desc[i * 8..i * 8 + 8].try_into().unwrap());
        let base = text(bank, word(0), word(1))?;
        let child = text(bank, word(2), word(3))?;
        shared_path::path_join(base, child)?
    } else {
        let value = text(bank, a, b)?;
        if matches!(op, 742 | 743) {
            if c != 0 || d != 0 {
                return Err(INVALID);
            }
            return Ok(i64::from(shared_path::path_predicate(op, value)?));
        }
        shared_path::path_text(op, value)?
    };
    output(bank, c, d, &value)
}

pub(super) fn invoke(op: i64, args: [i64; 4], bank: &mut [u8]) -> i64 {
    operation(op, args, bank).unwrap_or_else(|code| code)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_bad_text_and_does_not_touch_output_on_error() {
        let mut bank = [0u8; 64];
        bank[0] = 255;
        bank[40..].fill(17);
        assert_eq!(invoke(736, [0, 1, 40, 24], &mut bank), ENCODING);
        bank[0] = 0;
        assert_eq!(invoke(736, [0, 1, 40, 24], &mut bank), INVALID);
        bank[..3].copy_from_slice(b"abc");
        assert_eq!(invoke(736, [0, 3, 40, 2], &mut bank), TOO_SMALL);
        assert_eq!(invoke(736, [i64::MAX, 3, 40, 2], &mut bank), INVALID);
        assert_eq!(&bank[40..], &[17; 24]);
        assert_eq!(invoke(736, [0, 3, 40, 24], &mut bank), 3);
        assert_eq!(&bank[40..43], b"abc");
    }
}

pub(crate) use shared_path::PathBufState;

pub(super) fn pathbuf_invoke(
    state: &mut PathBufState,
    op: i64,
    [a, b, c, d]: [i64; 4],
    bank: &mut [u8],
) -> i64 {
    let result = (|| -> Result<i64, i64> {
        match op {
            1250 if c == 0 && d == 0 => state.create(text(bank, a, b)?),
            1251 if b == 0 && c == 0 && d == 0 => state.copy(a),
            1252 if b == 0 && c == 0 && d == 0 => state.close(a),
            1253 => output(bank, c, d, &state.text(a, b)?),
            1254 => state.mutate(a, d, text(bank, b, c)?),
            1255 if b == 0 && c == 0 && d == 0 => state.pop(a).map(i64::from),
            1256 => state.derived(a, d, text(bank, b, c)?),
            1257 => state.predicate(a, b, text(bank, c, d)?).map(i64::from),
            1258 if b == 0 && c == 0 && d == 0 => state.components(a),
            1259 => output(bank, c, d, &state.component(a, b)?),
            1260 if b == 0 && c == 0 && d == 0 => state.parent(a),
            1261 if b == 0 && c == 0 && d == 0 => state.clear(a),
            _ => Err(INVALID),
        }
    })();
    result.unwrap_or_else(|e| e)
}
