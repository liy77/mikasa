# @data: hashes, authentication, random bytes and codecs

[Português (Brasil)](../pt-br/native_services_data.md)

`@data` exposes real binary algorithms through the [shared native gateway](native-services.md), using the same [1 MiB byte bank](native_services_buffer.md) as the other services. It uses production SHA-2, HMAC, OS-backed secure randomness, miniz zlib compression and zlib-rs decompression; it is not an encryption or generic Rust API.

## Crypto and Binary classes (recommended)

Import these static utility classes from `@data`. They delegate to the existing managed Buffer functions and the native algorithms; there is no extra cryptographic implementation or global mutable object.

```mika
import { Buffer } from @buffer
import { Crypto, Binary } from @data

func main() {
    input = Buffer::from("abc")
    digest = Crypto::sha256(input)
    hex = Binary::hexEncode(digest)
    println(hex.toString())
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
| `Crypto::hmacSha256Into(key: Buffer, message: Buffer, output: Buffer) -> int` | 32 tag bytes or negative status |
| `Binary::hexEncode(input: Buffer) -> Buffer` | owned lowercase hex Buffer |
| `Binary::base64Encode(input: Buffer) -> Buffer` | owned canonical padded Base64 Buffer |
| `Binary::hexDecodeInto(input: Buffer, output: Buffer) -> int` | decoded byte count or negative status |
| `Binary::base64DecodeInto(input: Buffer, output: Buffer) -> int` | decoded byte count or negative status |
| `Binary::zlibCompressInto(input: Buffer, output: Buffer) -> int` | portable level-1 zlib byte count or negative status |
| `Binary::zlibDecompressInto(input: Buffer, output: Buffer) -> int` | strict zlib decoded bytes or negative status |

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

Except random generation and HMAC, the arguments describe the input byte range (offset, length) and output byte range (output, capacity). The result is the actual number of bytes written, or a negative status. It can be zero for an empty decoded payload. Input and output ranges are checked before use; output is first computed independently and overlapping input/output ranges are safe. Only the returned number of bytes is written; bytes after that are unchanged.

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

## Encoding and compression

**hex_encode** writes lowercase ASCII hexadecimal; **hex_decode** accepts uppercase or lowercase hexadecimal digits, requires an even input length, and rejects separators, prefixes and whitespace. **base64_encode** writes standard, padded ASCII Base64 using the RFC 4648 alphabet A-Z, a-z, 0-9, + and /. **base64_decode** accepts canonical padded form only: a multiple of four input bytes, legal alphabet, final padding when required, and zero unused bits in the last sextets. It rejects URL-safe variants, whitespace and noncanonical padding.

**zlib_compress** writes one zlib-framed DEFLATE stream (not gzip, ZIP or raw DEFLATE). Compression uses level 1; compressed output can exceed input size and is not required to match another encoder byte-for-byte. **zlib_decompress** enforces the destination capacity before writing and checks the complete frame; truncated, malformed or trailing input is rejected. The 1 MiB bank limits both encoded and decoded ranges, and the caller must supply a real output capacity even for highly compressible input. The API has no incremental stream state or configurable compression level.

## Errors

| Return or condition | Meaning |
| --- | --- |
| >= 0 | Actual number of bytes written |
| -1 | Secure random provider failed; destination zeroed |
| -3 | Invalid encoding, HMAC descriptor length, or invalid zlib data |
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
    text = Binary::hexEncode(digest)
    println(text.toString())
    encoded = Binary::base64Encode(input)
    decoded = Buffer::alloc(input.length())
    n = Binary::base64DecodeInto(encoded,decoded)
    if n >= 0 {
        decoded.truncate(n)
        println(decoded.toString() == input.toString())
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

Available in Astra VM, checked ownership VM, Cranelift JIT (jit feature), and broker-backed native PE/ELF via `astra native-services`. AOT emits actual machine code and uses the shared service broker for these operations; a service-dependent executable is not freestanding. The runtime has no raw pointer access, arbitrary key-storage API, generic cipher suite, password KDF, streaming hash object or Rust-transpilation fallback. Use trusted local programs; the general service gateway is not a sandbox.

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

```mika
import { Buffer } from @buffer
import { sha256_buffer, hex_buffer } from @data
func main() {
    data = Buffer::from("abc")
    digest = sha256_buffer(data)
    hex = hex_buffer(digest)
    println(hex.toString())
    hex.free()
    digest.free()
    data.free()
}
```
