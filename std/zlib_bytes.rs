// Portable binary zlib codec shared by the VM and the generated Rust library.
// The freestanding Astra native codec is implemented separately in Mikasa.
mod codec {
    #![forbid(unsafe_code)]

    use miniz_oxide::{
        deflate::compress_to_vec_zlib,
        inflate::{
            core::{
                decompress,
                inflate_flags::{
                    TINFL_FLAG_PARSE_ZLIB_HEADER, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
                },
                DecompressorOxide,
            },
            TINFLStatus,
        },
    };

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
        // Space for one extra byte distinguishes an exact-size result from
        // overflow and lets miniz verify the trailer for an empty output.
        let capacity = limit + 1;
        let mut output = vec![0; capacity.min(input.len().saturating_mul(2).max(64))];
        let mut state = DecompressorOxide::new();
        let (mut from, mut to) = (0usize, 0usize);
        loop {
            let (status, read, written) = decompress(
                &mut state,
                &input[from..],
                &mut output,
                to,
                TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
            );
            from += read;
            to += written;
            if to > limit {
                return Err("zlib_bytes: output limit exceeded".into());
            }
            match status {
                TINFLStatus::Done if from == input.len() => {
                    output.truncate(to);
                    return Ok(output);
                }
                TINFLStatus::Done => {
                    return Err("zlib_bytes: trailing input after zlib stream".into())
                }
                TINFLStatus::HasMoreOutput if output.len() < capacity => {
                    output.resize((output.len() * 2).min(capacity), 0);
                }
                TINFLStatus::HasMoreOutput => {
                    return Err("zlib_bytes: output limit exceeded".into())
                }
                _ => return Err("zlib_bytes: invalid or truncated zlib stream".into()),
            }
        }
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

pub use codec::{zlib_compress_bytes, zlib_decompress_bytes};
pub(crate) use codec::{ENCODED_LIMIT, RAW_LIMIT};
