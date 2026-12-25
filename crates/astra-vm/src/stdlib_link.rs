//! Interpreter primitives for linked-device protocol clients: persistent
//! `wss://` sockets, binary crypto, and QR PNG files. Hex is the wire form
//! because interpreter strings are UTF-8.

use crate::error::RuntimeError;
use crate::value::Value;
use mikasa_syntax::ast::Span;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tungstenite::protocol::Message;
use tungstenite::{client::client_with_config, WebSocket};

pub fn dispatch(
    module: &str,
    name: &str,
    args: &[Value],
    span: Span,
) -> Option<Result<Value, RuntimeError>> {
    let r = match module {
        "wss" => wss(name, args, span),
        "tlsock" | "psock" => sock(module, name, args, span),
        "qr" => qr(name, args, span),
        _ => return None,
    };
    Some(r)
}

pub fn crypto_extra(name: &str, args: &[Value], span: Span) -> Option<Result<Value, RuntimeError>> {
    let r = match name {
        "sha1_hex" | "sha256_hex" | "hmac_sha1_hex" | "hmac_sha256_hex" | "hkdf_sha256"
        | "aes_gcm_seal" | "aes_gcm_open" | "x25519_keygen" | "x25519_shared" | "rand_hex"
        | "aes_ige_encrypt" | "aes_ige_decrypt" | "aes_ctr" | "modpow" | "rsa_raw" | "hex_xor"
        | "hex_concat" | "b64url" | "utf8_hex" | "hex_utf8" | "hex_nbytes" | "hex_slice"
        | "hex_byte" | "hex_u8" | "hex_u16be" | "hex_u24be" | "hex_u32be" | "u16be_at"
        | "u24be_at" | "varint_hex" | "pb_bytes" | "pb_str" | "pb_var" | "pb_msg" | "pb_find"
        | "pb_find_var" | "b64_hex" | "md5_utf8" | "xeddsa_sign" | "xeddsa_verify"
        | "zlib_inflate_hex" => crypto(name, args, span),
        _ => return None,
    };
    Some(r)
}

fn arg_str(args: &[Value], i: usize, span: Span) -> Result<String, RuntimeError> {
    args.get(i)
        .map(|v| v.to_string())
        .ok_or_else(|| RuntimeError::new(format!("argument {i} missing"), span))
}

fn arg_int(args: &[Value], i: usize, span: Span) -> Result<i64, RuntimeError> {
    match args.get(i) {
        Some(Value::Int(n)) => Ok(*n),
        Some(other) => Err(RuntimeError::new(
            format!("argument {i} must be int, got {}", other.type_name()),
            span,
        )),
        None => Err(RuntimeError::new(format!("argument {i} missing"), span)),
    }
}

fn hex_decode(s: &str) -> Result<Vec<u8>, String> {
    let t = s.trim();
    if t.len() % 2 != 0 {
        return Err("hex length must be even".into());
    }
    let mut out = Vec::with_capacity(t.len() / 2);
    let b = t.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let hi = hex_val(b[i])?;
        let lo = hex_val(b[i + 1])?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Ok(out)
}

fn hex_val(c: u8) -> Result<u8, String> {
    match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        _ => Err(format!("invalid hex digit {}", c as char)),
    }
}

fn hex_encode(data: &[u8]) -> String {
    let mut s = String::with_capacity(data.len() * 2);
    for b in data {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn need_hex(args: &[Value], i: usize, span: Span) -> Result<Vec<u8>, RuntimeError> {
    hex_decode(&arg_str(args, i, span)?).map_err(|e| RuntimeError::new(e, span))
}

// ---------------------------------------------------------------------------
// crypto extras
// ---------------------------------------------------------------------------

fn crypto(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    match name {
        "sha1_hex" => {
            use sha1::{Digest, Sha1};
            let data = need_hex(args, 0, span)?;
            Ok(Value::Str(hex_encode(&Sha1::digest(&data))))
        }
        "sha256_hex" => {
            use sha2::{Digest, Sha256};
            let data = need_hex(args, 0, span)?;
            Ok(Value::Str(hex_encode(&Sha256::digest(&data))))
        }
        "hmac_sha1_hex" => {
            use hmac::{Hmac, Mac};
            use sha1::Sha1;
            let key = need_hex(args, 0, span)?;
            let msg = need_hex(args, 1, span)?;
            let mut mac = Hmac::<Sha1>::new_from_slice(&key)
                .map_err(|e| RuntimeError::new(format!("hmac: {e}"), span))?;
            mac.update(&msg);
            Ok(Value::Str(hex_encode(&mac.finalize().into_bytes())))
        }
        "hmac_sha256_hex" => {
            use hmac::{Hmac, Mac};
            use sha2::Sha256;
            let key = need_hex(args, 0, span)?;
            let msg = need_hex(args, 1, span)?;
            let mut mac = Hmac::<Sha256>::new_from_slice(&key)
                .map_err(|e| RuntimeError::new(format!("hmac: {e}"), span))?;
            mac.update(&msg);
            Ok(Value::Str(hex_encode(&mac.finalize().into_bytes())))
        }
        "hkdf_sha256" => {
            let ikm = need_hex(args, 0, span)?;
            let salt = need_hex(args, 1, span)?;
            let info = need_hex(args, 2, span)?;
            let len = arg_int(args, 3, span)?.max(0) as usize;
            let salt_ref = if salt.is_empty() {
                None
            } else {
                Some(salt.as_slice())
            };
            let salt =
                aws_lc_rs::hkdf::Salt::new(aws_lc_rs::hkdf::HKDF_SHA256, salt_ref.unwrap_or(&[]));
            let prk = salt.extract(&ikm);
            let mut out = vec![0u8; len];
            let info_parts = [info.as_slice()];
            prk.expand(&info_parts, HkdfLen(len))
                .and_then(|okm| okm.fill(&mut out))
                .map_err(|_| RuntimeError::new("hkdf failed", span))?;
            Ok(Value::Str(hex_encode(&out)))
        }
        "aes_gcm_seal" => {
            let key = need_hex(args, 0, span)?;
            let nonce = need_hex(args, 1, span)?;
            let aad = need_hex(args, 2, span)?;
            let plain = need_hex(args, 3, span)?;
            aes_gcm(true, &key, &nonce, &aad, &plain, span)
        }
        "aes_gcm_open" => {
            let key = need_hex(args, 0, span)?;
            let nonce = need_hex(args, 1, span)?;
            let aad = need_hex(args, 2, span)?;
            let cipher = need_hex(args, 3, span)?;
            aes_gcm(false, &key, &nonce, &aad, &cipher, span)
        }
        "x25519_keygen" => x25519_from_seed(span),
        "x25519_shared" => {
            let priv_hex = arg_str(args, 0, span)?;
            let pub_hex = arg_str(args, 1, span)?;
            x25519_shared(&priv_hex, &pub_hex, span)
        }
        "aes_ctr" => {
            let key = need_hex(args, 0, span)?;
            let iv = need_hex(args, 1, span)?;
            let data = need_hex(args, 2, span)?;
            Ok(Value::Str(hex_encode(&aes_ctr(&key, &iv, &data, span)?)))
        }
        "rand_hex" => {
            let n = arg_int(args, 0, span)?.clamp(0, 4096) as usize;
            let mut buf = vec![0u8; n];
            aws_lc_rs::rand::fill(&mut buf).map_err(|_| RuntimeError::new("rand failed", span))?;
            Ok(Value::Str(hex_encode(&buf)))
        }
        "aes_ige_encrypt" => {
            let key = need_hex(args, 0, span)?;
            let iv = need_hex(args, 1, span)?;
            let data = need_hex(args, 2, span)?;
            Ok(Value::Str(hex_encode(&aes_ige(
                true, &key, &iv, &data, span,
            )?)))
        }
        "aes_ige_decrypt" => {
            let key = need_hex(args, 0, span)?;
            let iv = need_hex(args, 1, span)?;
            let data = need_hex(args, 2, span)?;
            Ok(Value::Str(hex_encode(&aes_ige(
                false, &key, &iv, &data, span,
            )?)))
        }
        "modpow" => {
            use num_bigint::BigUint;
            let base = BigUint::from_bytes_be(&need_hex(args, 0, span)?);
            let exp = BigUint::from_bytes_be(&need_hex(args, 1, span)?);
            let modulus = BigUint::from_bytes_be(&need_hex(args, 2, span)?);
            if modulus == BigUint::from(0u32) {
                return Err(RuntimeError::new("modpow modulus is zero", span));
            }
            let out = base.modpow(&exp, &modulus);
            Ok(Value::Str(hex_encode(&pad_be(
                &out.to_bytes_be(),
                modulus.bits().div_ceil(8) as usize,
            ))))
        }
        "rsa_raw" => {
            use num_bigint::BigUint;
            let n = BigUint::from_bytes_be(&need_hex(args, 0, span)?);
            let e = BigUint::from_bytes_be(&need_hex(args, 1, span)?);
            let m = BigUint::from_bytes_be(&need_hex(args, 2, span)?);
            if n == BigUint::from(0u32) {
                return Err(RuntimeError::new("rsa modulus is zero", span));
            }
            let out = m.modpow(&e, &n);
            let width = n.bits().div_ceil(8) as usize;
            Ok(Value::Str(hex_encode(&pad_be(&out.to_bytes_be(), width))))
        }
        "hex_xor" => {
            let a = need_hex(args, 0, span)?;
            let b = need_hex(args, 1, span)?;
            if a.len() != b.len() {
                return Err(RuntimeError::new("hex_xor length mismatch", span));
            }
            let out: Vec<u8> = a.iter().zip(b.iter()).map(|(x, y)| x ^ y).collect();
            Ok(Value::Str(hex_encode(&out)))
        }
        "hex_concat" => {
            let a = arg_str(args, 0, span)?;
            let b = arg_str(args, 1, span)?;
            Ok(Value::Str(format!("{a}{b}")))
        }
        "b64url" => {
            let data = need_hex(args, 0, span)?;
            Ok(Value::Str(base64_url(&data)))
        }
        "utf8_hex" => Ok(Value::Str(hex_encode(arg_str(args, 0, span)?.as_bytes()))),
        "hex_utf8" => {
            let data = need_hex(args, 0, span)?;
            Ok(Value::Str(String::from_utf8_lossy(&data).into_owned()))
        }
        "hex_nbytes" => Ok(Value::Int(need_hex(args, 0, span)?.len() as i64)),
        "hex_slice" => {
            let data = need_hex(args, 0, span)?;
            let start = arg_int(args, 1, span)?.max(0) as usize;
            let end = arg_int(args, 2, span)?.max(0) as usize;
            let start = start.min(data.len());
            let end = end.min(data.len()).max(start);
            Ok(Value::Str(hex_encode(&data[start..end])))
        }
        "hex_byte" => {
            let data = need_hex(args, 0, span)?;
            let i = arg_int(args, 1, span)?;
            let b = usize::try_from(i)
                .ok()
                .and_then(|n| data.get(n).copied())
                .map(i64::from)
                .unwrap_or(-1);
            Ok(Value::Int(b))
        }
        "hex_u8" => Ok(Value::Str(format!("{:02x}", arg_int(args, 0, span)? as u8))),
        "hex_u16be" => Ok(Value::Str(format!(
            "{:04x}",
            arg_int(args, 0, span)? as u16
        ))),
        "hex_u24be" => {
            let n = arg_int(args, 0, span)? as u32;
            Ok(Value::Str(format!("{:06x}", n & 0x00ff_ffff)))
        }
        "hex_u32be" => Ok(Value::Str(format!(
            "{:08x}",
            arg_int(args, 0, span)? as u32
        ))),
        "u16be_at" => {
            let data = need_hex(args, 0, span)?;
            let i = arg_int(args, 1, span)?.max(0) as usize;
            if i + 2 > data.len() {
                return Ok(Value::Int(-1));
            }
            Ok(Value::Int(u16::from_be_bytes([data[i], data[i + 1]]) as i64))
        }
        "u24be_at" => {
            let data = need_hex(args, 0, span)?;
            let i = arg_int(args, 1, span)?.max(0) as usize;
            if i + 3 > data.len() {
                return Ok(Value::Int(-1));
            }
            let n = ((data[i] as u32) << 16) | ((data[i + 1] as u32) << 8) | data[i + 2] as u32;
            Ok(Value::Int(n as i64))
        }
        "varint_hex" => Ok(Value::Str(hex_encode(&encode_varint(
            arg_int(args, 0, span)? as u64,
        )))),
        "pb_bytes" => {
            let field = arg_int(args, 0, span)? as u64;
            let data = need_hex(args, 1, span)?;
            Ok(Value::Str(hex_encode(&pb_len(field, &data))))
        }
        "pb_str" => {
            let field = arg_int(args, 0, span)? as u64;
            let data = arg_str(args, 1, span)?;
            Ok(Value::Str(hex_encode(&pb_len(field, data.as_bytes()))))
        }
        "pb_var" => {
            let field = arg_int(args, 0, span)? as u64;
            let n = arg_int(args, 1, span)? as u64;
            let mut out = encode_varint((field << 3) | 0);
            out.extend(encode_varint(n));
            Ok(Value::Str(hex_encode(&out)))
        }
        "pb_msg" => {
            let field = arg_int(args, 0, span)? as u64;
            let data = need_hex(args, 1, span)?;
            Ok(Value::Str(hex_encode(&pb_len(field, &data))))
        }
        "pb_find" => {
            let data = need_hex(args, 0, span)?;
            let field = arg_int(args, 1, span)? as u64;
            Ok(Value::Str(
                pb_find_bytes(&data, field)
                    .map(|b| hex_encode(&b))
                    .unwrap_or_default(),
            ))
        }
        "pb_find_var" => {
            let data = need_hex(args, 0, span)?;
            let field = arg_int(args, 1, span)? as u64;
            Ok(Value::Int(pb_find_varint(&data, field).unwrap_or(-1)))
        }
        "b64_hex" => {
            let data = need_hex(args, 0, span)?;
            Ok(Value::Str(base64_std(&data)))
        }
        "md5_utf8" => {
            use md5::{Digest, Md5};
            let text = arg_str(args, 0, span)?;
            Ok(Value::Str(hex_encode(&Md5::digest(text.as_bytes()))))
        }
        "xeddsa_sign" => {
            let privk = need_hex(args, 0, span)?;
            let msg = need_hex(args, 1, span)?;
            xeddsa_sign(&privk, &msg, span)
        }
        "xeddsa_verify" => {
            let publ = need_hex(args, 0, span)?;
            let msg = need_hex(args, 1, span)?;
            let sig = need_hex(args, 2, span)?;
            Ok(Value::Bool(xeddsa_verify(&publ, &msg, &sig)))
        }
        "zlib_inflate_hex" => {
            let data = need_hex(args, 0, span)?;
            match miniz_oxide::inflate::decompress_to_vec_zlib(&data) {
                Ok(out) => Ok(Value::Str(hex_encode(&out))),
                Err(_) => match miniz_oxide::inflate::decompress_to_vec(&data) {
                    Ok(out) => Ok(Value::Str(hex_encode(&out))),
                    Err(_) => Err(RuntimeError::new("zlib inflate failed", span)),
                },
            }
        }
        _ => Err(RuntimeError::new(
            format!("crypto::{name} not implemented"),
            span,
        )),
    }
}

struct HkdfLen(usize);
impl aws_lc_rs::hkdf::KeyType for HkdfLen {
    fn len(&self) -> usize {
        self.0
    }
}

fn pad_be(bytes: &[u8], width: usize) -> Vec<u8> {
    if bytes.len() >= width {
        return bytes[bytes.len() - width..].to_vec();
    }
    let mut out = vec![0u8; width - bytes.len()];
    out.extend_from_slice(bytes);
    out
}

fn base64_url(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(T[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(T[(n & 63) as usize] as char);
        }
    }
    out
}

fn aes_gcm(
    seal: bool,
    key: &[u8],
    nonce: &[u8],
    aad: &[u8],
    data: &[u8],
    span: Span,
) -> Result<Value, RuntimeError> {
    use aws_lc_rs::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_128_GCM, AES_256_GCM};
    let alg = if key.len() == 16 {
        &AES_128_GCM
    } else if key.len() == 32 {
        &AES_256_GCM
    } else {
        return Err(RuntimeError::new(
            "aes-gcm key must be 16 or 32 bytes",
            span,
        ));
    };
    if nonce.len() != 12 {
        return Err(RuntimeError::new("aes-gcm nonce must be 12 bytes", span));
    }
    let unbound = UnboundKey::new(alg, key).map_err(|_| RuntimeError::new("aes-gcm key", span))?;
    let key = LessSafeKey::new(unbound);
    let nonce = Nonce::try_assume_unique_for_key(nonce)
        .map_err(|_| RuntimeError::new("aes-gcm nonce", span))?;
    if seal {
        let mut buf = data.to_vec();
        key.seal_in_place_append_tag(nonce, Aad::from(aad), &mut buf)
            .map_err(|_| RuntimeError::new("aes-gcm seal failed", span))?;
        Ok(Value::Str(hex_encode(&buf)))
    } else {
        let mut buf = data.to_vec();
        let plain = key
            .open_in_place(nonce, Aad::from(aad), &mut buf)
            .map_err(|_| RuntimeError::new("aes-gcm open failed", span))?;
        Ok(Value::Str(hex_encode(plain)))
    }
}

fn x25519_from_seed(span: Span) -> Result<Value, RuntimeError> {
    let mut seed = [0u8; 32];
    aws_lc_rs::rand::fill(&mut seed).map_err(|_| RuntimeError::new("rand failed", span))?;
    let private =
        aws_lc_rs::agreement::PrivateKey::from_private_key(&aws_lc_rs::agreement::X25519, &seed)
            .map_err(|_| RuntimeError::new("x25519 private", span))?;
    let public = private
        .compute_public_key()
        .map_err(|_| RuntimeError::new("x25519 public", span))?;
    Ok(Value::Str(format!(
        "{}:{}",
        hex_encode(&seed),
        hex_encode(public.as_ref())
    )))
}

fn x25519_shared(priv_hex: &str, pub_hex: &str, span: Span) -> Result<Value, RuntimeError> {
    let seed = hex_decode(priv_hex).map_err(|e| RuntimeError::new(e, span))?;
    let peer = hex_decode(pub_hex).map_err(|e| RuntimeError::new(e, span))?;
    let private =
        aws_lc_rs::agreement::PrivateKey::from_private_key(&aws_lc_rs::agreement::X25519, &seed)
            .map_err(|_| RuntimeError::new("x25519 private", span))?;
    let peer = aws_lc_rs::agreement::UnparsedPublicKey::new(&aws_lc_rs::agreement::X25519, peer);
    let mut secret = [0u8; 32];
    aws_lc_rs::agreement::agree(&private, peer, aws_lc_rs::error::Unspecified, |bytes| {
        if bytes.len() != 32 {
            return Err(aws_lc_rs::error::Unspecified);
        }
        secret.copy_from_slice(bytes);
        Ok(())
    })
    .map_err(|_| RuntimeError::new("x25519 agree failed", span))?;
    Ok(Value::Str(hex_encode(&secret)))
}

fn aes_ctr(key: &[u8], iv: &[u8], data: &[u8], span: Span) -> Result<Vec<u8>, RuntimeError> {
    use aes::cipher::{BlockEncrypt, KeyInit};
    use aes::Aes256;
    if key.len() != 32 || iv.len() != 16 {
        return Err(RuntimeError::new(
            "aes-ctr expects 32-byte key and 16-byte iv",
            span,
        ));
    }
    let cipher = Aes256::new_from_slice(key).map_err(|_| RuntimeError::new("aes-ctr key", span))?;
    let mut counter = [0u8; 16];
    counter.copy_from_slice(iv);
    let mut out = vec![0u8; data.len()];
    let mut offset = 0;
    while offset < data.len() {
        let mut block = counter;
        cipher.encrypt_block((&mut block).into());
        let n = (data.len() - offset).min(16);
        for i in 0..n {
            out[offset + i] = data[offset + i] ^ block[i];
        }
        // increment big-endian counter
        for i in (0..16).rev() {
            counter[i] = counter[i].wrapping_add(1);
            if counter[i] != 0 {
                break;
            }
        }
        offset += n;
    }
    Ok(out)
}

fn aes_ige(
    encrypt: bool,
    key: &[u8],
    iv: &[u8],
    data: &[u8],
    span: Span,
) -> Result<Vec<u8>, RuntimeError> {
    use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
    use aes::Aes256;
    if key.len() != 32 || iv.len() != 32 || data.len() % 16 != 0 {
        return Err(RuntimeError::new(
            "aes-ige expects 32-byte key, 32-byte iv, and a multiple of 16 bytes",
            span,
        ));
    }
    let cipher = Aes256::new_from_slice(key).map_err(|_| RuntimeError::new("aes-ige key", span))?;
    let mut iv1 = iv[..16].to_vec();
    let mut iv2 = iv[16..].to_vec();
    let mut out = vec![0u8; data.len()];
    for (chunk, dest) in data.chunks(16).zip(out.chunks_mut(16)) {
        if encrypt {
            let mut block = [0u8; 16];
            for i in 0..16 {
                block[i] = chunk[i] ^ iv1[i];
            }
            cipher.encrypt_block((&mut block).into());
            for i in 0..16 {
                dest[i] = block[i] ^ iv2[i];
            }
            iv1.copy_from_slice(dest);
            iv2.copy_from_slice(chunk);
        } else {
            let mut block = [0u8; 16];
            for i in 0..16 {
                block[i] = chunk[i] ^ iv2[i];
            }
            cipher.decrypt_block((&mut block).into());
            for i in 0..16 {
                dest[i] = block[i] ^ iv1[i];
            }
            iv1.copy_from_slice(chunk);
            iv2.copy_from_slice(dest);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// wss
// ---------------------------------------------------------------------------

enum Sock {
    Ws(WebSocket<StreamOwned<ClientConnection, TcpStream>>),
    Plain(WebSocket<TcpStream>),
}

fn table() -> &'static Mutex<HashMap<i64, Sock>> {
    static T: OnceLock<Mutex<HashMap<i64, Sock>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(HashMap::new()))
}

fn next_id() -> i64 {
    static N: OnceLock<Mutex<i64>> = OnceLock::new();
    let mut g = N.get_or_init(|| Mutex::new(1)).lock().unwrap();
    let id = *g;
    *g += 1;
    id
}

fn last_error() -> &'static Mutex<String> {
    static E: OnceLock<Mutex<String>> = OnceLock::new();
    E.get_or_init(|| Mutex::new(String::new()))
}

fn set_err(msg: impl Into<String>) {
    *last_error().lock().unwrap() = msg.into();
}

fn wss(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    let name = name.strip_prefix("wss_").unwrap_or(name);
    match name {
        "connect" => {
            let url = arg_str(args, 0, span)?;
            let timeout_ms = if args.len() > 1 {
                arg_int(args, 1, span)?
            } else {
                12_000
            };
            let origin = if args.len() > 2 {
                arg_str(args, 2, span)?
            } else {
                String::new()
            };
            match connect_ws(&url, timeout_ms, &origin) {
                Ok(id) => {
                    set_err("");
                    Ok(Value::Int(id))
                }
                Err(e) => {
                    set_err(e);
                    Ok(Value::Int(0))
                }
            }
        }
        "send" => {
            let handle = arg_int(args, 0, span)?;
            let payload = need_hex(args, 1, span)?;
            Ok(Value::Bool(send_ws(handle, payload)))
        }
        "recv" => {
            let handle = arg_int(args, 0, span)?;
            let timeout_ms = if args.len() > 1 {
                arg_int(args, 1, span)?
            } else {
                50
            };
            Ok(Value::Str(recv_ws(handle, timeout_ms)))
        }
        "close" => {
            let handle = arg_int(args, 0, span)?;
            table().lock().unwrap().remove(&handle);
            Ok(Value::Unit)
        }
        "alive" => {
            let handle = arg_int(args, 0, span)?;
            Ok(Value::Bool(table().lock().unwrap().contains_key(&handle)))
        }
        "error" => Ok(Value::Str(last_error().lock().unwrap().clone())),
        _ => Err(RuntimeError::new(
            format!("wss::{name} not implemented"),
            span,
        )),
    }
}

fn connect_ws(url: &str, timeout_ms: i64, origin: &str) -> Result<i64, String> {
    let parsed = url::Url::parse(url).map_err(|e| e.to_string())?;
    if !matches!(parsed.scheme(), "ws" | "wss") {
        return Err("url must be ws:// or wss://".into());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "missing host".to_string())?
        .to_string();
    let port = parsed.port_or_known_default().ok_or("missing port")?;
    let timeout = Duration::from_millis(timeout_ms.max(1) as u64);
    let deadline = Instant::now() + timeout;
    let mut tcp = None;
    let mut last = "connect failed".to_string();
    for addr in (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
    {
        let left = deadline.saturating_duration_since(Instant::now());
        match TcpStream::connect_timeout(&addr, left.max(Duration::from_millis(1))) {
            Ok(s) => {
                tcp = Some(s);
                break;
            }
            Err(e) => last = e.to_string(),
        }
    }
    let tcp = tcp.ok_or(last)?;
    tcp.set_read_timeout(Some(timeout)).ok();
    tcp.set_write_timeout(Some(timeout)).ok();
    tcp.set_nodelay(true).ok();

    let request = {
        let mut req = tungstenite::handshake::client::Request::builder()
            .uri(url)
            .header("Host", parsed.host_str().unwrap_or(""))
            .header("Connection", "Upgrade")
            .header("Upgrade", "websocket")
            .header("Sec-WebSocket-Version", "13")
            .header(
                "Sec-WebSocket-Key",
                tungstenite::handshake::client::generate_key(),
            );
        if !origin.is_empty() {
            req = req.header("Origin", origin);
        }
        req.body(()).map_err(|e| e.to_string())?
    };

    let id = next_id();
    if parsed.scheme() == "wss" {
        let mut roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let _ = &mut roots;
        let config =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|e| e.to_string())?
                .with_root_certificates(RootCertStore::from_iter(
                    webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
                ))
                .with_no_client_auth();
        let name = ServerName::try_from(host).map_err(|e| e.to_string())?;
        let conn = ClientConnection::new(Arc::new(config), name).map_err(|e| e.to_string())?;
        let tls = StreamOwned::new(conn, tcp);
        let (ws, _) = client_with_config(request, tls, None).map_err(|e| e.to_string())?;
        table().lock().unwrap().insert(id, Sock::Ws(ws));
    } else {
        let (ws, _) = client_with_config(request, tcp, None).map_err(|e| e.to_string())?;
        table().lock().unwrap().insert(id, Sock::Plain(ws));
    }
    Ok(id)
}

fn send_ws(handle: i64, payload: Vec<u8>) -> bool {
    let mut table = table().lock().unwrap();
    let Some(sock) = table.get_mut(&handle) else {
        set_err("socket is closed");
        return false;
    };
    let result = match sock {
        Sock::Ws(ws) => ws.send(Message::Binary(payload.into())),
        Sock::Plain(ws) => ws.send(Message::Binary(payload.into())),
    };
    match result {
        Ok(()) => true,
        Err(e) => {
            set_err(e.to_string());
            false
        }
    }
}

fn recv_ws(handle: i64, timeout_ms: i64) -> String {
    let mut table = table().lock().unwrap();
    let Some(sock) = table.get_mut(&handle) else {
        return String::new();
    };
    let timeout = Duration::from_millis(timeout_ms.max(1) as u64);
    match sock {
        Sock::Ws(ws) => {
            let _ = ws.get_mut().get_mut().set_read_timeout(Some(timeout));
            read_msg_tls(ws)
        }
        Sock::Plain(ws) => {
            let _ = ws.get_mut().set_read_timeout(Some(timeout));
            read_msg_plain(ws)
        }
    }
}

fn read_msg_tls(ws: &mut WebSocket<StreamOwned<ClientConnection, TcpStream>>) -> String {
    match ws.read() {
        Ok(Message::Binary(b)) => hex_encode(&b),
        Ok(Message::Text(t)) => hex_encode(t.as_bytes()),
        Ok(Message::Ping(_)) | Ok(Message::Pong(_)) | Ok(Message::Frame(_)) => String::new(),
        Ok(Message::Close(_)) => {
            set_err("peer closed");
            String::new()
        }
        Err(tungstenite::Error::Io(e))
            if e.kind() == std::io::ErrorKind::TimedOut
                || e.kind() == std::io::ErrorKind::WouldBlock =>
        {
            String::new()
        }
        Err(e) => {
            set_err(e.to_string());
            String::new()
        }
    }
}

fn read_msg_plain(ws: &mut WebSocket<TcpStream>) -> String {
    match ws.read() {
        Ok(Message::Binary(b)) => hex_encode(&b),
        Ok(Message::Text(t)) => hex_encode(t.as_bytes()),
        Ok(_) => String::new(),
        Err(tungstenite::Error::Io(e))
            if e.kind() == std::io::ErrorKind::TimedOut
                || e.kind() == std::io::ErrorKind::WouldBlock =>
        {
            String::new()
        }
        Err(e) => {
            set_err(e.to_string());
            String::new()
        }
    }
}

// ---------------------------------------------------------------------------
// tlsock — persistent TLS byte streams (Telegram MTProto)
// ---------------------------------------------------------------------------

struct TlsSock {
    stream: StreamOwned<ClientConnection, TcpStream>,
    pending: Vec<u8>,
}

fn sock(module: &str, name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    let name = name
        .strip_prefix("psock_")
        .or_else(|| name.strip_prefix("tlsock_"))
        .unwrap_or(name);
    match name {
        "connect" => {
            let host = arg_str(args, 0, span)?;
            let port = arg_int(args, 1, span)?;
            let timeout_ms = if args.len() > 2 {
                arg_int(args, 2, span)?
            } else {
                12_000
            };
            let result = if module == "psock" {
                connect_plain(&host, port as u16, timeout_ms)
            } else {
                connect_tls(&host, port as u16, timeout_ms)
            };
            match result {
                Ok(id) => {
                    set_err("");
                    Ok(Value::Int(id))
                }
                Err(e) => {
                    set_err(e);
                    Ok(Value::Int(0))
                }
            }
        }
        "send" => {
            let handle = arg_int(args, 0, span)?;
            let payload = need_hex(args, 1, span)?;
            Ok(Value::Bool(send_tls(handle, &payload)))
        }
        "recv" => {
            let handle = arg_int(args, 0, span)?;
            let timeout_ms = if args.len() > 1 {
                arg_int(args, 1, span)?
            } else {
                50
            };
            let max = if args.len() > 2 {
                arg_int(args, 2, span)?.clamp(1, 1 << 20) as usize
            } else {
                65536
            };
            Ok(Value::Str(recv_tls(handle, timeout_ms, max)))
        }
        "close" => {
            let handle = arg_int(args, 0, span)?;
            byte_table().lock().unwrap().remove(&handle);
            Ok(Value::Unit)
        }
        "alive" => {
            let handle = arg_int(args, 0, span)?;
            Ok(Value::Bool(
                byte_table().lock().unwrap().contains_key(&handle),
            ))
        }
        "error" => Ok(Value::Str(last_error().lock().unwrap().clone())),
        _ => Err(RuntimeError::new(
            format!("{module}::{name} not implemented"),
            span,
        )),
    }
}

enum ByteSock {
    Tls(TlsSock),
    Plain { stream: TcpStream, pending: Vec<u8> },
}

fn byte_table() -> &'static Mutex<HashMap<i64, ByteSock>> {
    static T: OnceLock<Mutex<HashMap<i64, ByteSock>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(HashMap::new()))
}

fn connect_plain(host: &str, port: u16, timeout_ms: i64) -> Result<i64, String> {
    let timeout = Duration::from_millis(timeout_ms.max(1) as u64);
    let deadline = Instant::now() + timeout;
    let mut tcp = None;
    let mut last = "connect failed".to_string();
    for addr in (host, port).to_socket_addrs().map_err(|e| e.to_string())? {
        let left = deadline.saturating_duration_since(Instant::now());
        match TcpStream::connect_timeout(&addr, left.max(Duration::from_millis(1))) {
            Ok(s) => {
                tcp = Some(s);
                break;
            }
            Err(e) => last = e.to_string(),
        }
    }
    let tcp = tcp.ok_or(last)?;
    tcp.set_read_timeout(Some(timeout)).ok();
    tcp.set_write_timeout(Some(timeout)).ok();
    tcp.set_nodelay(true).ok();
    let id = next_id();
    byte_table().lock().unwrap().insert(
        id,
        ByteSock::Plain {
            stream: tcp,
            pending: Vec::new(),
        },
    );
    Ok(id)
}

fn connect_tls(host: &str, port: u16, timeout_ms: i64) -> Result<i64, String> {
    let timeout = Duration::from_millis(timeout_ms.max(1) as u64);
    let deadline = Instant::now() + timeout;
    let mut tcp = None;
    let mut last = "connect failed".to_string();
    for addr in (host, port).to_socket_addrs().map_err(|e| e.to_string())? {
        let left = deadline.saturating_duration_since(Instant::now());
        match TcpStream::connect_timeout(&addr, left.max(Duration::from_millis(1))) {
            Ok(s) => {
                tcp = Some(s);
                break;
            }
            Err(e) => last = e.to_string(),
        }
    }
    let tcp = tcp.ok_or(last)?;
    tcp.set_read_timeout(Some(timeout)).ok();
    tcp.set_write_timeout(Some(timeout)).ok();
    tcp.set_nodelay(true).ok();
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(RootCertStore::from_iter(
                webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
            ))
            .with_no_client_auth();
    let name = ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
    let mut conn = ClientConnection::new(Arc::new(config), name).map_err(|e| e.to_string())?;
    let mut tcp = tcp;
    while conn.is_handshaking() {
        conn.complete_io(&mut tcp).map_err(|e| e.to_string())?;
    }
    let id = next_id();
    byte_table().lock().unwrap().insert(
        id,
        ByteSock::Tls(TlsSock {
            stream: StreamOwned::new(conn, tcp),
            pending: Vec::new(),
        }),
    );
    Ok(id)
}

fn send_tls(handle: i64, payload: &[u8]) -> bool {
    let mut table = byte_table().lock().unwrap();
    let Some(sock) = table.get_mut(&handle) else {
        set_err("socket is closed");
        return false;
    };
    let result = match sock {
        ByteSock::Tls(s) => s.stream.write_all(payload).and_then(|_| s.stream.flush()),
        ByteSock::Plain { stream, .. } => stream.write_all(payload).and_then(|_| stream.flush()),
    };
    match result {
        Ok(()) => true,
        Err(e) => {
            set_err(e.to_string());
            false
        }
    }
}

fn recv_tls(handle: i64, timeout_ms: i64, max: usize) -> String {
    let mut table = byte_table().lock().unwrap();
    let Some(sock) = table.get_mut(&handle) else {
        return String::new();
    };
    let timeout = Duration::from_millis(timeout_ms.max(1) as u64);
    match sock {
        ByteSock::Tls(s) => {
            let _ = s.stream.get_mut().set_read_timeout(Some(timeout));
            read_pending_tls(s, max)
        }
        ByteSock::Plain { stream, pending } => {
            let _ = stream.set_read_timeout(Some(timeout));
            read_pending_plain(stream, pending, max)
        }
    }
}

fn read_pending_tls(sock: &mut TlsSock, max: usize) -> String {
    if sock.pending.is_empty() {
        let mut buf = vec![0u8; max];
        match sock.stream.read(&mut buf) {
            Ok(0) => {
                set_err("peer closed");
                return String::new();
            }
            Ok(n) => sock.pending.extend_from_slice(&buf[..n]),
            Err(e)
                if e.kind() == std::io::ErrorKind::TimedOut
                    || e.kind() == std::io::ErrorKind::WouldBlock =>
            {
                return String::new();
            }
            Err(e) => {
                set_err(e.to_string());
                return String::new();
            }
        }
    }
    let n = sock.pending.len().min(max);
    hex_encode(&sock.pending.drain(..n).collect::<Vec<_>>())
}

fn read_pending_plain(stream: &mut TcpStream, pending: &mut Vec<u8>, max: usize) -> String {
    if pending.is_empty() {
        let mut buf = vec![0u8; max];
        match stream.read(&mut buf) {
            Ok(0) => {
                set_err("peer closed");
                return String::new();
            }
            Ok(n) => pending.extend_from_slice(&buf[..n]),
            Err(e)
                if e.kind() == std::io::ErrorKind::TimedOut
                    || e.kind() == std::io::ErrorKind::WouldBlock =>
            {
                return String::new();
            }
            Err(e) => {
                set_err(e.to_string());
                return String::new();
            }
        }
    }
    let n = pending.len().min(max);
    hex_encode(&pending.drain(..n).collect::<Vec<_>>())
}

fn encode_varint(mut n: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let mut b = (n & 0x7f) as u8;
        n >>= 7;
        if n != 0 {
            b |= 0x80;
        }
        out.push(b);
        if n == 0 {
            break;
        }
    }
    out
}

fn pb_len(field: u64, data: &[u8]) -> Vec<u8> {
    let mut out = encode_varint((field << 3) | 2);
    out.extend(encode_varint(data.len() as u64));
    out.extend_from_slice(data);
    out
}

fn read_varint(data: &[u8], mut i: usize) -> Option<(u64, usize)> {
    let mut n = 0u64;
    let mut shift = 0;
    while i < data.len() && shift < 64 {
        let b = data[i];
        i += 1;
        n |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            return Some((n, i));
        }
        shift += 7;
    }
    None
}

fn pb_find_bytes(data: &[u8], want: u64) -> Option<Vec<u8>> {
    let mut i = 0;
    while i < data.len() {
        let (key, next) = read_varint(data, i)?;
        i = next;
        let field = key >> 3;
        match key & 7 {
            0 => {
                let (_, next) = read_varint(data, i)?;
                i = next;
            }
            1 => i = i.checked_add(8)?,
            2 => {
                let (len, next) = read_varint(data, i)?;
                i = next;
                let end = i.checked_add(len as usize)?;
                if end > data.len() {
                    return None;
                }
                if field == want {
                    return Some(data[i..end].to_vec());
                }
                i = end;
            }
            5 => i = i.checked_add(4)?,
            _ => return None,
        }
        if i > data.len() {
            return None;
        }
    }
    None
}

fn pb_find_varint(data: &[u8], want: u64) -> Option<i64> {
    let mut i = 0;
    while i < data.len() {
        let (key, next) = read_varint(data, i)?;
        i = next;
        let field = key >> 3;
        match key & 7 {
            0 => {
                let (n, next) = read_varint(data, i)?;
                i = next;
                if field == want {
                    return Some(n as i64);
                }
            }
            1 => i = i.checked_add(8)?,
            2 => {
                let (len, next) = read_varint(data, i)?;
                i = next.checked_add(len as usize)?;
            }
            5 => i = i.checked_add(4)?,
            _ => return None,
        }
        if i > data.len() {
            return None;
        }
    }
    None
}

fn base64_std(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(T[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(T[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn clamp_mont(mut k: [u8; 32]) -> [u8; 32] {
    k[0] &= 248;
    k[31] &= 127;
    k[31] |= 64;
    k
}

fn xeddsa_sign(privk: &[u8], msg: &[u8], span: Span) -> Result<Value, RuntimeError> {
    use curve25519_dalek::edwards::EdwardsPoint;
    use curve25519_dalek::scalar::Scalar;
    use sha2::{Digest, Sha512};
    if privk.len() != 32 {
        return Err(RuntimeError::new(
            "xeddsa private key must be 32 bytes",
            span,
        ));
    }
    let mut k = [0u8; 32];
    k.copy_from_slice(privk);
    let k = clamp_mont(k);
    let scalar = Scalar::from_bytes_mod_order(k);
    let point = EdwardsPoint::mul_base(&scalar);
    let mut a_bytes = point.compress().to_bytes();
    let mut a = scalar;
    if a_bytes[31] & 0x80 != 0 {
        a = -scalar;
        a_bytes[31] &= 0x7f;
    }
    let mut z = [0u8; 64];
    aws_lc_rs::rand::fill(&mut z).map_err(|_| RuntimeError::new("rand failed", span))?;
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
    let h_scalar = Scalar::from_bytes_mod_order_wide(&h.finalize().into());
    let s = r + h_scalar * a;
    let mut sig = [0u8; 64];
    sig[..32].copy_from_slice(&r_point);
    sig[32..].copy_from_slice(&s.to_bytes());
    Ok(Value::Str(hex_encode(&sig)))
}

fn xeddsa_verify(publ: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    use curve25519_dalek::edwards::{CompressedEdwardsY, EdwardsPoint};
    use curve25519_dalek::montgomery::MontgomeryPoint;
    use curve25519_dalek::scalar::Scalar;
    use sha2::{Digest, Sha512};
    if publ.len() != 32 || sig.len() != 64 {
        return false;
    }
    let mut u = [0u8; 32];
    u.copy_from_slice(publ);
    let mont = MontgomeryPoint(u);
    let Some(point) = mont.to_edwards(0) else {
        return false;
    };
    let a_bytes = point.compress().to_bytes();
    let mut r_bytes = [0u8; 32];
    r_bytes.copy_from_slice(&sig[..32]);
    let mut s_bytes = [0u8; 32];
    s_bytes.copy_from_slice(&sig[32..]);
    if s_bytes[31] & 0xe0 != 0 {
        return false;
    }
    let Some(r_point) = CompressedEdwardsY(r_bytes).decompress() else {
        return false;
    };
    let s = Scalar::from_bytes_mod_order(s_bytes);
    let mut h = Sha512::new();
    h.update(r_bytes);
    h.update(a_bytes);
    h.update(msg);
    let h_scalar = Scalar::from_bytes_mod_order_wide(&h.finalize().into());
    let check = EdwardsPoint::mul_base(&s) - point * h_scalar;
    check.compress().to_bytes() == r_point.compress().to_bytes()
}

// ---------------------------------------------------------------------------
// qr
// ---------------------------------------------------------------------------

fn qr(name: &str, args: &[Value], span: Span) -> Result<Value, RuntimeError> {
    match name {
        "png" => {
            let path = arg_str(args, 0, span)?;
            let payload = arg_str(args, 1, span)?;
            Ok(Value::Bool(write_qr_png(&path, &payload)))
        }
        _ => Err(RuntimeError::new(
            format!("qr::{name} not implemented"),
            span,
        )),
    }
}

fn write_qr_png(path: &str, payload: &str) -> bool {
    let code = match qrcode::QrCode::new(payload.as_bytes()) {
        Ok(c) => c,
        Err(e) => {
            set_err(e.to_string());
            return false;
        }
    };
    let img = code
        .render::<image::Luma<u8>>()
        .quiet_zone(true)
        .min_dimensions(280, 280)
        .build();
    if let Some(parent) = std::path::Path::new(path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    img.save(path).is_ok()
}

// Silence unused import if TcpStream methods are only used through StreamOwned.
#[allow(dead_code)]
fn _touch(s: &mut TcpStream) {
    let _ = s.flush();
    let mut buf = [0u8; 0];
    let _ = s.read(&mut buf);
}
