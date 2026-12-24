# Binary zlib in the VM and transpiler

[Português (Brasil)](../pt-br/astra-portable-zlib.md)

`zlib_bytes` operates on byte vectors, including zero bytes and values above 127. Both functions return `Result<Vec<u8>, string>`:

```mika
import { zlib_compress_bytes, zlib_decompress_bytes } from @zlib_bytes

func main() {
    compressed = zlib_compress_bytes(vec![0, 255, 65]).unwrap()
    original = zlib_decompress_bytes(compressed, 3).unwrap()
    println(original[1]) // 255
}
```

Decode with the smallest output limit your program can accept. Compression input is limited to 1 MiB; already-compressed input may be up to 1 MiB + 64 KiB. The requested output limit ranges from zero to 2 MiB. The decoder reports an error for truncation, a bad checksum, trailing data or an attempt to exceed capacity. It does not accept gzip, raw DEFLATE, concatenated streams or preset dictionaries.

The VM and the generated Rust project use the same code: `miniz_oxide` 0.8.9 with the project lockfile, without subprocesses or FFI. The VM embeds the library and runs without Cargo; the transpiler adds the dependency to the Rust project only if the source imports `zlib_bytes`.

For native Linux x86-64 Astra, use the byte-bank-based [Mikasa zlib library](astra-native-zlib.md). The two interfaces interoperate through RFC 1950 but take different parameter types.
