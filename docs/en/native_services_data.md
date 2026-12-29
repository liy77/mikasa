# @data: hashes, key agreement, AEAD, signatures and codecs

[Português (Brasil)](../pt-br/native_services_data.md)

`@data` exposes real binary algorithms through the [shared native gateway](native-services.md), using the same [checked byte bank](native_services_buffer.md) as the other services. It uses production SHA-2, HMAC, HKDF and AES-GCM from AWS-LC, X25519 and XEdDSA from curve25519-dalek, OS-backed secure randomness, miniz zlib compression and zlib-rs decompression. These are the primitives used by Signal-style and Noise-style protocols (for example the WhatsApp Web handshake); it is not a generic Rust API.

## Crypto and Binary classes (recommended)

Import these static utility classes from `@data`. They delegate to the existing managed Buffer functions and the native algorithms; there is no extra cryptographic implementation or global mutable object.

```mika
import { Buffer } from @buffer
import { Crypto, Binary } from @data

func main() {
    input = Buffer::from("abc")
    digest = Crypto::sha256(input)
    hex = Binary::hex_encode(digest)
    println(hex.to_string())
    hex.free()
    digest.free()
    input.free()
}
```

Expected: SHA-256 of abc in lowercase hex (ba7816bf…15ad).

| Static utility | Result |
| --- | --- |
| `Crypto::sha256(input: Buffer) -> Buffer` | owned 32-byte digest Buffer |
| `Crypto::sha512(input: Buffer) -> Buffer` | owned 64-byte digest Buffer |
| `Crypto::random(size: int) -> Buffer` | owned Buffer of cryptographically random bytes |
| `Crypto::hmac_sha256_into(key: Buffer, message: Buffer, output: Buffer) -> int` | 32 tag bytes or negative status |
| `Crypto::x25519_public(private_key: Buffer) -> Buffer` | owned 32-byte Curve25519 public key |
| `Crypto::x25519_shared(private_key: Buffer, public_key: Buffer) -> Buffer` | owned 32-byte shared secret (empty on invalid sizes) |
| `Crypto::hkdf_sha256(salt: Buffer, ikm: Buffer, info: Buffer, length: int) -> Buffer` | owned Buffer of `length` derived bytes (1..8160) |
| `Crypto::aes_gcm_seal(key: Buffer, nonce: Buffer, aad: Buffer, plain: Buffer) -> Buffer` | owned ciphertext followed by the 16-byte tag |
| `Crypto::aes_gcm_open(key: Buffer, nonce: Buffer, aad: Buffer, sealed: Buffer) -> Buffer` | owned plaintext; empty when authentication fails |
| `Crypto::aes_gcm_open_in_place(key: Buffer, nonce: Buffer, aad: Buffer, data: Buffer) -> int` | decrypts `data` into itself and truncates it; returns the plaintext length, or a negative error leaving `data` unchanged. A large message then needs only its own size in the 31 MiB Buffer pool |
| `Crypto::xeddsa_sign(private_key: Buffer, message: Buffer) -> Buffer` | owned 64-byte XEdDSA signature |
| `Crypto::xeddsa_verify(public_key: Buffer, message: Buffer, signature: Buffer) -> bool` | `true` only for a valid signature |
| `Crypto::sha1(input: Buffer) -> Buffer` | owned 20-byte SHA-1 digest (legacy protocols only) |
| `Crypto::aes_ige_encrypt(key: Buffer, iv: Buffer, plain: Buffer) -> Buffer` | owned AES-256-IGE ciphertext (MTProto) |
| `Crypto::aes_ige_decrypt(key: Buffer, iv: Buffer, sealed: Buffer) -> Buffer` | owned AES-256-IGE plaintext |
| `Crypto::mod_pow(base: Buffer, exponent: Buffer, modulus: Buffer) -> Buffer` | owned big-endian `base^exponent mod modulus`, modulus-length |
| `Crypto::pbkdf2_sha256(password: Buffer, salt: Buffer, iterations: int, length: int) -> Buffer` | owned PBKDF2-HMAC-SHA256 key of `length` bytes |
| `Crypto::aes_ctr(key: Buffer, iv: Buffer, data: Buffer) -> Buffer` | owned AES-256-CTR output (encrypts and decrypts) |
| `Crypto::aes_cbc_encrypt(key: Buffer, iv: Buffer, plain: Buffer) -> Buffer` | owned AES-256-CBC ciphertext with PKCS#7 padding |
| `Crypto::aes_cbc_decrypt_in_place(key: Buffer, iv: Buffer, data: Buffer) -> int` | decrypts `data` into itself and strips the padding; returns the plaintext length, or a negative error leaving `data` unchanged |
| `Crypto::hkdf_sha256_each(salt: Buffer, items: Buffer, size: int, info: Buffer, length: int) -> Buffer` | HKDF-SHA256 of every `size`-byte item, `length` bytes each, in one request |
| `Crypto::aes_cbc_decrypt_each(key: Buffer, records: Buffer) -> Buffer` | opens records framed as 4-byte little-endian length, iv and data; plaintexts come back framed the same way, length 0 when one does not open |
| `Crypto::x3dh_seal_each(identity: Buffer, peers: Buffer, plain: Buffer) -> Buffer` | starts a Signal session (X3DH) with each 161-byte peer and seals `plain` for it; length 0 when the signature is not valid |
| `Crypto::seal_file(key, iv, mac: Buffer, source: &str, target: &str) -> Buffer` | AES-256-CBC of a whole file plus the first 10 bytes of HMAC-SHA256(iv, ciphertext); returns SHA-256 of the plain and of the sealed file |
| `Crypto::open_file(key, iv, mac: Buffer, source: &str, target: &str) -> Buffer` | opens what `seal_file` made; the target appears only when it is authentic |
| `Crypto::pqc_keygen() -> Buffer` | new 3649-byte hybrid ML-KEM-768 + X25519 private key |
| `Crypto::pqc_public(private_key: Buffer) -> Buffer` | 1216-byte public key of a hybrid private key |
| `Crypto::pqc_seal(public_key: Buffer, aad: Buffer, plain: Buffer) -> Buffer` | hybrid post-quantum envelope, 1149 bytes longer than `plain` |
| `Crypto::pqc_open_into(private_key: Buffer, aad: Buffer, sealed: Buffer, output: Buffer) -> int` | opens an envelope and trims `output`; negative when it does not authenticate |
| `Crypto::argon2id(password: Buffer, salt: Buffer, memory_kib: int, passes: int, lanes: int, length: int) -> Buffer` | Argon2id password hash |
| `Crypto::constant_time_equal(left: Buffer, right: Buffer) -> bool` | compares secrets without leaking where they differ |
| `Crypto::mldsa65_public(seed: Buffer) -> Buffer` | 1952-byte ML-DSA-65 public key from a 32-byte seed |
| `Crypto::mldsa65_sign(seed: Buffer, message: Buffer) -> Buffer` | 3309-byte ML-DSA-65 signature |
| `Crypto::mldsa65_verify(public_key: Buffer, message: Buffer, signature: Buffer) -> bool` | checks an ML-DSA-65 signature |
| `Binary::hex_encode(input: Buffer) -> Buffer` | owned lowercase hex Buffer |
| `Binary::base64_encode(input: Buffer) -> Buffer` | owned canonical padded Base64 Buffer |
| `Binary::hex_decode_into(input: Buffer, output: Buffer) -> int` | decoded byte count or negative status |
| `Binary::base64_decode_into(input: Buffer, output: Buffer) -> int` | decoded byte count or negative status |
| `Binary::zlib_compress_into(input: Buffer, output: Buffer) -> int` | portable level-1 zlib byte count or negative status |
| `Binary::zlib_decompress_into(input: Buffer, output: Buffer) -> int` | strict zlib decoded bytes or negative status |
| `Binary::zlib_decompress_range_into(input: Buffer, offset: int, output: Buffer) -> int` | decoded bytes from `offset` on (up to the output size); 0 past the end, so any result size can be read in pieces |
| `Binary::gunzip_into(input: Buffer, output: Buffer) -> int` | gzip (RFC 1952) decoded bytes or negative status |

Static helpers returning Buffer allocate a new independent Buffer, which the caller must free. Into helpers write only within an existing output Buffer and retain its capacity; truncate after success as needed. Inputs remain caller-owned. The HMAC managed wrapper `hmac_sha256_into(key,message,output)` is also available directly. Error and capacity rules below remain in effect; allocation and invalid Buffer handle failures are execution diagnostics. These hashes and HMAC are not encryption or password hashing. For configurable compression levels and raw DEFLATE see [Zlib/Deflate classes](native_services_zlib_fast.md).

## API reference

| Op | Signature | Successful return |
| --- | --- | --- |
| 500 | `sha256(offset: int, length: int, output: int, capacity: int) -> int` | 32 digest bytes |
| 501 | `sha512(offset: int, length: int, output: int, capacity: int) -> int` | 64 digest bytes |
| 502 | `secure_random(offset: int, length: int) -> int` | length random bytes |
| 503 | `hmac_sha256(descriptor: int, length: int, output: int, capacity: int) -> int` | 32 authentication-tag bytes |
| 504 | `hex_encode(offset: int, length: int, output: int, capacity: int) -> int` | 2 × length ASCII bytes |
| 505 | `hex_decode(offset: int, length: int, output: int, capacity: int) -> int` | length / 2 binary bytes |
| 506 | `base64_encode(offset: int, length: int, output: int, capacity: int) -> int` | 4 × ceil(length / 3) ASCII bytes |
| 507 | `base64_decode(offset: int, length: int, output: int, capacity: int) -> int` | decoded bytes |
| 508 | `zlib_compress(offset: int, length: int, output: int, capacity: int) -> int` | compressed bytes |
| 509 | `zlib_decompress(offset: int, length: int, output: int, capacity: int) -> int` | decompressed bytes |
| 521 | `pbkdf2_sha256(descriptor: int, length: int, output: int, capacity: int) -> int` | `capacity` derived bytes |
| 522 | `aes_ctr(descriptor: int, length: int, output: int, capacity: int) -> int` | data length |
| 523 | `aes_cbc_encrypt(descriptor: int, length: int, output: int, capacity: int) -> int` | padded length |
| 524 | `aes_cbc_decrypt(descriptor: int, length: int, output: int, capacity: int) -> int` | plaintext length |
| 525 | `zlib_decompress_range(descriptor: int, length: int, output: int, capacity: int) -> int` | inflated bytes written from the offset |
| 526 | `hkdf_sha256_each(descriptor: int, length: int, output: int, capacity: int) -> int` | derived bytes of every item |
| 527 | `aes_cbc_decrypt_each(descriptor: int, length: int, output: int, capacity: int) -> int` | framed plaintext bytes |
| 528 | `x3dh_seal_each(descriptor: int, length: int, output: int, capacity: int) -> int` | framed record bytes |
| 510 | `x25519(descriptor: int, length: int, output: int, capacity: int) -> int` | 32 shared-secret bytes |
| 511 | `aes_gcm_seal(descriptor: int, length: int, output: int, capacity: int) -> int` | data length + 16 bytes |
| 512 | `aes_gcm_open(descriptor: int, length: int, output: int, capacity: int) -> int` | data length − 16 bytes |
| 513 | `hkdf_sha256(descriptor: int, length: int, output: int, capacity: int) -> int` | `capacity` derived bytes |
| 514 | `xeddsa_sign(descriptor: int, length: int, output: int, capacity: int) -> int` | 64 signature bytes |
| 515 | `xeddsa_verify(descriptor: int, length: int) -> int` | 1 valid, 0 invalid |
| 516 | `sha1(offset: int, length: int, output: int, capacity: int) -> int` | 20 digest bytes |
| 517 | `aes_ige_encrypt(descriptor: int, length: int, output: int, capacity: int) -> int` | data length |
| 518 | `aes_ige_decrypt(descriptor: int, length: int, output: int, capacity: int) -> int` | data length |
| 519 | `mod_pow(descriptor: int, length: int, output: int, capacity: int) -> int` | modulus length |
| 520 | `gunzip(offset: int, length: int, output: int, capacity: int) -> int` | decompressed bytes |
| 521 | `pbkdf2_sha256(descriptor: int, length: int, output: int, capacity: int) -> int` | `capacity` derived bytes |
| 522 | `aes_ctr(descriptor: int, length: int, output: int, capacity: int) -> int` | data length |
| 523 | `aes_cbc_encrypt(descriptor: int, length: int, output: int, capacity: int) -> int` | padded length |
| 524 | `aes_cbc_decrypt(descriptor: int, length: int, output: int, capacity: int) -> int` | plaintext length |
| 525 | `zlib_decompress_range(descriptor: int, length: int, output: int, capacity: int) -> int` | inflated bytes written from the offset |
| 526 | `hkdf_sha256_each(descriptor: int, length: int, output: int, capacity: int) -> int` | derived bytes of every item |
| 527 | `aes_cbc_decrypt_each(descriptor: int, length: int, output: int, capacity: int) -> int` | framed plaintext bytes |
| 528 | `x3dh_seal_each(descriptor: int, length: int, output: int, capacity: int) -> int` | framed record bytes |
| 531 | `pqc_keygen(0, 0, output: int, capacity: int) -> int` | 3649 private-key bytes |
| 532 | `pqc_public(offset: int, length: int, output: int, capacity: int) -> int` | 1216 public-key bytes |
| 533 | `pqc_seal(descriptor: int, length: int, output: int, capacity: int) -> int` | data length + 1149 bytes |
| 534 | `pqc_open(descriptor: int, length: int, output: int, capacity: int) -> int` | plaintext length |
| 535 | `argon2id(descriptor: int, length: int, output: int, capacity: int) -> int` | `capacity` derived bytes |
| 536 | `constant_time_equal(descriptor: int, length: int) -> int` | 1 equal, 0 different |
| 537 | `mldsa65_public(offset: int, length: int, output: int, capacity: int) -> int` | 1952 public-key bytes |
| 538 | `mldsa65_sign(descriptor: int, length: int, output: int, capacity: int) -> int` | 3309 signature bytes |
| 539 | `mldsa65_verify(descriptor: int, length: int) -> int` | 1 valid, 0 invalid |

Except random generation, HMAC and the descriptor ops 510–515 and 517–519, 521–522, the arguments describe the input byte range (offset, length) and output byte range (output, capacity). The result is the actual number of bytes written, or a negative status. It can be zero for an empty decoded payload. Input and output ranges are checked before use; output is first computed independently and overlapping input/output ranges are safe. Only the returned number of bytes is written; bytes after that are unchanged.

## Hashes, HMAC and secure randomness

**sha256** and **sha512** write raw binary digests (32 and 64 bytes), not hexadecimal characters. Call hex_encode to turn those bytes into 64 or 128 lowercase hexadecimal characters. SHA-2 is a one-way digest, not encryption, a password hashing scheme or a proof of authenticity by itself.

**hmac_sha256** computes a keyed authentication tag over binary data. The descriptor must be exactly 32 bytes (length = 32) and consist of four little-endian signed i64 words written with buffer_write_i64:

| Descriptor offset | Field |
| --- | --- |
| +0 | key byte offset |
| +8 | key byte length |
| +16 | message byte offset |
| +24 | message byte length |

All four fields describe nonnegative, checked ranges within the bank. The key and message are binary and may contain zero bytes. The tag occupies 32 bytes at output. HMAC authenticates a message using a shared secret; it does not encrypt the message. Avoid printing secrets or storing keys in a shared offset after use; buffer_fill can overwrite a bank range but is not a guarantee of secure erasure of every runtime copy.

**secure_random** writes cryptographically secure bytes from the host cryptographic provider (AWS-LC). It returns the requested length or -1 on provider failure; the destination is zeroed on failure. It has no user seed, is intentionally nondeterministic, and must not be used as a reproducible test RNG.

## Key agreement, key derivation, AEAD and signatures

Ops 510–515 and 517–519, 521–522 take a descriptor of little-endian i64 `(offset, length)` pairs, in the order listed below; `length` must be exactly 16 bytes per pair. Every range is checked against the bank before use.

| Op | Descriptor pairs | Rules |
| --- | --- | --- |
| 510 `x25519` | scalar (32), point (32) | RFC 7748 X25519; the scalar is clamped. Pass the base point (`9` followed by 31 zero bytes) to derive a public key. |
| 511 `aes_gcm_seal` | key (16 or 32), nonce (12), aad, plaintext | AES-128/256-GCM; output is ciphertext followed by the 16-byte tag. |
| 512 `aes_gcm_open` | key (16 or 32), nonce (12), aad, sealed | Returns -3 and leaves the output unchanged when the tag does not authenticate. |
| 513 `hkdf_sha256` | salt, ikm, info | RFC 5869 extract-and-expand; fills the whole output range (1..8160 bytes). |
| 514 `xeddsa_sign` | private key (32), message | XEdDSA over a Curve25519 (Montgomery) private key, with 64 fresh random bytes per signature. |
| 515 `xeddsa_verify` | public key (32), message, signature (64) | Returns 1 or 0; malformed keys or signatures return 0. Like libsignal, the top bit of the last signature byte carries the Edwards sign bit of the key, so signatures from Signal and WhatsApp clients verify. |
| 517/518 `aes_ige_encrypt`/`aes_ige_decrypt` | key (32), iv (32), data | AES-256 in IGE mode as used by Telegram MTProto. `data` must be whole 16-byte blocks; no padding is added. |
| 519 `mod_pow` | base, exponent, modulus | Unsigned big-endian integers; the modulus must be odd (RSA, Diffie-Hellman) and at most 1024 bytes. The result is left-padded to the modulus length. |
| 521 `pbkdf2_sha256` | password, salt, iterations (4 bytes, big-endian) | 1 to 10,000,000 iterations; fills the whole output range (1..1024 bytes). |
| 522 `aes_ctr` | key (32), iv (16), data | AES-256 in CTR mode with a 128-bit big-endian counter starting at `iv`. Any data length; the same call encrypts and decrypts. |
| 523 / 524 `aes_cbc_encrypt` / `aes_cbc_decrypt` | key (32), iv (16), data | AES-256-CBC with PKCS#7 padding (Signal messages, WhatsApp media). Decrypt needs whole 16-byte blocks and valid padding; the output range may be the data range itself. |
| 525 `zlib_decompress_range` | zlib data, offset (8 bytes, little-endian) | Inflates and keeps only the output from `offset`, up to the output capacity; 0 past the end. Reads a result larger than the 31 MiB Buffer pool in pieces: `Binary::zlib_decompress_range_into(input, offset, output)`. |
| 526 `hkdf_sha256_each` | salt, items, info, item size (8 bytes, little-endian) | HKDF-SHA256 of each item; the output range is split evenly between them. |
| 527 `aes_cbc_decrypt_each` | key (32), framed records | AES-256-CBC with PKCS#7 padding per record: 4-byte little-endian length, iv, data. Output uses the same frame; length 0 marks a record that does not open. |
| 528 `x3dh_seal_each` | identity private key (32), peers, plaintext | per peer: identity key, signed prekey, signature (64), one-time prekey and a byte that says if there is one; the output is a 4-byte little-endian length, ephemeral public key, root key, ratchet private key, next chain key and the SignalMessage |
| 529 `seal_file`, 530 `open_file` | key (32), IV (16), MAC key, source path, target path | 64 bytes (plain and sealed SHA-256) or 32 bytes (plain SHA-256) |
| 533 `pqc_seal` | public key (1216), aad, plaintext | ML-KEM-768 (FIPS 203) and ephemeral X25519 secrets are combined with HKDF-SHA256 over a SHA-256 transcript of the header and recipient key. AES-256-GCM authenticates that transcript and `aad`. Layout: version 1, ML-KEM ciphertext (1088), X25519 public (32), nonce (12), ciphertext and tag. |
| 534 `pqc_open` | private key (3649), aad, sealed | Returns -3 when the envelope does not authenticate. The private key is version 1, ML-KEM secret (2400), X25519 secret (32) and the public key. |
| 535 `argon2id` | password, salt (8..1024), parameters (three little-endian i64: memory KiB, passes, lanes) | Argon2id v1.3. Memory 8..1048576 KiB, 1..64 passes, 1..16 lanes, output 16..1024 bytes. |
| 536 `constant_time_equal` | left, right | Constant-time comparison of equal-length inputs. |
| 538 `mldsa65_sign` | seed (32), message | ML-DSA-65 (FIPS 204). The seed is the root secret. |
| 539 `mldsa65_verify` | public key (1952), message, signature (3309) | Returns 1 or 0. |

SHA-1 and AES-IGE exist for protocols that require them, such as MTProto; do not choose them for new designs. `mod_pow` is not constant-time, so use it only on public values or protocol exponents generated for one session.

XEdDSA lets one X25519 identity key both agree keys and sign (the Signal "XEdDSA" construction), so `xeddsa_verify` takes the same 32-byte Montgomery public key returned by `x25519_public`. Never reuse an AES-GCM nonce with the same key; derive per-message nonces from a counter or use 12 fresh random bytes.

```mika
import { Buffer } from @buffer
import { Crypto, Binary } from @data

func main() {
    alice = Crypto::random(32)
    bob = Crypto::random(32)
    alice_pub = Crypto::x25519_public(alice)
    bob_pub = Crypto::x25519_public(bob)
    s1 = Crypto::x25519_shared(alice,bob_pub)
    s2 = Crypto::x25519_shared(bob,alice_pub)
    println(Binary::hex_encode(s1).to_string() == Binary::hex_encode(s2).to_string())

    key = Crypto::hkdf_sha256(Buffer::alloc(32),s1,Buffer::from("demo"),32)
    nonce = Buffer::alloc(12)
    sealed = Crypto::aes_gcm_seal(key,nonce,Buffer::alloc(0),Buffer::from("hello"))
    opened = Crypto::aes_gcm_open(key,nonce,Buffer::alloc(0),sealed)
    println(opened.to_string())

    msg = Buffer::from("signed")
    sig = Crypto::xeddsa_sign(alice,msg)
    println(Crypto::xeddsa_verify(alice_pub,msg,sig))
}
```

Runnable file: [data_curve_aead.mika](../../examples/native/data_curve_aead.mika). Compiled by the default native AOT backend; run it with `mikasa run --services examples/native/data_curve_aead.mika`, which starts the service broker. It prints `true`, `hello` and `true`.

## Encoding and compression

**hex_encode** writes lowercase ASCII hexadecimal; **hex_decode** accepts uppercase or lowercase hexadecimal digits, requires an even input length, and rejects separators, prefixes and whitespace. **base64_encode** writes standard, padded ASCII Base64 using the RFC 4648 alphabet A-Z, a-z, 0-9, + and /. **base64_decode** accepts canonical padded form only: a multiple of four input bytes, legal alphabet, final padding when required, and zero unused bits in the last sextets. It rejects URL-safe variants, whitespace and noncanonical padding.

**zlib_compress** writes one zlib-framed DEFLATE stream (not gzip, ZIP or raw DEFLATE). Compression uses level 1; compressed output can exceed input size and is not required to match another encoder byte-for-byte. **zlib_decompress** enforces the destination capacity before writing and checks the complete frame; truncated, malformed or trailing input is rejected. The direct area and live managed extent bound both encoded and decoded ranges, and the caller must supply a real output capacity even for highly compressible input. The API has no incremental stream state or configurable compression level.

## Errors

| Return or condition | Meaning |
| --- | --- |
| >= 0 | Actual number of bytes written |
| -1 | Secure random provider failed; destination zeroed |
| -3 | Invalid encoding, descriptor length, key/nonce size, failed AES-GCM authentication, or invalid zlib data |
| -6 | Insufficient destination capacity, including zlib expansion beyond it |
| Runtime error / trap | Negative offset or length, overflow, out-of-bank range, invalid ABI operation |

Except the explicit secure-random failure zeroing, negative result codes leave the destination unchanged. Always test a status before reusing it as a length. Unused raw gateway arguments for secure randomness are reserved and must be zero. The gateway is conservatively effectful (io, net, fs, env, process), including hashing and codecs; Pure functions and guarded runs cannot invoke it.

## Example: Crypto and Binary with Buffer

Compute SHA-256 of `abc`, encode the digest as hexadecimal text, and round-trip Base64 using class methods and managed allocation. No arbitrary bank positions.

```mika
import { Buffer } from @buffer
import { Crypto, Binary } from @data

func main() {
    input = Buffer::from("abc")
    digest = Crypto::sha256(input)
    text = Binary::hex_encode(digest)
    println(text.to_string())
    encoded = Binary::base64_encode(input)
    decoded = Buffer::alloc(input.length())
    n = Binary::base64_decode_into(encoded,decoded)
    if n >= 0 {
        decoded.truncate(n)
        println(decoded.to_string() == input.to_string())
    }
    decoded.free()
    encoded.free()
    text.free()
    digest.free()
    input.free()
}
```

Runnable file: [data_buffer_roundtrip.mika](../../examples/native/data_buffer_roundtrip.mika). Prints the known 64-character SHA-256 hex digest and `true` for round-trip success.

## Backends and limits

Available in Astra VM, checked ownership VM, Cranelift JIT (jit feature), and broker-backed native PE/ELF via `astra native-services`. AOT emits actual machine code and uses the shared service broker for these operations; a service-dependent executable is not freestanding. The runtime has no raw pointer access, arbitrary key-storage API, cipher suite beyond AES-GCM, password KDF, streaming hash object or Rust-transpilation fallback. Use trusted local programs; the general service gateway is not a sandbox.

See also [binary bank and descriptors](native_services_buffer.md).

## Managed procedural helpers (compatibility)

These helpers use text or managed objects from [@buffer](native_services_buffer.md), without manually choosing global offsets. Handles and status codes follow the same low-level contract. Functions returning Buffer allocate their output and trap on error. The into variants return status/count.

- `sha256_buffer(data: Buffer) -> Buffer`
- `sha512_buffer(data: Buffer) -> Buffer`
- `hex_buffer(data: Buffer) -> Buffer`
- `base64_buffer(data: Buffer) -> Buffer`
- `random_buffer(size: int) -> Buffer`
- `hex_decode_into(input: Buffer, output: Buffer) -> int`
- `base64_decode_into(input: Buffer, output: Buffer) -> int`
- `zlib_compress_into(input: Buffer, output: Buffer) -> int`
- `zlib_decompress_into(input: Buffer, output: Buffer) -> int`
- `x25519_public_buffer(private_key: Buffer) -> Buffer`
- `x25519_shared_buffer(private_key: Buffer, public_key: Buffer) -> Buffer`
- `hkdf_sha256_buffer(salt: Buffer, ikm: Buffer, info: Buffer, length: int) -> Buffer`
- `aes_gcm_seal_buffer(key: Buffer, nonce: Buffer, aad: Buffer, plain: Buffer) -> Buffer`
- `aes_gcm_open_buffer(key: Buffer, nonce: Buffer, aad: Buffer, sealed: Buffer) -> Buffer`
- `xeddsa_sign_buffer(private_key: Buffer, message: Buffer) -> Buffer`
- `xeddsa_verify_buffer(public_key: Buffer, message: Buffer, signature: Buffer) -> bool`
- `sha1_buffer(data: Buffer) -> Buffer`
- `aes_ige_encrypt_buffer(key: Buffer, iv: Buffer, plain: Buffer) -> Buffer`
- `aes_ige_decrypt_buffer(key: Buffer, iv: Buffer, sealed: Buffer) -> Buffer`
- `mod_pow_buffer(base: Buffer, exponent: Buffer, modulus: Buffer) -> Buffer`
- `gunzip_into(input: Buffer, output: Buffer) -> int`
- `pbkdf2_sha256_buffer(password: Buffer, salt: Buffer, iterations: int, length: int) -> Buffer`
- `hkdf_sha256_each_buffer(salt: Buffer, items: Buffer, size: int, info: Buffer, length: int) -> Buffer`
- `aes_cbc_decrypt_each_buffer(key: Buffer, records: Buffer) -> Buffer`
- `x3dh_seal_each_buffer(identity: Buffer, peers: Buffer, plain: Buffer) -> Buffer`
- `aes_ctr_buffer(key: Buffer, iv: Buffer, data: Buffer) -> Buffer`

```mika
import { Buffer } from @buffer
import { sha256_buffer, hex_buffer } from @data
func main() {
    data = Buffer::from("abc")
    digest = sha256_buffer(data)
    hex = hex_buffer(digest)
    println(hex.to_string())
    hex.free()
    digest.free()
    data.free()
}
```
