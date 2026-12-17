# Freestanding native Base64

[Português (Brasil)](../pt-br/mikasa-native-base64.md)

The Mikasa library in `std/native/base64.mika` encodes and decodes bytes without interpreting UTF-8. On Linux x86-64, Astra emits an ELF directly; no VM, Rust, Cargo, system linker or other `base64` is needed at runtime. The build command itself does not call rustc or Cargo either:

```sh
astra build --native --target linux-x86_64 examples/native/base64.mika -o mika-base64
./mika-base64 arquivo.bin > arquivo.b64
./mika-base64 --decode arquivo.b64 > restaurado.bin
cmp arquivo.bin restaurado.bin
```

With no file, or with `-`, the CLI reads stdin. It accepts `-d`/`--decode`, `-e`/`--encode` and `--` to end option parsing. Encoded output is canonical RFC 4648 Base64 with the standard alphabet, padding when required and no newline. Decoding rejects spaces, line breaks, URL-safe characters, incorrect padding, nonzero trailing bits and bytes after padding. Exit status: 0 for success, 1 for invalid Base64, 2 for usage or I/O errors. Earlier valid blocks may already have reached stdout when the stream proves invalid: discard output if the status is nonzero. Base64 is not encryption.

The module is bundled with Astra. Import its functions from a native program:

```mika
import { base64_encode_stream, base64_decode_stream } from native_base64
```

`base64_encode_stream()` and `base64_decode_stream()` read the current native input and write to stdout; only the latter returns a `bool` indicating validity. The caller selects stdin or opens a file beforehand. During the call, the module reserves bytes `0..152920` and `160000..160256` of the native bank. It processes blocks of up to 64 KiB, preserving incomplete groups across short reads rather than loading the entire file into memory.

## Verification and timing

```sh
cargo test --locked -p astra-vm --test native_base64
taskset -c 8 bash examples/native/bench-base64.sh ./mika-base64
```

The test uses Astra itself to generate the ELF and runs it without `PATH`. It covers RFC 4648 vectors, binary inputs, block boundaries, pipes with short reads and rejection of noncanonical padding. The benchmark checks byte-for-byte equality with GNU coreutils and times the compiled executables, including I/O and startup. GNU `base64` serves only as an external test reference.

Linux x86-64, AMD EPYC 9V74, logical CPU 8, GNU coreutils 9.7. Median (range), seven samples after warmup, 16 MiB binary input:

| Operation | Native Mikasa | GNU coreutils |
| --- | ---: | ---: |
| Encode | 50.24 ms (49.78–68.68) | 11.40 ms (11.33–12.52) |
| Decode | 64.29 ms (62.09–75.56) | 25.91 ms (23.48–26.38) |

GNU was faster in both operations in this test. The benefits here are runtime independence, streaming and canonical validation, not a performance lead.

### Decoder fast path

A combined check accepts four sextets at once for the common case; groups with padding or invalid bytes still undergo strict validation. In a paired run on the same host with 32 MiB of binary data, three warmups and 11 alternating samples, median decode time fell from **115.89 ms to 105.05 ms** (−9.4%). Ranges: 113.86–162.27 ms before and 103.21–115.96 ms after. Encoding was unchanged. Both versions' output was checked against GNU coreutils before timing.
