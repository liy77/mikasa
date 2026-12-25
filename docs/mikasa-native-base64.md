# Freestanding native Base64

The Mikasa library in `std/native/base64.mika` encodes and decodes bytes without interpreting UTF-8. On Linux x86-64, Astra emits an ELF directly. Running it requires no VM, Rust, Cargo, system linker, or separate `base64` program. The build command itself does not call rustc or Cargo:

```sh
astra build --native --target linux-x86_64 examples/native/base64.mika -o mika-base64
./mika-base64 arquivo.bin > arquivo.b64
./mika-base64 --decode arquivo.b64 > restaurado.bin
cmp arquivo.bin restaurado.bin
```

With no file, or with `-`, it reads standard input. It accepts `-d`/`--decode`, `-e`/`--encode`, and `--` to stop parsing options. Encoded output is canonical RFC 4648 Base64 with the standard alphabet, padding when required, and no line breaks. Decoding rejects spaces, line breaks, URL-safe characters, incorrect padding, nonzero trailing bits, and bytes after padding. Exit status: 0 success, 1 invalid Base64, 2 usage or I/O error. On an invalid stream, preceding valid blocks may already have been written to standard output; discard the output when the status is nonzero. Base64 is not encryption.

The module is bundled with Astra. Import its functions from a native program:

```mika
import { base64_encode_stream, base64_decode_stream } from @base64
```

`base64_encode_stream()` and `base64_decode_stream()` read the current native input and write to standard output. Only the decoder returns a `bool`, indicating validity. The caller chooses standard input or opens the file before the call. During the call, the module reserves bytes `0..152920`, `160000..160320`, `180000..188192` and `200000..331072` of the native byte bank. It processes blocks of up to 64 KiB and carries any incomplete group across short reads. It does not load the entire file into memory.

## Verification and timing

```sh
cargo test --locked -p astra-vm --test native_base64
taskset -c 8 bash examples/native/bench-base64.sh ./mika-base64
```

The test uses Astra to emit the ELF and runs it without `PATH`. It covers RFC 4648 vectors, binary inputs, block boundaries, pipes with short reads, and rejection of noncanonical padding. The benchmark script verifies byte-for-byte equality with GNU coreutils and times the already compiled executables, including I/O and process startup. GNU `base64` is only a reference for this external test.

Linux x86-64, AMD EPYC 9V74, logical CPU 8, GNU coreutils 9.7. Median (range), seven samples after warm-up, 16 MiB of binary input:

| Operation | Native Mikasa | GNU coreutils |
| --- | ---: | ---: |
| Encode | 50.24 ms (49.78–68.68) | 11.40 ms (11.33–12.52) |
| Decode | 64.29 ms (62.09–75.56) | 25.91 ms (23.48–26.38) |

GNU was faster on both operations in this test. The benefits here are runtime independence, stream processing, and canonical validation, not top performance.

### Decoder fast path

The combined check for four sextets accepts the common group all at once. Groups with padding or invalid bytes fall back to strict validation. In a paired run with 32 MiB of binary input and 11 alternating samples after three warm-ups on the same host, median decoding time fell from **115.89 ms to 105.05 ms** (−9.4%). The ranges were 113.86–162.27 ms before and 103.21–115.96 ms after. Encoding is unchanged. Output from both versions was checked against GNU coreutils before measurement.

## Paired update (2026-12-25)

The earlier GNU comparison remains historical. The new decoder processes two common quartets together and retains canonical validation for other cases. WSL2 x86-64, Ryzen 7 5700G, CPU 2, deterministic 16 MiB file, 11 samples and three warmups including I/O and startup. The reference is **uutils coreutils 0.8.0**, not GNU. Median / p95 in ms.

| Operation | Baseline | Current | uutils coreutils |
|---|---:|---:|---:|
| encode | 47.635 / 67.041 | 45.626 / 60.696 | 13.841 / 16.345 |
| decode | 75.803 / 87.554 | 54.981 / 70.124 | 82.576 / 105.888 |

Median decoding time fell 27.5% versus the previous version. Encoding still trails the reference; no new GNU comparison was made in this run. Binary outputs and invalid-input rejections were checked. [base64-native-ab-2026-12-25.json](benchmarks/base64-native-ab-2026-12-25.json).

### Blood library comparison (2026-12-25)

On WSL2 x86-64 (Ryzen 7 5700G, CPU 2), the same deterministic 16 MiB input was processed by the checked-pair Mikasa ELF and release-built Blood 0.0.22 programs using its standard library. Each operation used 20 timed samples after three warmups in randomized order; exact bytes were independently checked before and after each round. Times are end-to-end medians in ms, with output discarded during timing.

| Operation | Mikasa (round 1 / 2) | Blood (round 1 / 2) |
| --- | ---: | ---: |
| Encode | 9.5656 / 8.4860 | 30.6784 / 28.3972 |
| Decode | 15.9888 / 15.4197 | 32.1107 / 27.8226 |

The Mikasa ELF implements both operations in **11,279 bytes**; the separately compiled Blood ELF files each occupy **228,744 bytes** (about 20.3× the Mikasa size). These are executable file sizes, not installed dependency size or peak RAM. Mikasa streams bounded blocks; Blood's programs read the entire file and call its allocating `base64_str` and `base64_decode_vec` APIs. This compares complete valid-file processing, not identical internal algorithms or malformed-input policies, and does not establish a universal speed advantage.

Reproduce with [the comparison harness](../scripts/benchmarks/base64_blood.py), the [encode](../scripts/benchmarks/base64_encode.blood) and [decode](../scripts/benchmarks/base64_decode.blood) fixtures and their build recipe in the [first receipt](benchmarks/base64-blood-first-2026-12-25.json). The [repeat receipt](benchmarks/base64-blood-repeat-2026-12-25.json) retains every sample. The measured Blood binaries were rebuilt from these fixtures and both SHA-256 hashes matched.
