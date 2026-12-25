# Zlib in native Astra

[Portuguese edition](pt-br/astra-native-zlib.md)

The `zlib` library compresses and decompresses bytes in RFC 1950 format (zlib with DEFLATE and Adler-32). It runs in the native Linux x86-64 executable without Rust, Cargo, a VM, a helper process or an external compression library at build time or runtime.

```sh
astra build --native examples/native/zlib_filter.mika -o zlib-filter
printf 'lua lua lua\n' | ./zlib-filter c > message.z
./zlib-filter d < message.z
```

The [sample program](../examples/native/zlib_filter.mika) limits input to 400,000 bytes and output to 484,736 bytes. It emits no partial output on error.

<a id="use-dentro-de-um-programa-mikasa"></a>

## Use in a Mikasa program

```mika
import { zlib_compress, zlib_decompress, zlib_buffer_limit } from @zlib

#[needs(io)]
func int compress_buffer(input_size: int) {
    return zlib_compress(0, input_size, 400000, zlib_buffer_limit() - 400000)
}
```

- `zlib_compress(src, len, dst, capacity)` writes a zlib stream and returns its size.
- `zlib_decompress(src, len, dst, capacity)` accepts stored, fixed-Huffman and dynamic-Huffman blocks and returns the decompressed byte count.
- `zlib_buffer_limit()` returns 884,736, the exclusive end of caller space in the native byte bank. The library uses the rest as scratch space. Both supplied regions must fit in caller space and must not overlap.

These addresses are **byte-bank offsets**, not pointers. Negative results are `-1` for invalid or truncated data or trailing bytes, `-2` for insufficient output capacity, `-3` for a preset dictionary and `-4` for invalid regions. The output may have changed on error.

Before reporting success, the decoder checks the header, canonical trees, back-reference distances, declared window and checksum. Its fast table uses at most nine bits; ten- to fifteen-bit codes use the canonical tree directly. Caller capacity is a hard limit even for highly expanding input. Each call processes a single stream; gzip, raw DEFLATE, preset dictionaries and incremental operation are unsupported. Compression uses LZ77 with fixed Huffman coding and switches to stored blocks when fixed coding would not fit or would be larger. This API requires the **native Linux x86-64** byte bank; neither the VM/JIT nor the transpiler exports it yet.

<a id="medição-reproduzível"></a>

## Reproducible measurement

```sh
ASTRA=astra ./scripts/bench_zlib_native.sh 21
```

Unlike the program itself, the measurement script uses Node 20+ and a C compiler linked against system zlib. First it cross-checks each implementation's output with the other. It also tests the Mikasa decoder against reference-generated stored, fixed, dynamic and Huffman-only (no LZ77) vectors. It times 21 runs per cell in alternating order, including process startup, reading and writing. Both sides decompress the same stream produced by C zlib at `Z_BEST_SPEED`. Times below are median / p95 in milliseconds from a run pinned to one x86-64 core:

| Data | Input bytes | Compressed bytes Mikasa / C | Compress Mikasa | Compress C | Decompress Mikasa | Decompress C |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Repetitions | 288,000 | 3,112 / 1,603 | 1.707 / 2.267 | 1.730 / 2.285 | 1.225 / 1.687 | 1.477 / 2.088 |
| JSON Lines | 170,470 | 33,466 / 22,604 | 2.594 / 2.769 | 1.802 / 2.204 | 2.452 / 2.782 | 1.516 / 1.866 |
| Pseudorandom bytes | 320,000 | 320,031 / 320,106 | 15.377 / 16.794 | 7.897 / 8.273 | 1.365 / 2.207 | 1.745 / 2.186 |

The native decoder had lower median times for repetitions and pseudorandom bytes. C compression was faster on JSON Lines and pseudorandom input and compressed structured and repetitive data more tightly. The measurement includes process overhead and is not representative of all formats, compression levels or workloads.

The freestanding @zlib remains available without a companion runtime. For the new accelerated codec with levels 0–12, ZIP archives and shared Astra service backends, see [fast zlib and DEFLATE](native_services_zlib_fast.md).

## Native performance update (2026-12-25)

The earlier table is historical. The current implementation combines symbol bits and uses a lazy length-code cache. A conservative distributed sample identifies poorly compressible input and selects stored blocks only if the complete stream fits; otherwise the normal encoder is retained. Format, checksum and limits are unchanged.

Paired WSL2 Linux x86-64 measurement, Ryzen 7 5700G, logical CPU 2, 21 samples and three warmups. Old/new ELF emitted by the same compiler; C zlib 1.3.1 at Z_BEST_SPEED. Includes startup and I/O. Median / p95 in ms; compressed output bytes (old / current / C).

| Corpus | Operation | Input bytes | Baseline | Current | C zlib | Output bytes |
|---|---|---:|---:|---:|---:|---:|
| repetitive | compress | 288000 | 3.167 / 4.425 | 3.116 / 3.620 | 3.963 / 5.154 | 3112 / 3112 / 1603 |
| repetitive | decompress | 288000 | 2.428 / 3.346 | 2.095 / 2.491 | 3.345 / 3.862 | — |
| jsonl | compress | 170470 | 3.575 / 4.800 | 3.166 / 4.363 | 3.844 / 4.743 | 33466 / 33466 / 22604 |
| jsonl | decompress | 170470 | 3.288 / 3.828 | 2.832 / 4.380 | 3.216 / 3.502 | — |
| noisy | compress | 320000 | 15.457 / 25.015 | 6.546 / 7.951 | 8.293 / 10.173 | 320031 / 320031 / 320106 |
| noisy | decompress | 320000 | 2.147 / 2.915 | 2.047 / 3.749 | 3.221 / 3.983 | — |

Pseudorandom compression was 2.36× faster than the prior version with unchanged output size. All six medians improved, without a universal speed guarantee. Streams were validated byte for byte. [zlib-native-ab-2026-12-25.json](benchmarks/zlib-native-ab-2026-12-25.json).
