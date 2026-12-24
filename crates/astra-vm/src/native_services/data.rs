//! Binary data APIs, using existing audited cryptographic and compression crates.
#![forbid(unsafe_code)]
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256, Sha512};
use std::ops::Range;

const TOO_SMALL: i64 = -6;
const BAD_DATA: i64 = -3;
const FAILED: i64 = -1;

fn range(bank: &[u8], offset: i64, length: i64) -> Result<Range<usize>, String> {
    let offset = usize::try_from(offset).map_err(|_| "native data: invalid offset")?;
    let length = usize::try_from(length).map_err(|_| "native data: invalid length")?;
    let end = offset
        .checked_add(length)
        .filter(|&end| end <= bank.len())
        .ok_or("native data: out of bounds")?;
    Ok(offset..end)
}

fn write(bank: &mut [u8], dest: Range<usize>, output: &[u8]) -> i64 {
    if output.len() > dest.len() {
        return TOO_SMALL;
    }
    bank[dest.start..dest.start + output.len()].copy_from_slice(output);
    output.len() as i64
}

fn unhex(bytes: &[u8]) -> Option<Vec<u8>> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let digit = |n| match n {
        b'0'..=b'9' => Some(n - b'0'),
        b'a'..=b'f' => Some(n - b'a' + 10),
        b'A'..=b'F' => Some(n - b'A' + 10),
        _ => None,
    };
    bytes
        .chunks_exact(2)
        .map(|pair| Some((digit(pair[0])? << 4) | digit(pair[1])?))
        .collect()
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
fn base64_encode(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        out.push(BASE64[(a >> 2) as usize]);
        out.push(BASE64[((a & 3) << 4 | b >> 4) as usize]);
        out.push(if chunk.len() > 1 {
            BASE64[((b & 15) << 2 | c >> 6) as usize]
        } else {
            b'='
        });
        out.push(if chunk.len() > 2 {
            BASE64[(c & 63) as usize]
        } else {
            b'='
        });
    }
    out
}
fn base64_decode(input: &[u8]) -> Option<Vec<u8>> {
    if !input.len().is_multiple_of(4) {
        return None;
    }
    let digit = |b| BASE64.iter().position(|&value| value == b).map(|n| n as u8);
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let groups = input.chunks_exact(4);
    let count = groups.len();
    for (i, ch) in groups.enumerate() {
        let a = digit(ch[0])?;
        let b = digit(ch[1])?;
        out.push(a << 2 | b >> 4);
        if ch[2] == b'=' {
            if i + 1 != count || ch[3] != b'=' || b & 15 != 0 {
                return None;
            }
            continue;
        }
        let c = digit(ch[2])?;
        out.push(b << 4 | c >> 2);
        if ch[3] == b'=' {
            if i + 1 != count || c & 3 != 0 {
                return None;
            }
            continue;
        }
        let d = digit(ch[3])?;
        out.push(c << 6 | d);
    }
    Some(out)
}

/// Four ranges use [input offset, input len, output offset, output capacity].
/// Random uses [output offset, len, 0, 0]; HMAC uses an input descriptor of
/// four little-endian i64 words [key offset,key len,message offset,message len].
pub(super) fn invoke(op: i64, args: [i64; 4], bank: &mut [u8]) -> Result<i64, String> {
    if op == 502 {
        if args[2] != 0 || args[3] != 0 {
            return Ok(BAD_DATA);
        }
        let dest = range(bank, args[0], args[1])?;
        return match aws_lc_rs::rand::fill(&mut bank[dest.clone()]) {
            Ok(()) => Ok(dest.len() as i64),
            Err(_) => {
                bank[dest].fill(0);
                Ok(FAILED)
            }
        };
    }
    let src = range(bank, args[0], args[1])?;
    let dest = range(bank, args[2], args[3])?;
    let input = &bank[src];
    let output = match op {
        500 => Sha256::digest(input).to_vec(),
        501 => Sha512::digest(input).to_vec(),
        503 => {
            if input.len() != 32 {
                return Ok(BAD_DATA);
            }
            let mut n = [0i64; 4];
            for (v, chunk) in n.iter_mut().zip(input.chunks_exact(8)) {
                *v = i64::from_le_bytes(chunk.try_into().expect("eight-byte descriptor slot"));
            }
            let key = &bank[range(bank, n[0], n[1])?];
            let msg = &bank[range(bank, n[2], n[3])?];
            let mut mac =
                Hmac::<Sha256>::new_from_slice(key).map_err(|_| "native data: invalid HMAC key")?;
            mac.update(msg);
            mac.finalize().into_bytes().to_vec()
        }
        504 => {
            if input.len() > dest.len() / 2 {
                return Ok(TOO_SMALL);
            }
            let hex = b"0123456789abcdef";
            input
                .iter()
                .flat_map(|v| [hex[(v >> 4) as usize], hex[(v & 15) as usize]])
                .collect()
        }
        505 => match unhex(input) {
            Some(v) => v,
            None => return Ok(BAD_DATA),
        },
        506 => {
            if input.len().div_ceil(3) * 4 > dest.len() {
                return Ok(TOO_SMALL);
            }
            base64_encode(input)
        }
        507 => match base64_decode(input) {
            Some(v) => v,
            None => return Ok(BAD_DATA),
        },
        508 => match crate::zlib_bytes::zlib_compress_bytes(input.to_vec()) {
            Ok(v) => v,
            Err(_) => return Ok(BAD_DATA),
        },
        509 => match crate::zlib_bytes::zlib_decompress_bytes(input.to_vec(), dest.len() as i64) {
            Ok(v) => v,
            Err(e) if e.contains("limit exceeded") => return Ok(TOO_SMALL),
            Err(_) => return Ok(BAD_DATA),
        },
        _ => return Err("native data: unknown operation".into()),
    };
    Ok(write(bank, dest, &output))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_vectors_and_invalid_input() {
        let mut bank = vec![0; 1024];
        bank[..3].copy_from_slice(b"abc");
        assert_eq!(invoke(500, [0, 3, 16, 32], &mut bank).unwrap(), 32);
        assert_eq!(invoke(504, [16, 32, 64, 64], &mut bank).unwrap(), 64);
        assert_eq!(
            &bank[64..128],
            b"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(invoke(506, [0, 3, 200, 4], &mut bank).unwrap(), 4);
        assert_eq!(&bank[200..204], b"YWJj");
        assert_eq!(invoke(507, [200, 4, 204, 3], &mut bank).unwrap(), 3);
        assert_eq!(&bank[204..207], b"abc");
        assert_eq!(invoke(508, [0, 3, 300, 80], &mut bank).unwrap(), 11);
        assert_eq!(invoke(509, [300, 11, 400, 3], &mut bank).unwrap(), 3);
        assert_eq!(&bank[400..403], b"abc");
        assert_eq!(
            invoke(509, [300, 11, 400, 2], &mut bank).unwrap(),
            TOO_SMALL
        );
        bank[500..504].copy_from_slice(b"YR==");
        assert_eq!(invoke(507, [500, 4, 204, 3], &mut bank).unwrap(), BAD_DATA);
        assert_eq!(&bank[204..207], b"abc");
        assert_eq!(invoke(502, [800, 32, 0, 0], &mut bank).unwrap(), 32);
        assert!(bank[800..832].iter().any(|&n| n != 0));
        assert!(invoke(500, [i64::MAX, 1, 0, 32], &mut bank).is_err());
    }
    #[test]
    fn overlapping_dest_is_safe_and_codecs_are_strict() {
        for len in 0..256 {
            let raw: Vec<u8> = (0..len).map(|n| n as u8).collect();
            assert_eq!(base64_decode(&base64_encode(&raw)), Some(raw));
        }
        for bad in [
            b"AA=A".as_slice(),
            b"A===",
            b"AA==AAAA",
            b"AB==",
            b"AAA",
            b"AAA\n",
        ] {
            assert!(base64_decode(bad).is_none());
        }
        let mut bank = b"abc________".to_vec();
        assert_eq!(invoke(504, [0, 3, 1, 6], &mut bank).unwrap(), 6);
        assert_eq!(&bank[1..7], b"616263");
        assert_eq!(invoke(505, [1, 6, 1, 3], &mut bank).unwrap(), 3);
        assert_eq!(&bank[1..4], b"abc");
    }
}
