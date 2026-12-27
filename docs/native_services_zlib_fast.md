# Fast zlib and DEFLATE (@zlib_fast)

[English](en/native_services_zlib_fast.md) · [Português (Brasil)](pt-br/native_services_zlib_fast.md)

Use `@zlib_fast` for real buffer-based compression in Astra VM, owned VM, JIT and brokered native AOT. It uses libdeflate 1.27.1 with a reusable compressor per host thread and level, adaptively choosing miniz at level 1 for highly repetitive inputs and falling back to libdeflate if necessary to fit the destination. The zlib-rs 0.6.10 inflater and private scratch buffer are reused, preserving strict input-consumption validation. These are compiled native compression engines, not a subprocess or simulated codec. The freestanding `@zlib` module remains independently available for direct native AOT, and `@zlib_bytes` keeps its byte-vector API and existing limits (miniz level-1 encoder, strict zlib-rs decoder). `@data` uses the same portable zlib codec.

## Zlib and Deflate classes (recommended)

`Zlib` configures RFC 1950 framed compression; `Deflate` configures raw RFC 1951. Each instance holds its own immutable-by-convention compression level. It is a configuration value, not a stream or native resource handle; it needs no free. The existing fast managed functions and all checked output limits remain unchanged.

```mika
import { Buffer } from @buffer
import { Zlib } from @zlib_fast

func main() {
    codec = Zlib::with_level(9)
    input = Buffer::from("Mikasa Mikasa Mikasa")
    packed = Buffer::alloc(128)
    n = codec.compress_into(input,packed)
    if n > 0 {
        packed.truncate(n)
        decoded = Buffer::alloc(input.length())
        size = codec.decompress_into(packed,decoded)
        if size >= 0 {
            decoded.truncate(size)
            println(decoded.to_string())
        }
        decoded.free()
    }
    packed.free()
    input.free()
}
```

Expected: the original string. For raw DEFLATE, import `Deflate` and use the same methods on a Deflate instance; its output is not a zlib-framed stream and has no built-in checksum.

| Factory / method (both classes) | Contract |
| --- | --- |
| `new(level: int)`, `with_level(level: int)` | configuration holding a requested level |
| `fast()`, `best()` | configurations for levels 1 and 12 respectively |
| `level() -> int` | configured compression level |
| `valid() -> bool` | true if the level is 0–12 |
| `compress_into(input: Buffer, output: Buffer) -> int` | byte count or existing negative status; uses configured level |
| `decompress_into(input: Buffer, output: Buffer) -> int` | exact byte count or existing negative status; validates config, level does not affect decoding |

An invalid configuration returns -4 from either transform. Buffers are caller-owned and output length remains capacity until truncate after success. Changing configuration means creating another value (no global mutable level). The shared runtime reuses its codec internally where possible. See the [class integration fixture](../examples/native/compression_archive_classes.mika) for independent Zlib/Deflate configurations.

## Managed Buffer functions (procedural compatibility)

Use the Buffer object from `@buffer` rather than manually reserving bank offsets or writing descriptors. Allocate an output buffer with enough capacity, check the returned count/status, and truncate only after success. The input and output must be different allocations for nonempty ranges. These wrappers preserve the same compression and negative status codes as the low-level functions and accept valid managed regions throughout the managed pool (including above the legacy 884736 scratch boundary).

```mika
import { Buffer } from @buffer
import { zlib_fast_compress_level_into, zlib_fast_decompress_into } from @zlib_fast

func main() {
    input = Buffer::from("Mikasa Mikasa Mikasa")
    packed = Buffer::alloc(128)
    n = zlib_fast_compress_level_into(input,packed,9)
    if n > 0 {
        packed.truncate(n)
        decoded = Buffer::alloc(input.length())
        size = zlib_fast_decompress_into(packed,decoded)
        if size >= 0 {
            decoded.truncate(size)
            println(decoded.to_string())
        }
        decoded.free()
    }
    packed.free()
    input.free()
}
```

Expected: the original string. For arbitrary binary data use Buffer.get / Buffer.to_bytes instead of interpreting it as text. Free each caller-owned buffer once when done. No wrapper frees your input/output; temporary descriptors are released internally. A Buffer's current length is its usable capacity; `truncate(n)` cannot grow it, so allocate a fresh buffer to increase capacity. Allocation or stale handle errors are diagnostics, separate from codec status values.

| Function | Meaning / success |
| --- | --- |
| `zlib_fast_compress_into(input: Buffer, output: Buffer) -> int` | zlib compression level 1; returns bytes written |
| `zlib_fast_compress_level_into(input: Buffer, output: Buffer, level: int) -> int` | zlib compression level 0–12 |
| `zlib_fast_decompress_into(input: Buffer, output: Buffer) -> int` | strict zlib decoding; returns decoded bytes |
| `deflate_compress_into(input: Buffer, output: Buffer) -> int` | raw DEFLATE compression level 1 |
| `deflate_compress_level_into(input: Buffer, output: Buffer, level: int) -> int` | raw DEFLATE level 0–12 |
| `deflate_decompress_into(input: Buffer, output: Buffer) -> int` | strict raw DEFLATE decoding |

The managed wrappers internally use the full-bank aliases 816–821. The original raw-offset opcodes 810–815 and `zlib_buffer_limit()` remain unchanged. The `zlib_fast_` prefix distinguishes these functions from `@data`'s portable zlib Buffer wrappers.

## Tutorial: compress, decode, validate with Zlib

Allocate a managed input and output Buffer, configure `Zlib` with a compression level and truncate the packed Buffer to the actual returned size before decoding.

```mika
import { Buffer } from @buffer
import { Zlib } from @zlib_fast

func main() {
    codec = Zlib::with_level(9)
    input = Buffer::from("Mikasa Mikasa Mikasa Mikasa")
    packed = Buffer::alloc(128)
    n = codec.compress_into(input,packed)
    println(n > 0)
    if n > 0 {
        packed.truncate(n)
        decoded = Buffer::alloc(input.length())
        size = codec.decompress_into(packed,decoded)
        println(size == input.length())
        if size >= 0 {
            decoded.truncate(size)
            println(decoded.to_string() == input.to_string())
        }
        decoded.free()
    }
    packed.free()
    input.free()
}
```

Runnable file: [zlib_buffer_roundtrip.mika](../examples/native/zlib_buffer_roundtrip.mika). Three checks print `true`.

Use level 1 for speed, 6–9 for stronger compression and 10–12 for more expensive searches. Level 0 stores without compression. Higher levels can be much slower and do not guarantee smaller output for every input. The original descriptor (two little-endian i64 fields: input offset and length) remains part of the low-level reference.

## API

All arguments and returns are int. The library keeps the standalone zlib bank limit and non-overlapping range contract. It writes output only after success.

| Op | Function | Success |
| ---: | --- | --- |
| — | `zlib_buffer_limit()` | 884736, exclusive end of usable range |
| 810 | `zlib_compress(src,len,dst,capacity)` | compressed byte count (level 1, RFC 1950) |
| 811 | `zlib_decompress(src,len,dst,capacity)` | decoded byte count (RFC 1950) |
| 812 | `zlib_compress_level(descriptor,dst,capacity,level)` | compressed byte count; levels 0–12 |
| 813 | `deflate_compress(src,len,dst,capacity)` | raw RFC 1951 byte count (level 1) |
| 814 | `deflate_decompress(src,len,dst,capacity)` | decoded byte count (raw RFC 1951) |
| 815 | `deflate_compress_level(descriptor,dst,capacity,level)` | raw RFC 1951 byte count; levels 0–12 |

For level selection the source descriptor is 16 bytes, two i64 words `[src,len]`. All referenced spans including that descriptor must fit below offset 884736; empty ranges may begin at the boundary. Source and destination must not overlap. No raw pointers enter the API. Compression uses real DEFLATE; zlib adds the RFC 1950 wrapper and Adler-32. Raw DEFLATE has no intrinsic checksum; use zlib or ZIP if integrity checking is required. The decoder accepts a single complete frame, rejects trailing/concatenated data, checks the zlib checksum, and never expands beyond caller capacity. Preset dictionaries, gzip and incremental streams are not provided by these wrappers.

| Negative status | Meaning |
| ---: | --- |
| -1 | invalid/truncated/corrupt stream, trailing data or compression failure |
| -2 | insufficient destination capacity |
| -3 | preset zlib dictionary required and unsupported |
| -4 | invalid/overlapping ranges, descriptor or level |

Zero is a valid decoded size for an empty stream. No destination bytes are changed on an error. Compression can expand already incompressible data, so reserve space for overhead and always check the result.

## Reproducible codec benchmark

```sh
cargo build --locked --release --manifest-path scripts/bench-zlib-fast/Cargo.toml
python scripts/bench-zlib-fast/compare.py scripts/bench-zlib-fast/target/release/mikasa-zlib-benchmark --runs 31
```

On Windows add .exe to the executable path. The script builds deterministic repetition, JSON Lines, pseudorandom and mixed corpora, validates byte-for-byte round trips, runs three warmups and 31 measured trials per cell. It reports median MiB/s (input bytes), p95 milliseconds, output size and out/in ratio. All decoders receive identical reference zlib streams. Rust timings exclude process startup; the system column measures Python's compiled zlib runtime (the recorded machine reported zlib-ng 1.3.1). The libdeflate reuse cells reuse a compressor as the runtime does. This measures codec internals, not ASTRA broker or VM overhead; machine load, CPU and compiler profile matter.

Recorded release comparison, Windows x86-64, median throughput (MiB/s) / output bytes at level 1:

| Corpus (input bytes) | Prior miniz | New libdeflate reused | System zlib-ng |
| --- | ---: | ---: | ---: |
| Repetition (524288) | 3080.7 / 3809 | 528.2 / 1680 | 2649.7 / 6382 |
| JSON Lines (373846) | 350.1 / 59627 | 364.4 / 56005 | 403.6 / 83264 |
| Pseudorandom (524288) | 65.2 / 524790 | 104.9 / 524339 | 48.9 / 553026 |
| Mixed (528384) | 238.9 / 104808 | 328.3 / 102893 | 313.9 / 109585 |

Strict zlib-rs decoding measured ~539 MiB/s against miniz ~339 on JSON Lines, ~560 vs ~537 on mixed, ~864 vs ~811 on repetition and ~263 vs ~281 on pseudorandom. The result is workload-specific: libdeflate level 1 was about 1.6× faster than miniz on pseudorandom and 1.37× on mixed, but substantially slower on repetition while producing a smaller stream. System zlib-ng sometimes wins. There is no universal speed guarantee; test your actual corpus. For very repetitive inputs, the retained miniz-backed `@data`/vector compressor remains an option.

## Execution and related formats

Run trusted source using `astra run FILE.mika`, `astra run --owned FILE.mika`, `astra jit FILE.mika` (feature jit), or `astra native-services FILE.mika` for a real PE/ELF guest with native broker. Standalone `astra native` has the older [freestanding zlib](astra-native-zlib.md); the fast service requires the companion runtime. See the [complete compression and ZIP example](../examples/native/compression_zip.mika), [ZIP archive API](native_services_zip.md) and [portable vector zlib](astra-portable-zlib.md). To save data to a file, use [native I/O](native_services_io.md); this codec itself does not perform filesystem access.

## Paired production codec benchmark (2026-12-25)

The earlier table is historical. Windows x86-64, Ryzen 7 5700G; 31 paired samples and three warmups. Release build of actual production sources versus e36c9e2, excluding IPC/VM/process startup; all streams decoded and validated byte for byte. Median / p95 in ms.

| Corpus | Operation / level | Input bytes | Baseline | Current | Output bytes old / new |
|---|---|---:|---:|---:|---:|
| repetition | encode / 1 | 524288 | 0.397 / 0.626 | 0.225 / 0.318 | 1680 / 3809 |
| repetition | encode / 9 | 524288 | 1.006 / 1.139 | 0.996 / 1.093 | 1599 / 1599 |
| repetition | encode / 12 | 524288 | 9.147 / 13.904 | 8.964 / 13.835 | 1599 / 1599 |
| repetition | decode / 1 | 524288 | 0.196 / 0.380 | 0.031 / 0.054 | 524288 / 524288 |
| json-lines | encode / 1 | 373846 | 0.552 / 0.853 | 0.537 / 0.853 | 56005 / 56005 |
| json-lines | encode / 9 | 373846 | 12.799 / 19.881 | 12.695 / 15.320 | 44920 / 44920 |
| json-lines | encode / 12 | 373846 | 55.879 / 63.356 | 57.467 / 66.323 | 42301 / 42301 |
| json-lines | decode / 1 | 373846 | 0.280 / 0.328 | 0.175 / 0.223 | 373846 / 373846 |
| random | encode / 1 | 524288 | 3.530 / 4.463 | 3.466 / 4.289 | 524339 / 524339 |
| random | encode / 9 | 524288 | 4.941 / 5.613 | 5.075 / 5.766 | 524339 / 524339 |
| random | encode / 12 | 524288 | 10.659 / 13.039 | 10.414 / 15.618 | 524339 / 524339 |
| random | decode / 1 | 524288 | 0.025 / 0.028 | 0.018 / 0.021 | 524288 / 524288 |
| mixed | encode / 1 | 528384 | 0.782 / 1.263 | 0.756 / 1.240 | 102893 / 102893 |
| mixed | encode / 9 | 528384 | 2.237 / 2.618 | 2.238 / 2.626 | 101920 / 101920 |
| mixed | encode / 12 | 528384 | 19.489 / 26.042 | 19.567 / 23.393 | 101893 / 101893 |
| mixed | decode / 1 | 528384 | 0.377 / 0.488 | 0.264 / 0.287 | 528384 / 528384 |

Repetitive level 1 was 1.77× faster, with a larger stream (1680 → 3809 bytes). Levels 9/12 retain the encoder and vary by sample. Decoding was 6.33× faster for repetitions, 1.60× for JSON, 1.38× for random and 1.43× for mixed. No universal guarantee; choose level and capacity for actual data. [zlib-fast-production-ab-2026-12-25.json](benchmarks/zlib-fast-production-ab-2026-12-25.json).

`python scripts/bench-zlib-fast/production_ab.py --baseline e36c9e2 --workspace /path/to/scratch`
