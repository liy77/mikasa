//! Fast zlib and raw DEFLATE services, preserving the standalone zlib bank
//! boundary and status conventions. The old freestanding codec remains.
use crate::zlib_bytes::{decompress, CodecError};
use libdeflater::{CompressionLvl, Compressor};
use std::cell::RefCell;
use std::ops::Range;

// One reusable compressor per host thread. ZIP entries at the same level
// avoid repeated allocation. Changing level releases the previous state.
thread_local! {
    static COMPRESSOR: RefCell<Option<(i32, Compressor)>> = const { RefCell::new(None) };
}
pub(super) fn compress(input: &[u8], level: i32, header: bool) -> Result<Vec<u8>, CodecError> {
    let level_config = CompressionLvl::new(level).map_err(|_| CodecError::Invalid)?;
    COMPRESSOR.with_borrow_mut(|slot| {
        if slot.as_ref().is_none_or(|(current, _)| *current != level) {
            *slot = None;
            *slot = Some((level, Compressor::new(level_config)));
        }
        let (_, compressor) = slot.as_mut().unwrap();
        let bound = if header {
            compressor.zlib_compress_bound(input.len())
        } else {
            compressor.deflate_compress_bound(input.len())
        };
        let mut out = vec![0; bound];
        let len = if header {
            compressor.zlib_compress(input, &mut out)
        } else {
            compressor.deflate_compress(input, &mut out)
        }
        .map_err(|_| CodecError::Invalid)?;
        out.truncate(len);
        Ok(out)
    })
}

const LIMIT: usize = 884736;
fn span(bank: &[u8], off: i64, len: i64, boundary: usize) -> Option<Range<usize>> {
    let start = usize::try_from(off).ok()?;
    let len = usize::try_from(len).ok()?;
    let end = start.checked_add(len)?;
    (end <= bank.len().min(boundary)).then_some(start..end)
}
pub(super) fn invoke(op: i64, args: [i64; 4], bank: &mut [u8]) -> Result<i64, String> {
    // Managed Buffer allocations live in the upper half of the byte bank
    // and may extend past the legacy scratch boundary. Internal aliases
    // 816..821 retain identical wire/status/range rules but accept the
    // complete bank. The friendly wrappers obtain offsets from checked
    // Buffer handles. The public raw-offset 810..815 ABI stays unchanged.
    let managed = matches!(op, 816..=821);
    let boundary = if managed { bank.len() } else { LIMIT };
    let op = if managed { op - 6 } else { op };
    let [a, b, c, d] = args;
    let (off, len, out, cap, level) = if matches!(op, 812 | 815) {
        // [src,len] two i64 words at descriptor; other args output/cap/level.
        let Some(desc) = span(bank, a, 16, boundary) else {
            return Ok(-4);
        };
        let desc = &bank[desc];
        (
            i64::from_le_bytes(desc[..8].try_into().unwrap()),
            i64::from_le_bytes(desc[8..].try_into().unwrap()),
            b,
            c,
            d,
        )
    } else {
        (a, b, c, d, 1)
    };
    if !(0..=12).contains(&level) {
        return Ok(-4);
    }
    let Some(src) = span(bank, off, len, boundary) else {
        return Ok(-4);
    };
    let Some(dst) = span(bank, out, cap, boundary) else {
        return Ok(-4);
    };
    if !src.is_empty() && !dst.is_empty() && src.start < dst.end && dst.start < src.end {
        return Ok(-4);
    }
    let header = matches!(op, 810..=812);
    let result = match op {
        810 | 812 | 813 | 815 => compress(&bank[src], level as i32, header),
        811 | 814 => decompress(&bank[src], dst.len(), header),
        _ => return Err("native compression: unknown operation".into()),
    };
    match result {
        Ok(bytes) if bytes.len() <= dst.len() => {
            bank[dst.start..dst.start + bytes.len()].copy_from_slice(&bytes);
            Ok(bytes.len() as i64)
        }
        Ok(_) | Err(CodecError::TooSmall) => Ok(-2),
        Err(CodecError::Dictionary) => Ok(-3),
        Err(_) => Ok(-1),
    }
}
