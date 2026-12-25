// Portable binary zlib codec shared by the VM and the generated Rust library.
// The freestanding Astra native codec is implemented separately in Mikasa.
mod codec {
    #![forbid(unsafe_code)]

    use miniz_oxide::deflate::compress_to_vec_zlib;
    use std::cell::RefCell;
    use zlib_rs::{Inflate, InflateError, InflateFlush, Status};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum CodecError {
        Invalid,
        TooSmall,
        Dictionary,
        Trailing,
    }

    // Inflate state is private to this host thread. Reset on every call,
    // including after failed/truncated input, to retain only the allocation.
    thread_local! {
        static INFLATER: RefCell<Option<Inflate>> = const { RefCell::new(None) };
    }

    /// Decode exactly one complete frame into a reusable private scratch
    /// vector. The caller only consumes 0..written after success. One spare
    /// byte distinguishes exact capacity from overflow (including empty output).
    pub(crate) fn decompress_into(
        input: &[u8],
        limit: usize,
        header: bool,
        out: &mut Vec<u8>,
    ) -> Result<usize, CodecError> {
        let capacity = limit.checked_add(1).ok_or(CodecError::TooSmall)?;
        let initial = capacity.min(out.len().max(input.len().saturating_mul(2).max(64)));
        out.resize(initial, 0);
        INFLATER.with_borrow_mut(|slot| {
            let state = if let Some(state) = slot {
                state.reset(header);
                state
            } else {
                slot.insert(Inflate::new(header, 15))
            };
            loop {
                let from = state.total_in() as usize;
                let to = state.total_out() as usize;
                let status = state.decompress(&input[from..], &mut out[to..], InflateFlush::Finish);
                let consumed = state.total_in() as usize;
                let written = state.total_out() as usize;
                if written > limit {
                    return Err(CodecError::TooSmall);
                }
                match status {
                    Ok(Status::StreamEnd) if consumed == input.len() => return Ok(written),
                    Ok(Status::StreamEnd) => return Err(CodecError::Trailing),
                    Err(InflateError::NeedDict { .. }) => return Err(CodecError::Dictionary),
                    Err(_) => return Err(CodecError::Invalid),
                    Ok(_) if written == out.len() && out.len() < capacity => {
                        out.resize(out.len().saturating_mul(2).min(capacity), 0);
                    }
                    Ok(_) if written == out.len() => return Err(CodecError::TooSmall),
                    Ok(_) if consumed > from || written > to => continue,
                    Ok(_) => return Err(CodecError::Invalid),
                }
            }
        })
    }

    pub(crate) fn decompress(
        input: &[u8],
        limit: usize,
        header: bool,
    ) -> Result<Vec<u8>, CodecError> {
        let mut out = Vec::new();
        let n = decompress_into(input, limit, header, &mut out)?;
        out.truncate(n);
        Ok(out)
    }

    pub(crate) const RAW_LIMIT: usize = 1 << 20;
    // Enough room for the zlib overhead of incompressible RAW_LIMIT-byte data.
    pub(crate) const ENCODED_LIMIT: usize = RAW_LIMIT + (1 << 16);
    // The interpreter materializes one Value per returned byte. Bound the
    // portable API more tightly than the inflater's allocation alone.
    const OUTPUT_LIMIT: usize = 2 << 20;

    pub fn zlib_compress_bytes(input: Vec<u8>) -> Result<Vec<u8>, String> {
        if input.len() > RAW_LIMIT {
            return Err("zlib_bytes: compression input exceeds 1048576 bytes".into());
        }
        // Keep the established level-1 encoder: it outperformed other
        // one-shot engines on several measured corpora.
        Ok(compress_to_vec_zlib(&input, 1))
    }

    pub fn zlib_decompress_bytes(input: Vec<u8>, max_output: i64) -> Result<Vec<u8>, String> {
        if input.len() > ENCODED_LIMIT {
            return Err("zlib_bytes: compressed input exceeds 1114112 bytes".into());
        }
        let limit = usize::try_from(max_output)
            .ok()
            .filter(|&limit| limit <= OUTPUT_LIMIT)
            .ok_or("zlib_bytes: output limit must be 0..=2097152")?;
        decompress(&input, limit, true).map_err(|e| match e {
            CodecError::TooSmall => "zlib_bytes: output limit exceeded".into(),
            CodecError::Trailing => "zlib_bytes: trailing input after zlib stream".into(),
            _ => "zlib_bytes: invalid or truncated zlib stream".into(),
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn bounded_growing_decoder_checks_the_entire_frame() {
            let raw = b"zero\0 and high byte \xff\n".repeat(16_384);
            let encoded = zlib_compress_bytes(raw.clone()).unwrap();
            assert!(encoded.len() < raw.len() / 64);
            let size = raw.len() as i64;
            assert_eq!(zlib_decompress_bytes(encoded.clone(), size).unwrap(), raw);
            assert!(zlib_decompress_bytes(encoded.clone(), size - 1).is_err());
            let mut trailing = encoded.clone();
            trailing.extend(encoded);
            assert!(zlib_decompress_bytes(trailing, size)
                .unwrap_err()
                .contains("trailing input"));
        }

        #[test]
        fn enforces_input_limits_and_accepts_maximal_compressed_input() {
            let mut state = 0xe4a307d3u32;
            let raw: Vec<_> = (0..RAW_LIMIT)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    state as u8
                })
                .collect();
            let encoded = zlib_compress_bytes(raw.clone()).unwrap();
            assert!(encoded.len() <= ENCODED_LIMIT);
            assert_eq!(
                zlib_decompress_bytes(encoded, RAW_LIMIT as i64).unwrap(),
                raw
            );
            assert!(zlib_compress_bytes(vec![0; RAW_LIMIT + 1]).is_err());
            assert!(zlib_decompress_bytes(vec![0; ENCODED_LIMIT + 1], 0).is_err());
        }
    }
}

pub(crate) use codec::{decompress, decompress_into, CodecError, ENCODED_LIMIT, RAW_LIMIT};
pub use codec::{zlib_compress_bytes, zlib_decompress_bytes};
