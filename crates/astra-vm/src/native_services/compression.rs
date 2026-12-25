//! Fast zlib and raw DEFLATE services, preserving the standalone zlib bank
//! boundary and status conventions. The old freestanding codec remains.
use crate::zlib_bytes::{decompress_into, CodecError};
use libdeflater::{CompressionLvl, Compressor};
use std::cell::RefCell;
use std::ops::Range;

// One reusable compressor per host thread. ZIP entries at the same level
// avoid repeated allocation. Changing level releases the previous state.
thread_local! {
    static COMPRESSOR: RefCell<Option<(i32, Compressor)>> = const { RefCell::new(None) };
    static SCRATCH: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}
fn compress_libdeflate(
    input: &[u8],
    level: i32,
    header: bool,
    out: &mut Vec<u8>,
) -> Result<usize, CodecError> {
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
        if out.len() < bound {
            out.resize(bound, 0);
        }
        let len = if header {
            compressor.zlib_compress(input, &mut out[..bound])
        } else {
            compressor.deflate_compress(input, &mut out[..bound])
        }
        .map_err(|_| CodecError::Invalid)?;
        Ok(len)
    })
}

// ZIP and other callers keep their existing density-oriented libdeflate
// output. Only the explicit speed profile (level 1) below makes an adaptive
// engine choice. All encoders produce the same standard wire format.
pub(super) fn compress(input: &[u8], level: i32, header: bool) -> Result<Vec<u8>, CodecError> {
    let mut out = Vec::new();
    let n = compress_libdeflate(input, level, header, &mut out)?;
    out.truncate(n);
    Ok(out)
}

// Probe three distributed windows. Only short-period, highly repetitive input
// with few novel four-byte groups in every window selects miniz; the complete
// input is still compressed normally. Random or mixed data retains libdeflate.
// Small inputs skip sampling. A hash hit must match all four bytes.
fn highly_repetitive(input: &[u8]) -> bool {
    const WINDOW: usize = 1024;
    if input.len() < 65536 {
        return false;
    }
    for start in [0, (input.len() - WINDOW) / 2, input.len() - WINDOW] {
        let mut slots = [None; 1024];
        let mut novel = 0;
        for chunk in input[start..start + WINDOW].chunks_exact(4) {
            let word = u32::from_le_bytes(chunk.try_into().unwrap());
            let mut slot = (word.wrapping_mul(0x9e3779b1) >> 22) as usize;
            loop {
                match slots[slot] {
                    Some(previous) if previous == word => break,
                    Some(_) => slot = (slot + 1) & 1023,
                    None => {
                        // Stop after 43 distinct groups. The table remains
                        // sparsely occupied, so probing is strictly bounded.
                        novel += 1;
                        if novel > WINDOW / 24 {
                            return false;
                        }
                        slots[slot] = Some(word);
                        break;
                    }
                }
            }
        }
    }
    true
}

pub(super) fn compress_fast_into(
    input: &[u8],
    level: i32,
    header: bool,
    capacity: usize,
    output: &mut Vec<u8>,
) -> Result<usize, CodecError> {
    if level == 1 && highly_repetitive(input) {
        let bytes = if header {
            miniz_oxide::deflate::compress_to_vec_zlib(input, 1)
        } else {
            miniz_oxide::deflate::compress_to_vec(input, 1)
        };
        if bytes.len() <= capacity {
            if output.len() < bytes.len() {
                output.resize(bytes.len(), 0);
            }
            output[..bytes.len()].copy_from_slice(&bytes);
            return Ok(bytes.len());
        }
        // Level-1 miniz can have less dense output. If the destination
        // is tight, retry the original libdeflate encoder before -2.
    }
    let n = compress_libdeflate(input, level, header, output)?;
    if n > capacity {
        Err(CodecError::TooSmall)
    } else {
        Ok(n)
    }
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
    // Both encoders validate into private reusable scratch. Neither malformed
    // streams nor insufficient capacity can change the destination bank.
    SCRATCH.with_borrow_mut(|scratch| {
        let result = match op {
            810 | 812 | 813 | 815 => {
                compress_fast_into(&bank[src], level as i32, header, dst.len(), scratch)
            }
            811 | 814 => decompress_into(&bank[src], dst.len(), header, scratch),
            _ => return Err("native compression: unknown operation".into()),
        };
        match result {
            Ok(n) if n <= dst.len() => {
                bank[dst.start..dst.start + n].copy_from_slice(&scratch[..n]);
                Ok(n as i64)
            }
            Ok(_) | Err(CodecError::TooSmall) => Ok(-2),
            Err(CodecError::Dictionary) => Ok(-3),
            Err(_) => Ok(-1),
        }
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_profile_is_conservative_and_tight_capacity_retries() {
        let repeated = b"zero\0 and high byte \xff JSON payload\n".repeat(4096);
        assert!(highly_repetitive(&repeated));
        let mut state = 0x9c37a211u32;
        let random: Vec<_> = (0..repeated.len())
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state as u8
            })
            .collect();
        assert!(!highly_repetitive(&random));
        for header in [true, false] {
            let dense = compress(&repeated, 1, header).unwrap();
            let mut scratch = Vec::new();
            let n = compress_fast_into(&repeated, 1, header, dense.len(), &mut scratch).unwrap();
            assert!(n <= dense.len());
            let mut decoded = Vec::new();
            let size =
                decompress_into(&scratch[..n], repeated.len(), header, &mut decoded).unwrap();
            assert_eq!(&decoded[..size], repeated);
        }
    }

    #[test]
    fn reused_scratch_never_changes_bank_on_error_and_resets_after_failure() {
        let raw = b"hello\0world\xff".repeat(190);
        let mut bank = vec![0xa5; 1 << 20];
        bank[..raw.len()].copy_from_slice(&raw);
        let packed_at = 16_384;
        let n = invoke(810, [0, raw.len() as i64, packed_at, 8192], &mut bank).unwrap();
        assert!(n > 0);
        let packed = bank[packed_at as usize..packed_at as usize + n as usize].to_vec();
        let dst = 900_000;
        let cap = raw.len() as i64;
        let span = dst as usize..(dst + cap) as usize;

        // Managed alias accepts the upper bank; raw ABI retains its old limit.
        assert_eq!(
            invoke(811, [packed_at, n, dst, cap], &mut bank).unwrap(),
            -4
        );
        assert_eq!(
            invoke(817, [packed_at, n, dst, cap], &mut bank).unwrap(),
            cap
        );
        assert_eq!(&bank[span.clone()], &raw);
        for (input, status, capacity) in [
            (packed.clone(), -2, cap - 1),
            ([packed.clone(), vec![7]].concat(), -1, cap),
            (
                {
                    let mut p = packed.clone();
                    *p.last_mut().unwrap() ^= 1;
                    p
                },
                -1,
                cap,
            ),
            (vec![0x78, 0x20, 0, 0, 0, 0, 0, 0], -3, cap),
        ] {
            bank[packed_at as usize..packed_at as usize + input.len()].copy_from_slice(&input);
            bank[span.clone()].fill(0xa5);
            assert_eq!(
                invoke(
                    817,
                    [packed_at, input.len() as i64, dst, capacity],
                    &mut bank
                )
                .unwrap(),
                status
            );
            assert!(bank[span.clone()].iter().all(|&b| b == 0xa5));
            // A malformed, truncated or excessive stream must not poison the
            // thread-local inflater or scratch used by the next call.
            bank[packed_at as usize..packed_at as usize + packed.len()].copy_from_slice(&packed);
            assert_eq!(
                invoke(817, [packed_at, n, dst, cap], &mut bank).unwrap(),
                cap
            );
            assert_eq!(&bank[span.clone()], &raw);
        }
        // A compress failure is equally atomic.
        bank[span.clone()].fill(0xa5);
        assert_eq!(
            invoke(816, [0, raw.len() as i64, dst, 1], &mut bank).unwrap(),
            -2
        );
        assert!(bank[span].iter().all(|&b| b == 0xa5));
    }
}
