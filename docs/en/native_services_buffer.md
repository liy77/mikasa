# native_buffer: checked binary memory

[Português (Brasil)](../pt-br/native_services_buffer.md)

`native_buffer` is a source library over the Astra byte-bank primitives. Use named imports; no address returned by the library is a pointer. It is the shared binary memory used by [native_data](native_services_data.md), [native_net](native_services_net.md), [native_io](native_services_io.md), and the other [native services](native-services.md).

## API reference

| Signature | Result |
| --- | --- |
| `buffer_get(offset: int) -> int` | 0..255 |
| `buffer_set(offset: int, value: int) -> void` | Unit |
| `buffer_fill(offset: int, length: int, value: int) -> void` | Unit |
| `buffer_copy(dest: int, src: int, length: int) -> void` | Unit |
| `buffer_write_text(offset: int, value: &str) -> int` | UTF-8 bytes |
| `buffer_write_i64(offset: int, value: int) -> void` | Unit |
| `buffer_read_i64(offset: int) -> int` | signed i64 |

- **buffer_get** reads one unsigned byte and returns it as an integer; **buffer_set** replaces exactly one byte. Values must be in 0..255.
- **buffer_fill** sets every byte in the half-open range [offset, offset + length) to the supplied value. Zero length changes nothing, but the offset and byte value must still be valid.
- **buffer_copy** copies exactly length bytes from src to dest. Both ranges are validated before copying. It has memmove semantics, so overlapping regions work in either direction, including identical regions.
- **buffer_write_text** copies the UTF-8 bytes of the string, including embedded NUL if present, and returns their count. It neither appends a terminator nor returns a character count. The complete range is checked before writing.
- **buffer_write_i64** writes exactly eight bytes in little-endian two's-complement representation. **buffer_read_i64** reverses this format, preserving every signed 64-bit value, including -9223372036854775808 and 9223372036854775807. Unaligned offsets work.

## Memory and descriptors

The private bank contains 1,048,576 bytes, numbered 0 through 1,048,575, and starts zeroed on each execution. A range is valid only if offset and length are nonnegative and their sum does not exceed 1,048,576; the one-past-end offset is allowed only for an empty range. A single byte needs an offset below the end. Signed integer overflow, out-of-range accesses, and values outside 0..255 are runtime errors (native executions trap); there is no negative return status for these failures. No arbitrary memory, OS descriptor or borrowed pointer is exposed.

Use explicit nonoverlapping offsets for active records and reserve output capacity before calling another library. Writing an i64 at 16 occupies bytes 16..23. The value 72623859790382856 (0x0102030405060708) is stored as 08 07 06 05 04 03 02 01. Descriptors consist of these eight-byte words in the order specified by each service. Buffer storage is not typed or automatically allocated; the programmer chooses offsets and tracks lengths.

## Example

```mika
import { buffer_get, buffer_set, buffer_fill, buffer_copy, buffer_write_text, buffer_write_i64, buffer_read_i64 } from native_buffer

func main() {
    buffer_fill(0,8,0)
    buffer_set(0,255)
    buffer_set(1,128)
    buffer_copy(4,0,2)
    println(buffer_get(4))
    println(buffer_get(5))
    buffer_write_i64(16,-9223372036854775807 - 1)
    println(buffer_read_i64(16))
    println(buffer_write_text(32,"é"))
    println(buffer_get(32))
    println(buffer_get(33))
}
```

Expected output, one value per line: 255, 128, -9223372036854775808, 2, 195, 169. The last three values show that é occupies two UTF-8 bytes. The checked primitives and full signed-width round trip are covered by `native_service_vmjit.rs` in the Astra integration tests.

## Backends and limits

Available through `astra run`, `astra run --owned`, `astra jit` (Cranelift feature), and direct AOT (`astra native`, real PE/ELF). When combined with other libraries that use the gateway, use `astra native-services` with the runtime broker. The services command rejects a buffer-only program because it needs no gateway. VM/JIT executions reset the bank between invocations; freestanding programs start with a new process bank. These operations have the io effect even when only memory is read, and are not permitted in Pure or guarded execution. The bank is not a thread-safe shared-memory abstraction, does not resize, and is not a Rust-transpilation fallback.

Next: [binary data processing](native_services_data.md).
