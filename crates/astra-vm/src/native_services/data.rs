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
        .as_chunks::<2>()
        .0
        .iter()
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
    let (groups, _) = input.as_chunks::<4>();
    let count = groups.len();
    for (i, ch) in groups.iter().enumerate() {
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

/// Reads `N` little-endian (offset, length) pairs from a descriptor and returns
/// the referenced bank slices as owned copies.
fn descriptor<const N: usize>(bank: &[u8], input: &[u8]) -> Result<Option<[Vec<u8>; N]>, String> {
    if input.len() != N * 16 {
        return Ok(None);
    }
    let words: Vec<i64> = input
        .as_chunks::<8>()
        .0
        .iter()
        .map(|w| i64::from_le_bytes(*w))
        .collect();
    let mut out: [Vec<u8>; N] = std::array::from_fn(|_| Vec::new());
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = bank[range(bank, words[i * 2], words[i * 2 + 1])?].to_vec();
    }
    Ok(Some(out))
}

/// AES-256 in IGE mode (MTProto): `iv` is 32 bytes, `data` whole 16-byte blocks.
fn aes_ige(encrypt: bool, key: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    use aws_lc_rs::cipher::{DecryptingKey, EncryptingKey, UnboundCipherKey, AES_256};
    if key.len() != 32 || iv.len() != 32 || !data.len().is_multiple_of(16) {
        return None;
    }
    let enc = EncryptingKey::ecb(UnboundCipherKey::new(&AES_256, key).ok()?).ok()?;
    let dec = DecryptingKey::ecb(UnboundCipherKey::new(&AES_256, key).ok()?).ok()?;
    let (mut x, mut y) = (iv[..16].to_vec(), iv[16..].to_vec());
    let mut out = Vec::with_capacity(data.len());
    for block in data.chunks(16) {
        let mut b: Vec<u8> = if encrypt {
            block.iter().zip(&x).map(|(a, b)| a ^ b).collect()
        } else {
            block.iter().zip(&y).map(|(a, b)| a ^ b).collect()
        };
        if encrypt {
            enc.encrypt(&mut b).ok()?;
            let c: Vec<u8> = b.iter().zip(&y).map(|(a, b)| a ^ b).collect();
            (x, y) = (c.clone(), block.to_vec());
            out.extend_from_slice(&c);
        } else {
            dec.decrypt(&mut b, aws_lc_rs::cipher::DecryptionContext::None)
                .ok()?;
            let p: Vec<u8> = b.iter().zip(&x).map(|(a, b)| a ^ b).collect();
            (x, y) = (block.to_vec(), p.clone());
            out.extend_from_slice(&p);
        }
    }
    Some(out)
}

/// AES-256 in CTR mode: `iv` is the 16-byte initial counter block, incremented
/// as a big-endian 128-bit integer. Encryption and decryption are the same.
fn aes_ctr(key: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    use aws_lc_rs::cipher::{EncryptingKey, UnboundCipherKey, AES_256};
    if key.len() != 32 || iv.len() != 16 {
        return None;
    }
    let enc = EncryptingKey::ecb(UnboundCipherKey::new(&AES_256, key).ok()?).ok()?;
    let mut counter: [u8; 16] = iv.try_into().ok()?;
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(16) {
        let mut block = counter.to_vec();
        enc.encrypt(&mut block).ok()?;
        out.extend(chunk.iter().zip(&block).map(|(a, b)| a ^ b));
        for byte in counter.iter_mut().rev() {
            *byte = byte.wrapping_add(1);
            if *byte != 0 {
                break;
            }
        }
    }
    Some(out)
}

/// AES-256-CBC with PKCS#7 padding (Signal messages, WhatsApp media): `iv` is
/// 16 bytes. Decryption fails on a bad length or bad padding.
fn aes_cbc(encrypt: bool, key: &[u8], iv: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    use aws_lc_rs::cipher::{
        DecryptionContext, EncryptionContext, PaddedBlockDecryptingKey, PaddedBlockEncryptingKey,
        UnboundCipherKey, AES_256,
    };
    let iv: [u8; 16] = iv.try_into().ok()?;
    let unbound = UnboundCipherKey::new(&AES_256, key).ok()?;
    let mut out = data.to_vec();
    if encrypt {
        let k = PaddedBlockEncryptingKey::cbc_pkcs7(unbound).ok()?;
        k.less_safe_encrypt(&mut out, EncryptionContext::Iv128(iv.into()))
            .ok()?;
        return Some(out);
    }
    if data.is_empty() || !data.len().is_multiple_of(16) {
        return None;
    }
    let k = PaddedBlockDecryptingKey::cbc_pkcs7(unbound).ok()?;
    let n = k
        .decrypt(&mut out, DecryptionContext::Iv128(iv.into()))
        .ok()?
        .len();
    out.truncate(n);
    Some(out)
}

/// How many bytes of the HMAC-SHA256 close a sealed file.
const FILE_MAC: usize = 10;
const FILE_CHUNK: usize = 256 * 1024;

fn file_path(bytes: &[u8]) -> Option<&std::path::Path> {
    let text = std::str::from_utf8(bytes).ok()?;
    (!text.is_empty() && !text.contains('\0')).then(|| std::path::Path::new(text))
}

/// Fills `buffer` from `source` until it is full or the source ends.
fn read_full(source: &mut impl std::io::Read, buffer: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buffer.len() {
        match source.read(&mut buffer[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// Writes `target` through a neighbour file that takes its name only when the
/// whole work succeeded, so a failure leaves nothing half done.
fn write_whole<T>(
    target: &std::path::Path,
    work: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> Option<T>,
) -> Option<T> {
    use std::io::Write;
    let mut name = target.file_name()?.to_owned();
    name.push(format!(".{}.part", std::process::id()));
    let part = target.with_file_name(name);
    let done = (|| {
        let mut out = std::io::BufWriter::new(std::fs::File::create(&part).ok()?);
        let value = work(&mut out)?;
        out.flush().ok()?;
        drop(out);
        std::fs::rename(&part, target).ok()?;
        Some(value)
    })();
    if done.is_none() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// AES-256-CBC of a whole file followed by the first bytes of
/// HMAC-SHA256(iv || ciphertext), a piece at a time so its size does not matter.
/// Returns SHA-256 of the plain file and of the sealed one.
fn seal_file(
    key: &[u8],
    iv: &[u8],
    mac_key: &[u8],
    source: &std::path::Path,
    target: &std::path::Path,
) -> Option<Vec<u8>> {
    use aws_lc_rs::cipher::{EncryptionContext, StreamingEncryptingKey, UnboundCipherKey, AES_256};
    use std::io::Write;
    let iv: [u8; 16] = iv.try_into().ok()?;
    let unbound = UnboundCipherKey::new(&AES_256, key).ok()?;
    let mut cipher =
        StreamingEncryptingKey::less_safe_cbc_pkcs7(unbound, EncryptionContext::Iv128(iv.into()))
            .ok()?;
    let mut mac = Hmac::<Sha256>::new_from_slice(mac_key).ok()?;
    mac.update(&iv);
    let mut input = std::fs::File::open(source).ok()?;
    write_whole(target, |out| {
        let (mut plain_sum, mut sealed_sum) = (Sha256::new(), Sha256::new());
        let mut plain = vec![0u8; FILE_CHUNK];
        let mut sealed = vec![0u8; FILE_CHUNK + 16];
        loop {
            let n = read_full(&mut input, &mut plain).ok()?;
            plain_sum.update(&plain[..n]);
            let update = cipher.update(&plain[..n], &mut sealed).ok()?;
            let ready = update.written();
            mac.update(ready);
            sealed_sum.update(ready);
            out.write_all(ready).ok()?;
            if n < plain.len() {
                break;
            }
        }
        let (_, last) = cipher.finish(&mut sealed).ok()?;
        let last = last.written();
        mac.update(last);
        sealed_sum.update(last);
        out.write_all(last).ok()?;
        let tag = mac.finalize().into_bytes();
        sealed_sum.update(&tag[..FILE_MAC]);
        out.write_all(&tag[..FILE_MAC]).ok()?;
        let mut sums = plain_sum.finalize().to_vec();
        sums.extend(sealed_sum.finalize());
        Some(sums)
    })
}

/// Opens what `seal_file` made. The target appears only if the whole file is
/// authentic. Returns SHA-256 of the plain file.
fn open_file(
    key: &[u8],
    iv: &[u8],
    mac_key: &[u8],
    source: &std::path::Path,
    target: &std::path::Path,
) -> Option<Vec<u8>> {
    use aws_lc_rs::cipher::{DecryptionContext, StreamingDecryptingKey, UnboundCipherKey, AES_256};
    use std::io::{Read, Write};
    let iv: [u8; 16] = iv.try_into().ok()?;
    let file = std::fs::File::open(source).ok()?;
    let body = file.metadata().ok()?.len().checked_sub(FILE_MAC as u64)?;
    if body == 0 || !body.is_multiple_of(16) {
        return None;
    }
    let unbound = UnboundCipherKey::new(&AES_256, key).ok()?;
    let mut cipher =
        StreamingDecryptingKey::cbc_pkcs7(unbound, DecryptionContext::Iv128(iv.into())).ok()?;
    let mut mac = Hmac::<Sha256>::new_from_slice(mac_key).ok()?;
    mac.update(&iv);
    let mut input = file.take(body);
    write_whole(target, |out| {
        let mut sum = Sha256::new();
        let mut sealed = vec![0u8; FILE_CHUNK];
        let mut plain = vec![0u8; FILE_CHUNK + 16];
        let mut seen = 0u64;
        loop {
            let n = read_full(&mut input, &mut sealed).ok()?;
            seen += n as u64;
            mac.update(&sealed[..n]);
            let update = cipher.update(&sealed[..n], &mut plain).ok()?;
            sum.update(update.written());
            out.write_all(update.written()).ok()?;
            if n < sealed.len() {
                break;
            }
        }
        if seen != body {
            return None;
        }
        let mut tag = [0u8; FILE_MAC];
        input.get_mut().read_exact(&mut tag).ok()?;
        mac.verify_truncated_left(&tag).ok()?;
        let last = cipher.finish(&mut plain).ok()?;
        sum.update(last.written());
        out.write_all(last.written()).ok()?;
        Some(sum.finalize().to_vec())
    })
}

/// A zlib stream that was read in part: the next piece goes on from here.
struct Inflating {
    input: Vec<u8>,
    state: Box<miniz_oxide::inflate::stream::InflateState>,
    at: usize,
    /// Output bytes handed out or skipped, and those inflated beyond them.
    given: usize,
    rest: Vec<u8>,
    done: bool,
}

impl Inflating {
    fn new(input: Vec<u8>) -> Self {
        use miniz_oxide::{inflate::stream::InflateState, DataFormat};
        let state = InflateState::new_boxed(DataFormat::Zlib);
        Self {
            input,
            state,
            at: 0,
            given: 0,
            rest: Vec::new(),
            done: false,
        }
    }

    /// Output bytes `skip..skip + cap`; `skip` is not before what was given already.
    fn piece(&mut self, skip: usize, cap: usize) -> Result<Vec<u8>, i64> {
        use miniz_oxide::{inflate::stream::inflate, MZFlush, MZStatus};
        let mut out = Vec::with_capacity(cap.min(1 << 20));
        let mut scratch = vec![0u8; 65536];
        loop {
            let jump = (skip - self.given.min(skip)).min(self.rest.len());
            let take = (self.rest.len() - jump).min(cap - out.len());
            out.extend_from_slice(&self.rest[jump..jump + take]);
            self.rest.drain(..jump + take);
            self.given += jump + take;
            if out.len() == cap || self.done {
                return Ok(out);
            }
            let r = inflate(
                &mut self.state,
                &self.input[self.at..],
                &mut scratch,
                MZFlush::None,
            );
            self.at += r.bytes_consumed;
            self.rest.extend_from_slice(&scratch[..r.bytes_written]);
            match r.status {
                Ok(MZStatus::StreamEnd) => self.done = true,
                Ok(_) if r.bytes_written == 0 && r.bytes_consumed == 0 => return Err(BAD_DATA),
                Ok(_) => {}
                Err(_) => return Err(BAD_DATA),
            }
        }
    }
}

/// Inflates zlib `input` and keeps only output bytes `skip..skip + cap`, so a
/// result larger than the Buffer pool can be read in pieces. Empty past the end.
/// Pieces read one after the other cost one pass over the input, not one each.
fn zlib_range(input: Vec<u8>, skip: usize, cap: usize) -> Result<Vec<u8>, i64> {
    thread_local!(static LAST: std::cell::RefCell<Option<Inflating>> = const { std::cell::RefCell::new(None) });
    let kept = LAST.with(|l| l.borrow_mut().take());
    let mut stream = match kept {
        Some(s) if s.given <= skip && s.input == input => s,
        _ => Inflating::new(input),
    };
    let out = stream.piece(skip, cap)?;
    // A short piece is the last one: nothing stays in memory after it.
    if out.len() == cap && cap > 0 {
        LAST.with(|l| *l.borrow_mut() = Some(stream));
    }
    Ok(out)
}

/// `base^exp mod m` on big-endian unsigned integers with an odd modulus
/// (RSA and Diffie-Hellman). Montgomery multiplication over 32-bit limbs;
/// the result is left-padded to the modulus length.
fn modpow(base: &[u8], exp: &[u8], m: &[u8]) -> Option<Vec<u8>> {
    let m_start = m.iter().position(|&b| b != 0)?;
    let m = &m[m_start..];
    if m.last()? & 1 == 0 || m.len() > 1024 {
        return None;
    }
    let limbs = |bytes: &[u8], n: usize| -> Vec<u32> {
        let mut out = vec![0u32; n];
        for (i, &b) in bytes.iter().rev().enumerate() {
            out[i / 4] |= u32::from(b) << (8 * (i % 4));
        }
        out
    };
    let s = m.len().div_ceil(4);
    let n = limbs(m, s);
    let geq = |a: &[u32]| -> bool {
        for i in (0..s).rev() {
            if a[i] != n[i] {
                return a[i] > n[i];
            }
        }
        true
    };
    let sub = |a: &mut [u32]| {
        let mut borrow = 0i64;
        for i in 0..s {
            let v = i64::from(a[i]) - i64::from(n[i]) - borrow;
            a[i] = v as u32;
            borrow = i64::from(v < 0);
        }
    };
    // r = 2r + bit (mod n), r < n
    let shift_in = |r: &mut Vec<u32>, bit: u32| {
        let mut carry = bit;
        for limb in r.iter_mut() {
            let next = *limb >> 31;
            *limb = (*limb << 1) | carry;
            carry = next;
        }
        if carry != 0 || geq(r) {
            sub(r);
        }
    };
    let mut inv: u32 = 1;
    for _ in 0..5 {
        inv = inv.wrapping_mul(2u32.wrapping_sub(n[0].wrapping_mul(inv)));
    }
    let n0 = inv.wrapping_neg();
    let mont = |a: &[u32], b: &[u32]| -> Vec<u32> {
        let mut t = vec![0u32; s + 2];
        for &bi in b.iter().take(s) {
            let mut c = 0u64;
            for j in 0..s {
                let v = u64::from(t[j]) + u64::from(a[j]) * u64::from(bi) + c;
                t[j] = v as u32;
                c = v >> 32;
            }
            let v = u64::from(t[s]) + c;
            t[s] = v as u32;
            t[s + 1] = (v >> 32) as u32;
            let q = t[0].wrapping_mul(n0);
            let mut c = (u64::from(t[0]) + u64::from(q) * u64::from(n[0])) >> 32;
            for j in 1..s {
                let v = u64::from(t[j]) + u64::from(q) * u64::from(n[j]) + c;
                t[j - 1] = v as u32;
                c = v >> 32;
            }
            let v = u64::from(t[s]) + c;
            t[s - 1] = v as u32;
            t[s] = t[s + 1] + (v >> 32) as u32;
        }
        let mut r = t[..s].to_vec();
        if t[s] != 0 || geq(&r) {
            sub(&mut r);
        }
        r
    };
    let mut r2 = vec![0u32; s];
    r2[0] = 1;
    for _ in 0..(64 * s) {
        shift_in(&mut r2, 0);
    }
    let mut a = vec![0u32; s];
    for &byte in base {
        for k in (0..8).rev() {
            shift_in(&mut a, u32::from(byte >> k & 1));
        }
    }
    let a = mont(&a, &r2);
    let mut one = vec![0u32; s];
    one[0] = 1;
    let mut x = mont(&one, &r2);
    for &byte in exp {
        for k in (0..8).rev() {
            x = mont(&x, &x);
            if byte >> k & 1 == 1 {
                x = mont(&x, &a);
            }
        }
    }
    let x = mont(&x, &one);
    let mut out = vec![0u8; m.len()];
    for (i, slot) in out.iter_mut().rev().enumerate() {
        *slot = (x[i / 4] >> (8 * (i % 4))) as u8;
    }
    Some(out)
}

/// Inflates a gzip member (RFC 1952), bounded by `limit` output bytes.
fn gunzip(input: &[u8], limit: usize) -> Result<Vec<u8>, i64> {
    if input.len() < 18 || input[0] != 0x1f || input[1] != 0x8b || input[2] != 8 {
        return Err(BAD_DATA);
    }
    let flags = input[3];
    let mut at = 10;
    if flags & 4 != 0 {
        let extra = usize::from(*input.get(at).ok_or(BAD_DATA)?)
            | usize::from(*input.get(at + 1).ok_or(BAD_DATA)?) << 8;
        at += 2 + extra;
    }
    for bit in [8u8, 16] {
        if flags & bit != 0 {
            at += input
                .get(at..)
                .ok_or(BAD_DATA)?
                .iter()
                .position(|&b| b == 0)
                .ok_or(BAD_DATA)?
                + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let body = input
        .get(at..input.len().saturating_sub(8))
        .ok_or(BAD_DATA)?;
    miniz_oxide::inflate::decompress_to_vec_with_limit(body, limit).map_err(|e| {
        if matches!(e.status, miniz_oxide::inflate::TINFLStatus::HasMoreOutput) {
            TOO_SMALL
        } else {
            BAD_DATA
        }
    })
}

fn aes_gcm(seal: bool, key: &[u8], nonce: &[u8], aad: &[u8], data: &[u8]) -> Option<Vec<u8>> {
    use aws_lc_rs::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_128_GCM, AES_256_GCM};
    let alg = match key.len() {
        16 => &AES_128_GCM,
        32 => &AES_256_GCM,
        _ => return None,
    };
    let key = LessSafeKey::new(UnboundKey::new(alg, key).ok()?);
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let mut buf = data.to_vec();
    if seal {
        key.seal_in_place_append_tag(nonce, Aad::from(aad), &mut buf)
            .ok()?;
        Some(buf)
    } else {
        let n = key
            .open_in_place(nonce, Aad::from(aad), &mut buf)
            .ok()?
            .len();
        buf.truncate(n);
        Some(buf)
    }
}

fn hkdf_sha256(salt: &[u8], ikm: &[u8], info: &[u8], len: usize) -> Option<Vec<u8>> {
    use aws_lc_rs::hkdf::{KeyType, Salt, HKDF_SHA256};
    struct Len(usize);
    impl KeyType for Len {
        fn len(&self) -> usize {
            self.0
        }
    }
    if len == 0 || len > 255 * 32 {
        return None;
    }
    let prk = Salt::new(HKDF_SHA256, salt).extract(ikm);
    let mut out = vec![0u8; len];
    prk.expand(&[info], Len(len)).ok()?.fill(&mut out).ok()?;
    Some(out)
}

fn clamp_mont(mut k: [u8; 32]) -> [u8; 32] {
    k[0] &= 248;
    k[31] &= 127;
    k[31] |= 64;
    k
}

fn xeddsa_sign(private: &[u8], msg: &[u8]) -> Option<Vec<u8>> {
    use curve25519_dalek::edwards::EdwardsPoint;
    use curve25519_dalek::scalar::Scalar;
    let k: [u8; 32] = private.try_into().ok()?;
    let scalar = Scalar::from_bytes_mod_order(clamp_mont(k));
    let mut a_bytes = EdwardsPoint::mul_base(&scalar).compress().to_bytes();
    let mut a = scalar;
    if a_bytes[31] & 0x80 != 0 {
        a = -scalar;
        a_bytes[31] &= 0x7f;
    }
    let mut z = [0u8; 64];
    aws_lc_rs::rand::fill(&mut z).ok()?;
    let mut h1 = Sha512::new();
    h1.update([0xfe]);
    h1.update([0xff; 31]);
    h1.update(a.to_bytes());
    h1.update(msg);
    h1.update(z);
    let r = Scalar::from_bytes_mod_order_wide(&h1.finalize().into());
    let r_point = EdwardsPoint::mul_base(&r).compress().to_bytes();
    let mut h = Sha512::new();
    h.update(r_point);
    h.update(a_bytes);
    h.update(msg);
    let s = r + Scalar::from_bytes_mod_order_wide(&h.finalize().into()) * a;
    let mut sig = r_point.to_vec();
    sig.extend_from_slice(&s.to_bytes());
    Some(sig)
}

fn random32() -> Option<[u8; 32]> {
    let mut k = [0u8; 32];
    aws_lc_rs::rand::fill(&mut k).ok()?;
    Some(k)
}

fn x25519_public(private: [u8; 32]) -> [u8; 32] {
    curve25519_dalek::montgomery::MontgomeryPoint::mul_base_clamped(private).to_bytes()
}

fn x25519_shared(private: [u8; 32], public: [u8; 32]) -> [u8; 32] {
    curve25519_dalek::montgomery::MontgomeryPoint(public)
        .mul_clamped(private)
        .to_bytes()
}

const PEER: usize = 161;

/// X3DH as the initiator, the first sending chain, and its first message.
fn x3dh_seal(identity: [u8; 32], peer: &[u8], plain: &[u8]) -> Option<Vec<u8>> {
    use aws_lc_rs::hmac::{sign, Key, HMAC_SHA256};
    let key = |at: usize| <[u8; 32]>::try_from(peer.get(at..at + 32)?).ok();
    let typed = |k: &[u8; 32]| [&[5u8][..], k].concat();
    let (their_identity, signed) = (key(0)?, key(32)?);
    if !xeddsa_verify(&their_identity, &typed(&signed), peer.get(64..128)?) {
        return None;
    }
    let base = random32()?;
    let mut secret = vec![0xffu8; 32];
    secret.extend(x25519_shared(identity, signed));
    secret.extend(x25519_shared(base, their_identity));
    secret.extend(x25519_shared(base, signed));
    if peer.get(160) == Some(&1) {
        secret.extend(x25519_shared(base, key(128)?));
    }
    let master = hkdf_sha256(&[0; 32], &secret, b"WhisperText", 64)?;
    let ratchet = random32()?;
    let step = hkdf_sha256(
        &master[..32],
        &x25519_shared(ratchet, signed),
        b"WhisperRatchet",
        64,
    )?;
    let seed = sign(&Key::new(HMAC_SHA256, &step[32..]), &[1]);
    let keys = hkdf_sha256(&[0; 32], seed.as_ref(), b"WhisperMessageKeys", 80)?;
    let sealed = aes_cbc(true, &keys[..32], &keys[64..], plain)?;
    let mut message = vec![0x33, 0x0a, 33];
    message.extend(typed(&x25519_public(ratchet)));
    message.extend([0x10, 0, 0x18, 0, 0x22]);
    let mut n = sealed.len();
    while n > 127 {
        message.push(n as u8 | 0x80);
        n >>= 7;
    }
    message.push(n as u8);
    message.extend(sealed);
    let mut signed_part = typed(&x25519_public(identity));
    signed_part.extend(typed(&their_identity));
    signed_part.extend(&message);
    let mac = sign(&Key::new(HMAC_SHA256, &keys[32..64]), &signed_part);
    let mut out = x25519_public(base).to_vec();
    out.extend(&step[..32]);
    out.extend(ratchet);
    // The chain key of the next message, so the session can go on without another exchange.
    out.extend(sign(&Key::new(HMAC_SHA256, &step[32..]), &[2]).as_ref());
    out.extend(message);
    out.extend(&mac.as_ref()[..8]);
    Some(out)
}

fn xeddsa_verify(public: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    use curve25519_dalek::edwards::{CompressedEdwardsY, EdwardsPoint};
    use curve25519_dalek::montgomery::MontgomeryPoint;
    use curve25519_dalek::scalar::Scalar;
    let (Ok(u), Ok(r_bytes), Ok(mut s_bytes)) = (
        <[u8; 32]>::try_from(public),
        <[u8; 32]>::try_from(sig.get(..32).unwrap_or_default()),
        <[u8; 32]>::try_from(sig.get(32..).unwrap_or_default()),
    ) else {
        return false;
    };
    // libsignal signers keep the Edwards sign bit of the key in the top bit of s.
    let sign = s_bytes[31] >> 7;
    s_bytes[31] &= 0x7f;
    if s_bytes[31] & 0x60 != 0 {
        return false;
    }
    let Some(point) = MontgomeryPoint(u).to_edwards(sign) else {
        return false;
    };
    let Some(r_point) = CompressedEdwardsY(r_bytes).decompress() else {
        return false;
    };
    let mut h = Sha512::new();
    h.update(r_bytes);
    h.update(point.compress().to_bytes());
    h.update(msg);
    let h_scalar = Scalar::from_bytes_mod_order_wide(&h.finalize().into());
    let check = EdwardsPoint::mul_base(&Scalar::from_bytes_mod_order(s_bytes)) - point * h_scalar;
    check.compress() == r_point.compress()
}

/// Four ranges use [input offset, input len, output offset, output capacity].
/// Random uses [output offset, len, 0, 0]; HMAC uses an input descriptor of
/// four little-endian i64 words [key offset,key len,message offset,message len].
/// Ops 510-515 take descriptors of (offset, length) i64 pairs:
/// 510 x25519 [scalar, point] -> 32 bytes; 511/512 AES-GCM seal/open
/// [key, nonce, aad, data]; 513 HKDF-SHA256 [salt, ikm, info] fills the whole
/// output range; 514 XEdDSA sign [private, message] -> 64 bytes; 515 XEdDSA
/// verify [public, message, signature] -> 1 valid / 0 invalid.
/// 516 SHA-1 and 520 gunzip use the four-range form. 517/518 AES-256-IGE
/// encrypt/decrypt [key, iv, data]; 519 modpow [base, exponent, odd modulus]
/// -> modulus-length big-endian bytes. 521 PBKDF2-HMAC-SHA256 [password, salt,
/// 4-byte big-endian iterations] fills the output range; 522 AES-256-CTR
/// [key, 16-byte counter block, data] -> data-length bytes. 523/524 AES-256-CBC
/// PKCS#7 encrypt/decrypt [key, 16-byte iv, data]; the output may overlap data.
/// 525 zlib range [zlib data, 8-byte little-endian skip] -> up to capacity
/// inflated bytes starting at skip; 0 past the end. 526 HKDF-SHA256 of each item
/// [salt, items, info, 8-byte little-endian item size]: the output range is split
/// evenly between the items. 527 AES-256-CBC decrypt of each record [key, records],
/// a record being a 4-byte little-endian length, the iv and the data; the output
/// is each plaintext behind its own 4-byte length, 0 when it does not open.
/// 528 X3DH: starts a Signal session with each peer and seals one plaintext for it
/// [identity private key, peers, plain], a peer being 161 bytes: identity key, signed
/// prekey, its signature, one-time prekey and a byte that says if there is one. The
/// output is one record per peer behind a 4-byte length: ephemeral public key, root key
/// and ratchet private key (32 each), then the SignalMessage; length 0 when the
/// signature is not valid.
const KEM_PUBLIC: usize = 1184;
const KEM_SECRET: usize = 2400;
const KEM_CIPHERTEXT: usize = 1088;
const PQC_VERSION: u8 = 1;
const PQC_PUBLIC: usize = KEM_PUBLIC + 32;
const PQC_PRIVATE: usize = 1 + KEM_SECRET + 32 + PQC_PUBLIC;
const PQC_HEADER: usize = 1 + KEM_CIPHERTEXT + 32 + 12;
const PQC_DOMAIN: &[u8] = b"mikasa:pqc:hybrid-mlkem768-x25519-aes256gcm:v1\0";

fn pqc_keygen() -> Option<Vec<u8>> {
    use aws_lc_rs::kem;
    use zeroize::Zeroizing;
    let key = kem::DecapsulationKey::generate(&kem::ML_KEM_768).ok()?;
    let secret = key.key_bytes().ok()?;
    let public = key.encapsulation_key().ok()?.key_bytes().ok()?;
    let x = Zeroizing::new(random32()?);
    let mut out = Vec::with_capacity(PQC_PRIVATE);
    out.push(PQC_VERSION);
    out.extend_from_slice(secret.as_ref());
    out.extend_from_slice(x.as_ref());
    out.extend_from_slice(public.as_ref());
    out.extend_from_slice(&x25519_public(*x));
    (out.len() == PQC_PRIVATE).then_some(out)
}

fn pqc_public(private: &[u8]) -> Option<&[u8]> {
    if private.len() != PQC_PRIVATE || private[0] != PQC_VERSION {
        return None;
    }
    Some(&private[PQC_PRIVATE - PQC_PUBLIC..])
}

/// Binds both shared secrets to the whole exchange transcript.
fn pqc_key(
    kem_secret: &[u8],
    x_secret: [u8; 32],
    header: &[u8],
    public: &[u8],
) -> Option<(zeroize::Zeroizing<Vec<u8>>, [u8; 32])> {
    use zeroize::Zeroizing;
    let x_secret = Zeroizing::new(x_secret);
    if x_secret.iter().all(|&b| b == 0) {
        return None;
    }
    let mut hash = Sha256::new();
    hash.update(PQC_DOMAIN);
    hash.update(header);
    hash.update(public);
    let transcript: [u8; 32] = hash.finalize().into();
    let mut ikm = Zeroizing::new(Vec::with_capacity(64));
    ikm.extend_from_slice(kem_secret);
    ikm.extend_from_slice(x_secret.as_ref());
    let key = Zeroizing::new(hkdf_sha256(&transcript, &ikm, PQC_DOMAIN, 32)?);
    Some((key, transcript))
}

fn pqc_aad(transcript: &[u8; 32], aad: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(32 + aad.len());
    out.extend_from_slice(transcript);
    out.extend_from_slice(aad);
    out
}

fn pqc_seal(public: &[u8], aad: &[u8], plain: &[u8]) -> Option<Vec<u8>> {
    use aws_lc_rs::kem;
    use zeroize::Zeroizing;
    if public.len() != PQC_PUBLIC {
        return None;
    }
    let (kem_public, x_public) = public.split_at(KEM_PUBLIC);
    let (ciphertext, secret) = kem::EncapsulationKey::new(&kem::ML_KEM_768, kem_public)
        .ok()?
        .encapsulate()
        .ok()?;
    let ephemeral = Zeroizing::new(random32()?);
    let shared = x25519_shared(*ephemeral, x_public.try_into().ok()?);
    let mut nonce = [0u8; 12];
    aws_lc_rs::rand::fill(&mut nonce).ok()?;
    let mut out = Vec::with_capacity(PQC_HEADER + plain.len() + 16);
    out.push(PQC_VERSION);
    out.extend_from_slice(ciphertext.as_ref());
    out.extend_from_slice(&x25519_public(*ephemeral));
    out.extend_from_slice(&nonce);
    let (key, transcript) = pqc_key(secret.as_ref(), shared, &out, public)?;
    let sealed = aes_gcm(true, &key, &nonce, &pqc_aad(&transcript, aad), plain)?;
    out.extend_from_slice(&sealed);
    Some(out)
}

fn pqc_open(private: &[u8], aad: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    use aws_lc_rs::kem;
    use zeroize::Zeroizing;
    let public = pqc_public(private)?;
    if sealed.len() < PQC_HEADER + 16 || sealed[0] != PQC_VERSION {
        return None;
    }
    let (header, body) = sealed.split_at(PQC_HEADER);
    let ciphertext = &header[1..1 + KEM_CIPHERTEXT];
    let ephemeral: [u8; 32] = header[1 + KEM_CIPHERTEXT..1 + KEM_CIPHERTEXT + 32]
        .try_into()
        .ok()?;
    let nonce = &header[PQC_HEADER - 12..];
    let secret = kem::DecapsulationKey::new(&kem::ML_KEM_768, &private[1..1 + KEM_SECRET])
        .ok()?
        .decapsulate(kem::Ciphertext::from(ciphertext))
        .ok()?;
    let x =
        Zeroizing::new(<[u8; 32]>::try_from(&private[1 + KEM_SECRET..1 + KEM_SECRET + 32]).ok()?);
    let (key, transcript) = pqc_key(
        secret.as_ref(),
        x25519_shared(*x, ephemeral),
        header,
        public,
    )?;
    aes_gcm(false, &key, nonce, &pqc_aad(&transcript, aad), body)
}

fn argon2id(password: &[u8], salt: &[u8], params: &[u8], len: usize) -> Option<Vec<u8>> {
    use argon2::{Algorithm, Argon2, Params, Version};
    let params: &[u8; 24] = params.try_into().ok()?;
    let word = |i: usize| u32::try_from(i64::from_le_bytes(params.as_chunks::<8>().0[i])).ok();
    let (memory, passes, lanes) = (word(0)?, word(1)?, word(2)?);
    // Bounded so a stored parameter set cannot exhaust the host.
    if !(8..=1024 * 1024).contains(&memory)
        || !(1..=64).contains(&passes)
        || !(1..=16).contains(&lanes)
        || !(16..=1024).contains(&len)
        || !(8..=1024).contains(&salt.len())
        || password.len() > 64 * 1024
    {
        return None;
    }
    let params = Params::new(memory, passes, lanes, Some(len)).ok()?;
    let mut out = vec![0u8; len];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password, salt, &mut out)
        .ok()?;
    Some(out)
}

fn mldsa_pair(seed: &[u8]) -> Option<aws_lc_rs::unstable::signature::PqdsaKeyPair> {
    use aws_lc_rs::unstable::signature::{PqdsaKeyPair, ML_DSA_65_SIGNING};
    PqdsaKeyPair::from_seed(&ML_DSA_65_SIGNING, seed).ok()
}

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
            for (v, chunk) in n.iter_mut().zip(input.as_chunks::<8>().0) {
                *v = i64::from_le_bytes(*chunk);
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
        510 => {
            let Some([scalar, point]) = descriptor::<2>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            let (Ok(k), Ok(u)) = (<[u8; 32]>::try_from(scalar), <[u8; 32]>::try_from(point)) else {
                return Ok(BAD_DATA);
            };
            curve25519_dalek::montgomery::MontgomeryPoint(u)
                .mul_clamped(k)
                .to_bytes()
                .to_vec()
        }
        511 | 512 => {
            let Some([key, nonce, aad, data]) = descriptor::<4>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            match aes_gcm(op == 511, &key, &nonce, &aad, &data) {
                Some(v) => v,
                None => return Ok(BAD_DATA),
            }
        }
        513 => {
            let Some([salt, ikm, info]) = descriptor::<3>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            match hkdf_sha256(&salt, &ikm, &info, dest.len()) {
                Some(v) => v,
                None => return Ok(BAD_DATA),
            }
        }
        514 => {
            let Some([private, msg]) = descriptor::<2>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            match xeddsa_sign(&private, &msg) {
                Some(v) => v,
                None => return Ok(BAD_DATA),
            }
        }
        515 => {
            let Some([public, msg, sig]) = descriptor::<3>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            return Ok(i64::from(xeddsa_verify(&public, &msg, &sig)));
        }
        516 => aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA1_FOR_LEGACY_USE_ONLY, input)
            .as_ref()
            .to_vec(),
        517 | 518 => {
            let Some([key, iv, data]) = descriptor::<3>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            match aes_ige(op == 517, &key, &iv, &data) {
                Some(v) => v,
                None => return Ok(BAD_DATA),
            }
        }
        519 => {
            let Some([base, exp, modulus]) = descriptor::<3>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            match modpow(&base, &exp, &modulus) {
                Some(v) => v,
                None => return Ok(BAD_DATA),
            }
        }
        520 => match gunzip(input, dest.len()) {
            Ok(v) => v,
            Err(code) => return Ok(code),
        },
        521 => {
            let Some([password, salt, rounds]) = descriptor::<3>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            let rounds = <[u8; 4]>::try_from(rounds.as_slice())
                .map(u32::from_be_bytes)
                .unwrap_or(0);
            let Some(rounds) = std::num::NonZeroU32::new(rounds).filter(|n| n.get() <= 10_000_000)
            else {
                return Ok(BAD_DATA);
            };
            if dest.is_empty() || dest.len() > 1024 {
                return Ok(BAD_DATA);
            }
            let mut out = vec![0; dest.len()];
            aws_lc_rs::pbkdf2::derive(
                aws_lc_rs::pbkdf2::PBKDF2_HMAC_SHA256,
                rounds,
                &salt,
                &password,
                &mut out,
            );
            out
        }
        522 => {
            let Some([key, iv, data]) = descriptor::<3>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            match aes_ctr(&key, &iv, &data) {
                Some(v) => v,
                None => return Ok(BAD_DATA),
            }
        }
        523 | 524 => {
            let Some([key, iv, data]) = descriptor::<3>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            match aes_cbc(op == 523, &key, &iv, &data) {
                Some(v) => v,
                None => return Ok(BAD_DATA),
            }
        }
        526 => {
            let Some([salt, items, info, size]) = descriptor::<4>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            let size = <[u8; 8]>::try_from(size.as_slice()).map_or(0, u64::from_le_bytes) as usize;
            if size == 0 || items.is_empty() || !items.len().is_multiple_of(size) {
                return Ok(BAD_DATA);
            }
            let count = items.len() / size;
            if !dest.len().is_multiple_of(count) {
                return Ok(BAD_DATA);
            }
            let mut out = Vec::with_capacity(dest.len());
            for item in items.chunks_exact(size) {
                match hkdf_sha256(&salt, item, &info, dest.len() / count) {
                    Some(v) => out.extend(v),
                    None => return Ok(BAD_DATA),
                }
            }
            out
        }
        527 => {
            let Some([key, records]) = descriptor::<2>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            let mut out = Vec::with_capacity(records.len());
            let mut rest = records.as_slice();
            while let Some((head, tail)) = rest.split_first_chunk::<4>() {
                let len = u32::from_le_bytes(*head) as usize;
                if len > tail.len() {
                    return Ok(BAD_DATA);
                }
                let (record, next) = tail.split_at(len);
                let plain = record
                    .split_at_checked(16)
                    .and_then(|(iv, data)| aes_cbc(false, &key, iv, data))
                    .unwrap_or_default();
                out.extend((plain.len() as u32).to_le_bytes());
                out.extend(plain);
                rest = next;
            }
            if !rest.is_empty() {
                return Ok(BAD_DATA);
            }
            out
        }
        528 => {
            let Some([identity, peers, plain]) = descriptor::<3>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            let Ok(identity) = <[u8; 32]>::try_from(identity) else {
                return Ok(BAD_DATA);
            };
            if peers.is_empty() || !peers.len().is_multiple_of(PEER) {
                return Ok(BAD_DATA);
            }
            let mut out = Vec::new();
            for peer in peers.as_chunks::<PEER>().0 {
                let record = x3dh_seal(identity, peer, &plain).unwrap_or_default();
                out.extend((record.len() as u32).to_le_bytes());
                out.extend(record);
            }
            out
        }
        529 | 530 => {
            let Some([key, iv, mac_key, source, target]) = descriptor::<5>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            let (Some(source), Some(target)) = (file_path(&source), file_path(&target)) else {
                return Ok(BAD_DATA);
            };
            let work = if op == 529 { seal_file } else { open_file };
            match work(&key, &iv, &mac_key, source, target) {
                Some(v) => v,
                None => return Ok(BAD_DATA),
            }
        }
        525 => {
            let Some([data, skip]) = descriptor::<2>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            let Ok(skip) = <[u8; 8]>::try_from(skip.as_slice()).map(u64::from_le_bytes) else {
                return Ok(BAD_DATA);
            };
            match zlib_range(data, skip as usize, dest.len()) {
                Ok(v) => v,
                Err(code) => return Ok(code),
            }
        }
        531 => {
            if !input.is_empty() {
                return Ok(BAD_DATA);
            }
            if dest.len() < PQC_PRIVATE {
                return Ok(TOO_SMALL);
            }
            match pqc_keygen() {
                Some(v) => v,
                None => return Ok(FAILED),
            }
        }
        532 => match pqc_public(input) {
            Some(v) => v.to_vec(),
            None => return Ok(BAD_DATA),
        },
        533 | 534 => {
            let Some(parts) = descriptor::<3>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            let [key, aad, data] = parts.map(zeroize::Zeroizing::new);
            let result = if op == 533 {
                pqc_seal(&key, &aad, &data)
            } else {
                pqc_open(&key, &aad, &data)
            };
            match result {
                Some(v) => v,
                None => return Ok(BAD_DATA),
            }
        }
        535 => {
            let Some(parts) = descriptor::<3>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            let [password, salt, params] = parts.map(zeroize::Zeroizing::new);
            match argon2id(&password, &salt, &params, dest.len()) {
                Some(v) => v,
                None => return Ok(BAD_DATA),
            }
        }
        536 => {
            let Some(parts) = descriptor::<2>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            let [left, right] = parts.map(zeroize::Zeroizing::new);
            return Ok(i64::from(
                aws_lc_rs::constant_time::verify_slices_are_equal(&left, &right).is_ok(),
            ));
        }
        537 => {
            use aws_lc_rs::signature::KeyPair;
            match mldsa_pair(input) {
                Some(pair) => pair.public_key().as_ref().to_vec(),
                None => return Ok(BAD_DATA),
            }
        }
        538 => {
            let Some(parts) = descriptor::<2>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            let [seed, message] = parts.map(zeroize::Zeroizing::new);
            let Some(pair) = mldsa_pair(&seed) else {
                return Ok(BAD_DATA);
            };
            let mut signature = vec![0u8; pair.algorithm().signature_len()];
            if pair.sign(&message, &mut signature).is_err() {
                return Ok(FAILED);
            }
            signature
        }
        539 => {
            use aws_lc_rs::{signature::UnparsedPublicKey, unstable::signature::ML_DSA_65};
            let Some([public, message, signature]) = descriptor::<3>(bank, input)? else {
                return Ok(BAD_DATA);
            };
            return Ok(i64::from(
                public.len() == 1952
                    && signature.len() == 3309
                    && UnparsedPublicKey::new(&ML_DSA_65, &public)
                        .verify(&message, &signature)
                        .is_ok(),
            ));
        }
        _ => return Err("native data: unknown operation".into()),
    };
    let output = zeroize::Zeroizing::new(output);
    Ok(write(bank, dest, &output))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn call(op: i64, parts: &[&[u8]], capacity: usize) -> Result<Vec<u8>, i64> {
        let mut bank = vec![0u8; parts.len() * 16];
        for (i, part) in parts.iter().enumerate() {
            let at = bank.len() as i64;
            bank[i * 16..i * 16 + 8].copy_from_slice(&at.to_le_bytes());
            bank[i * 16 + 8..i * 16 + 16].copy_from_slice(&(part.len() as i64).to_le_bytes());
            bank.extend_from_slice(part);
        }
        let out = bank.len();
        bank.resize(out + capacity, 0);
        let n = invoke(
            op,
            [0, (parts.len() * 16) as i64, out as i64, capacity as i64],
            &mut bank,
        )
        .unwrap();
        if n < 0 {
            return Err(n);
        }
        if capacity == 0 {
            return Ok(vec![n as u8]);
        }
        Ok(bank[out..out + n as usize].to_vec())
    }
    #[test]
    fn hybrid_post_quantum_envelope() {
        let private = pqc_keygen().unwrap();
        let public = pqc_public(&private).unwrap().to_vec();
        let sealed = call(533, &[&public, b"user:1", b"verifier"], 4096).unwrap();
        assert_eq!(sealed.len(), PQC_HEADER + 8 + 16);
        assert_eq!(
            call(534, &[&private, b"user:1", &sealed], 4096).unwrap(),
            b"verifier"
        );
        assert_eq!(
            call(534, &[&private, b"user:2", &sealed], 4096),
            Err(BAD_DATA)
        );
        let other = pqc_keygen().unwrap();
        assert_eq!(
            call(534, &[&other, b"user:1", &sealed], 4096),
            Err(BAD_DATA)
        );
        for at in [0, 10, 1 + KEM_CIPHERTEXT, PQC_HEADER - 1, PQC_HEADER] {
            let mut bad = sealed.clone();
            bad[at] ^= 1;
            assert_eq!(call(534, &[&private, b"user:1", &bad], 4096), Err(BAD_DATA));
        }
        let mut weak = public.clone();
        weak[KEM_PUBLIC..].fill(0);
        assert_eq!(call(533, &[&weak, b"", b"x"], 4096), Err(BAD_DATA));
    }
    #[test]
    fn argon2id_equality_and_mldsa() {
        let params: Vec<u8> = [64i64, 2, 1].iter().flat_map(|v| v.to_le_bytes()).collect();
        let a = call(535, &[b"password", b"0123456789abcdef", &params], 32).unwrap();
        let b = call(535, &[b"password", b"0123456789abcdef", &params], 32).unwrap();
        let c = call(535, &[b"passwore", b"0123456789abcdef", &params], 32).unwrap();
        assert_eq!(call(536, &[&a, &b], 0).unwrap(), [1]);
        assert_eq!(call(536, &[&a, &c], 0).unwrap(), [0]);
        assert_eq!(call(536, &[&a, &a[..31]], 0).unwrap(), [0]);
        assert_eq!(call(535, &[b"p", b"short", &params], 32), Err(BAD_DATA));
        use aws_lc_rs::signature::KeyPair;
        let seed = [9u8; 32];
        let public = mldsa_pair(&seed).unwrap().public_key().as_ref().to_vec();
        assert_eq!(public.len(), 1952);
        let signature = call(538, &[&seed, b"audit"], 3309).unwrap();
        assert_eq!(signature.len(), 3309);
        assert_eq!(call(539, &[&public, b"audit", &signature], 0).unwrap(), [1]);
        assert_eq!(call(539, &[&public, b"other", &signature], 0).unwrap(), [0]);
    }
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
    fn put_descriptor(bank: &mut [u8], at: usize, pairs: &[(i64, i64)]) -> i64 {
        for (i, (o, l)) in pairs.iter().enumerate() {
            bank[at + i * 16..at + i * 16 + 8].copy_from_slice(&o.to_le_bytes());
            bank[at + i * 16 + 8..at + i * 16 + 16].copy_from_slice(&l.to_le_bytes());
        }
        (pairs.len() * 16) as i64
    }

    #[test]
    fn pbkdf2_and_aes_ctr() {
        let mut bank = vec![0; 4096];
        bank[..8].copy_from_slice(b"password");
        bank[8..12].copy_from_slice(b"salt");
        bank[12..16].copy_from_slice(&1u32.to_be_bytes());
        let n = put_descriptor(&mut bank, 64, &[(0, 8), (8, 4), (12, 4)]);
        assert_eq!(invoke(521, [64, n, 512, 32], &mut bank).unwrap(), 32);
        // RFC 7914 section 11 (PBKDF2-HMAC-SHA256, 1 iteration).
        assert_eq!(
            bank[512..544].to_vec(),
            unhex(b"120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b").unwrap()
        );
        // NIST SP 800-38A F.5.5 (CTR-AES256), first two blocks.
        let key =
            unhex(b"603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4").unwrap();
        let ctr = unhex(b"f0f1f2f3f4f5f6f7f8f9fafbfcfdfeff").unwrap();
        let plain =
            unhex(b"6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51").unwrap();
        let sealed = aes_ctr(&key, &ctr, &plain).unwrap();
        assert_eq!(
            sealed,
            unhex(b"601ec313775789a5b7a7f504bbf3d228f443e3ca4d62b59aca84e990cacaf5c5").unwrap()
        );
        assert_eq!(aes_ctr(&key, &ctr, &sealed).unwrap(), plain);
        assert_eq!(
            aes_ctr(&key, &ctr, &plain[..5]).unwrap(),
            sealed[..5].to_vec()
        );
        assert!(aes_ctr(&key[..16], &ctr, &plain).is_none());
    }

    #[test]
    fn sha1_ige_modpow_and_gunzip() {
        let mut bank = vec![0; 4096];
        bank[..3].copy_from_slice(b"abc");
        assert_eq!(invoke(516, [0, 3, 16, 20], &mut bank).unwrap(), 20);
        assert_eq!(
            bank[16..36].to_vec(),
            unhex(b"a9993e364706816aba3e25717850c26c9cd0d89d").unwrap()
        );
        assert_eq!(modpow(&[4], &[13], &[1, 241]).unwrap(), vec![1, 189]);
        let mut p = vec![0xffu8; 16];
        p[0] = 0x7f;
        let mut e = p.clone();
        e[15] = 0xfe;
        let mut one = vec![0u8; 16];
        one[15] = 1;
        assert_eq!(modpow(&[3], &e, &p).unwrap(), one);
        assert!(modpow(&[3], &[2], &[10]).is_none());
        let key: Vec<u8> = (0..32).collect();
        let iv: Vec<u8> = (100..132).collect();
        let plain: Vec<u8> = (0..48u8).map(|i| i.wrapping_mul(7)).collect();
        let sealed = aes_ige(true, &key, &iv, &plain).unwrap();
        // Reference: Telethon's IGE over AES-256-ECB (Python `cryptography`).
        assert_eq!(
            sealed,
            unhex(b"6aae711cd54b8bfdf5117012335ad8fa02b336942dad02ef319aa8b2ea6efcf55c0d0b97ee1180d4b0ba927015c7eda6").unwrap()
        );
        assert_eq!(
            modpow(
                &unhex(b"1234567890abcdef1234567890abcdef").unwrap(),
                &[1, 0, 1],
                &p
            )
            .unwrap(),
            unhex(b"764238a3820867ffc293674e99088dad").unwrap()
        );
        assert_eq!(aes_ige(false, &key, &iv, &sealed).unwrap(), plain);
        assert!(aes_ige(true, &key, &iv, &plain[..20]).is_none());
        let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
        gz.extend(miniz_oxide::deflate::compress_to_vec(
            b"hello hello hello",
            6,
        ));
        gz.extend([0; 8]);
        assert_eq!(gunzip(&gz, 64).unwrap(), b"hello hello hello");
        assert_eq!(gunzip(&gz, 4), Err(TOO_SMALL));
        assert_eq!(gunzip(b"not gzip at all!!!", 64), Err(BAD_DATA));
    }

    #[test]
    fn x25519_hkdf_aes_gcm_and_xeddsa() {
        let mut bank = vec![0; 4096];
        // RFC 7748 section 5.2, first vector.
        bank[0..32].copy_from_slice(
            &unhex(b"a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4").unwrap(),
        );
        bank[32..64].copy_from_slice(
            &unhex(b"e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c").unwrap(),
        );
        let n = put_descriptor(&mut bank, 100, &[(0, 32), (32, 32)]);
        assert_eq!(invoke(510, [100, n, 200, 32], &mut bank).unwrap(), 32);
        assert_eq!(
            bank[200..232].to_vec(),
            unhex(b"c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552").unwrap()
        );

        // RFC 5869 test case 1.
        bank[300..322].fill(0x0b);
        bank[330..343].copy_from_slice(&unhex(b"000102030405060708090a0b0c").unwrap());
        bank[350..360].copy_from_slice(&unhex(b"f0f1f2f3f4f5f6f7f8f9").unwrap());
        let n = put_descriptor(&mut bank, 400, &[(330, 13), (300, 22), (350, 10)]);
        assert_eq!(invoke(513, [400, n, 500, 42], &mut bank).unwrap(), 42);
        assert_eq!(
            bank[500..542].to_vec(),
            unhex(b"3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865").unwrap()
        );

        // AES-256-GCM round trip, then a tampered tag fails.
        bank[600..632].fill(7);
        bank[640..652].fill(9);
        bank[660..665].copy_from_slice(b"hello");
        let n = put_descriptor(&mut bank, 700, &[(600, 32), (640, 12), (0, 0), (660, 5)]);
        assert_eq!(invoke(511, [700, n, 800, 64], &mut bank).unwrap(), 21);
        let n = put_descriptor(&mut bank, 900, &[(600, 32), (640, 12), (0, 0), (800, 21)]);
        assert_eq!(invoke(512, [900, n, 1000, 64], &mut bank).unwrap(), 5);
        assert_eq!(&bank[1000..1005], b"hello");
        bank[820] ^= 1;
        assert_eq!(
            invoke(512, [900, n, 1000, 64], &mut bank).unwrap(),
            BAD_DATA
        );

        // XEdDSA: sign with a Curve25519 private key, verify with its public key.
        bank[1100..1132].fill(3);
        bank[1140] = 9;
        let n = put_descriptor(&mut bank, 1200, &[(1100, 32), (1140, 32)]);
        assert_eq!(invoke(510, [1200, n, 1300, 32], &mut bank).unwrap(), 32);
        bank[1340..1343].copy_from_slice(b"msg");
        let n = put_descriptor(&mut bank, 1400, &[(1100, 32), (1340, 3)]);
        assert_eq!(invoke(514, [1400, n, 1500, 64], &mut bank).unwrap(), 64);
        let n = put_descriptor(&mut bank, 1600, &[(1300, 32), (1340, 3), (1500, 64)]);
        assert_eq!(invoke(515, [1600, n, 0, 0], &mut bank).unwrap(), 1);
        bank[1341] = b'X';
        assert_eq!(invoke(515, [1600, n, 0, 0], &mut bank).unwrap(), 0);
    }

    #[test]
    fn zlib_range_reads_large_output_in_pieces() {
        let plain: Vec<u8> = (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let packed = crate::zlib_bytes::zlib_compress_bytes(plain.clone()).unwrap();
        let mut joined = Vec::new();
        loop {
            let piece = zlib_range(packed.clone(), joined.len(), 65536).unwrap();
            if piece.is_empty() {
                break;
            }
            joined.extend_from_slice(&piece);
        }
        assert_eq!(joined, plain);
        assert_eq!(
            zlib_range(packed.clone(), 299_990, 100).unwrap(),
            plain[299_990..]
        );
        assert_eq!(zlib_range(b"not zlib".to_vec(), 0, 16), Err(BAD_DATA));
        // Any order: ahead, back, and another input in between.
        let other = crate::zlib_bytes::zlib_compress_bytes(vec![9; 100_000]).unwrap();
        for (skip, cap) in [
            (0, 10),
            (10, 70_000),
            (200_000, 33),
            (200_033, 1),
            (5, 5),
            (299_999, 5),
            (300_000, 5),
            (0, 0),
        ] {
            let end = (skip + cap).min(plain.len());
            assert_eq!(
                zlib_range(packed.clone(), skip, cap).unwrap(),
                plain[skip..end],
                "{skip} {cap}"
            );
            if skip % 2 == 0 {
                assert_eq!(zlib_range(other.clone(), 50_000, 10).unwrap(), [9; 10]);
            }
        }
    }

    /// NIST SP 800-38A F.2.5 first block, then PKCS#7 round trip in place.
    #[test]
    fn batches_match_one_by_one() {
        let mut bank = vec![0; 4096];
        for (i, b) in bank[0..64].iter_mut().enumerate() {
            *b = i as u8;
        }
        bank[100..104].copy_from_slice(b"info");
        bank[110..118].copy_from_slice(&32u64.to_le_bytes());
        let n = put_descriptor(&mut bank, 200, &[(120, 32), (0, 64), (100, 4), (110, 8)]);
        assert_eq!(invoke(526, [200, n, 500, 256], &mut bank).unwrap(), 256);
        for i in 0..2 {
            let one = hkdf_sha256(&[0; 32], &bank[i * 32..i * 32 + 32], b"info", 128).unwrap();
            assert_eq!(bank[500 + i * 128..628 + i * 128].to_vec(), one);
        }
        // 64 bytes do not split into items of 24.
        bank[110..118].copy_from_slice(&24u64.to_le_bytes());
        assert_eq!(
            invoke(526, [200, n, 500, 256], &mut bank).unwrap(),
            BAD_DATA
        );

        let key = [7u8; 32];
        let mut records = Vec::new();
        for text in [&b"first"[..], b"a second one, longer than a block"] {
            let mut record = vec![9u8; 16];
            record.extend(aes_cbc(true, &key, &[9; 16], text).unwrap());
            records.extend((record.len() as u32).to_le_bytes());
            records.extend(record);
        }
        // A record that does not open leaves an empty plaintext and the rest go on.
        records.extend([3, 0, 0, 0, 1, 2, 3]);
        bank[1000..1032].copy_from_slice(&key);
        bank[1100..1100 + records.len()].copy_from_slice(&records);
        let n = put_descriptor(&mut bank, 200, &[(1000, 32), (1100, records.len() as i64)]);
        let wrote = invoke(527, [200, n, 2000, 500], &mut bank).unwrap() as usize;
        let mut want = vec![5, 0, 0, 0];
        want.extend(b"first");
        want.extend([33, 0, 0, 0]);
        want.extend(b"a second one, longer than a block");
        want.extend([0; 4]);
        assert_eq!(bank[2000..2000 + wrote].to_vec(), want);
        assert_eq!(
            invoke(527, [200, n, 2000, 10], &mut bank).unwrap(),
            TOO_SMALL
        );
    }

    #[test]
    fn x3dh_seal_each_opens_on_the_other_side() {
        use aws_lc_rs::hmac::{sign, Key, HMAC_SHA256};
        let (me, them, signed, once) = ([1u8; 32], [2u8; 32], [3u8; 32], [4u8; 32]);
        let typed = |k: [u8; 32]| [&[5u8][..], &x25519_public(k)].concat();
        let mut peer = x25519_public(them).to_vec();
        peer.extend(x25519_public(signed));
        peer.extend(xeddsa_sign(&them, &typed(signed)).unwrap());
        peer.extend(x25519_public(once));
        peer.push(1);
        assert_eq!(peer.len(), PEER);
        let mut forged = peer.clone();
        forged[70] ^= 1;
        let mut without = peer.clone();
        without[160] = 0;
        let peers = [peer, forged, without].concat();
        let plain = [b'x'; 150];
        let mut bank = vec![0; 8192];
        bank[..32].copy_from_slice(&me);
        bank[100..100 + peers.len()].copy_from_slice(&peers);
        bank[1000..1150].copy_from_slice(&plain);
        let n = put_descriptor(
            &mut bank,
            1200,
            &[(0, 32), (100, peers.len() as i64), (1000, 150)],
        );
        let wrote = invoke(528, [1200, n, 2000, 4000], &mut bank).unwrap() as usize;
        assert_eq!(
            invoke(528, [1200, n, 2000, 50], &mut bank).unwrap(),
            TOO_SMALL
        );
        let out = bank[2000..2000 + wrote].to_vec();
        let (mut rest, mut records) = (&out[..], Vec::new());
        while let Some((head, tail)) = rest.split_first_chunk::<4>() {
            let (record, next) = tail.split_at(u32::from_le_bytes(*head) as usize);
            records.push(record);
            rest = next;
        }
        assert_eq!(records.len(), 3);
        assert!(records[1].is_empty(), "a forged signature is refused");
        for (record, one_time) in [(records[0], true), (records[2], false)] {
            let base: [u8; 32] = record[..32].try_into().unwrap();
            let message = &record[128..];
            let mut secret = vec![0xffu8; 32];
            secret.extend(x25519_shared(signed, x25519_public(me)));
            secret.extend(x25519_shared(them, base));
            secret.extend(x25519_shared(signed, base));
            if one_time {
                secret.extend(x25519_shared(once, base));
            }
            let master = hkdf_sha256(&[0; 32], &secret, b"WhisperText", 64).unwrap();
            let ratchet: [u8; 32] = message[4..36].try_into().unwrap();
            let shared = x25519_shared(signed, ratchet);
            let step = hkdf_sha256(&master[..32], &shared, b"WhisperRatchet", 64).unwrap();
            assert_eq!(&step[..32], &record[32..64]);
            let private: [u8; 32] = record[64..96].try_into().unwrap();
            assert_eq!(x25519_public(private), ratchet);
            let next = sign(&Key::new(HMAC_SHA256, &step[32..]), &[2]);
            assert_eq!(&record[96..128], next.as_ref());
            let seed = sign(&Key::new(HMAC_SHA256, &step[32..]), &[1]);
            let keys = hkdf_sha256(&[0; 32], seed.as_ref(), b"WhisperMessageKeys", 80).unwrap();
            let (body, mac) = message.split_at(message.len() - 8);
            let covered = [&typed(me), &typed(them), body].concat();
            assert_eq!(
                &sign(&Key::new(HMAC_SHA256, &keys[32..64]), &covered).as_ref()[..8],
                mac
            );
            // 150 bytes seal into 160, whose length takes two varint bytes.
            assert_eq!(body[36..43], [0x10, 0, 0x18, 0, 0x22, 0xa0, 0x01]);
            assert_eq!(
                aes_cbc(false, &keys[..32], &keys[64..], &body[43..]).unwrap(),
                plain
            );
        }
    }

    #[test]
    fn aes_cbc_vector_and_in_place_decrypt() {
        let key =
            unhex(b"603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4").unwrap();
        let iv = unhex(b"000102030405060708090a0b0c0d0e0f").unwrap();
        let plain = unhex(b"6bc1bee22e409f96e93d7e117393172a").unwrap();
        let sealed = aes_cbc(true, &key, &iv, &plain).unwrap();
        assert_eq!(sealed.len(), 32);
        assert_eq!(
            sealed[..16],
            unhex(b"f58c4c04d6e5f1ba779eabfb5f7bfbd6").unwrap()[..]
        );
        let mut bank = vec![0u8; 512];
        bank[..32].copy_from_slice(&key);
        bank[32..48].copy_from_slice(&iv);
        bank[64..96].copy_from_slice(&sealed);
        let words: Vec<u8> = [0i64, 32, 32, 16, 64, 32]
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .collect();
        bank[200..248].copy_from_slice(&words);
        assert_eq!(invoke(524, [200, 48, 64, 32], &mut bank).unwrap(), 16);
        assert_eq!(bank[64..80], plain[..]);
        bank[64..96].copy_from_slice(&{
            let mut s = sealed.clone();
            s[31] ^= 1;
            s
        });
        assert_eq!(invoke(524, [200, 48, 64, 32], &mut bank).unwrap(), BAD_DATA);
    }

    #[test]
    fn whole_files_are_sealed_and_opened_in_pieces() {
        let dir = std::env::temp_dir().join(format!("mika-seal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (key, iv, mac_key) = ([7u8; 32], [9u8; 16], [3u8; 32]);
        // Empty, exact blocks, the edges of a piece and several pieces.
        for size in [
            0,
            1,
            16,
            FILE_CHUNK - 1,
            FILE_CHUNK,
            FILE_CHUNK + 1,
            700_001,
        ] {
            let plain: Vec<u8> = (0..size).map(|i| (i * 31 % 251) as u8).collect();
            let (a, b, c) = (dir.join("a"), dir.join("b"), dir.join("c"));
            std::fs::write(&a, &plain).unwrap();
            let sums = seal_file(&key, &iv, &mac_key, &a, &b).unwrap();
            // The same bytes the in-memory ciphers give.
            let mut whole = aes_cbc(true, &key, &iv, &plain).unwrap();
            let mut mac = Hmac::<Sha256>::new_from_slice(&mac_key).unwrap();
            mac.update(&iv);
            mac.update(&whole);
            whole.extend(&mac.finalize().into_bytes()[..FILE_MAC]);
            assert_eq!(std::fs::read(&b).unwrap(), whole, "size {size}");
            assert_eq!(sums[..32], Sha256::digest(&plain)[..]);
            assert_eq!(sums[32..], Sha256::digest(&whole)[..]);
            let sum = open_file(&key, &iv, &mac_key, &b, &c).unwrap();
            assert_eq!(sum[..], sums[..32]);
            assert_eq!(std::fs::read(&c).unwrap(), plain);
            // One changed byte, or a missing one: no file at all.
            std::fs::remove_file(&c).unwrap();
            let mut bad = whole.clone();
            bad[size / 2] ^= 1;
            std::fs::write(&b, &bad).unwrap();
            assert!(open_file(&key, &iv, &mac_key, &b, &c).is_none());
            std::fs::write(&b, &whole[..whole.len() - 1]).unwrap();
            assert!(open_file(&key, &iv, &mac_key, &b, &c).is_none());
            assert!(!c.exists());
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// libsignal (WhatsApp phones) does not negate the key; it stores the Edwards
    /// sign bit in the top bit of s. Both sign-bit cases must verify.
    #[test]
    fn xeddsa_verifies_libsignal_sign_bit() {
        use curve25519_dalek::edwards::EdwardsPoint;
        use curve25519_dalek::montgomery::MontgomeryPoint;
        use curve25519_dalek::scalar::Scalar;
        let mut seen = [false; 2];
        for seed in 1u8..=40 {
            let key = clamp_mont([seed; 32]);
            let a = Scalar::from_bytes_mod_order(key);
            let ed = EdwardsPoint::mul_base(&a).compress().to_bytes();
            let sign_bit = ed[31] & 0x80;
            let public = MontgomeryPoint::mul_base(&a).to_bytes();
            let msg = b"account";
            let mut h1 = Sha512::new();
            h1.update([seed; 64]);
            h1.update(msg);
            let r = Scalar::from_bytes_mod_order_wide(&h1.finalize().into());
            let cap_r = EdwardsPoint::mul_base(&r).compress().to_bytes();
            let mut h = Sha512::new();
            h.update(cap_r);
            h.update(ed);
            h.update(msg);
            let s = r + Scalar::from_bytes_mod_order_wide(&h.finalize().into()) * a;
            let mut sig = cap_r.to_vec();
            sig.extend_from_slice(&s.to_bytes());
            sig[63] = (sig[63] & 0x7f) | sign_bit;
            assert!(xeddsa_verify(&public, msg, &sig), "seed {seed}");
            assert!(!xeddsa_verify(&public, b"other", &sig));
            seen[usize::from(sign_bit >> 7)] = true;
        }
        assert_eq!(seen, [true, true]);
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
