# @buffer: checked binary memory

[Português (Brasil)](../pt-br/native_services_buffer.md)

`@buffer` is a source library over the Astra byte-bank primitives. Use named imports; no address returned by the library is a pointer. It is the shared binary memory used by [@data](native_services_data.md), [@net](native_services_net.md), [@io](native_services_io.md), and the other [native services](native-services.md).

## Managed Buffer (recommended)

`Buffer` encapsulates binary storage without manual offsets. `Buffer::alloc` creates zeroed bytes; `Buffer::from` takes UTF-8 text and `Buffer::from_bytes` takes a `Vec<int>` (0..255).

```mika
import { Buffer } from @buffer
func main() {
    message = Buffer::from("olá")
    println(message.length())
    println(message.to_string())
    values = Buffer::alloc(8)
    values.write_int64_le(0,-42)
    println(values.read_int64_le(0))
    values.free()
    message.free()
}
```

### Methods
- `valid()`: nonthrowing liveness query, false for freed aliases or unknown handles.
- `is_utf8()`: checks the complete UTF-8 sequence without throwing; true for a valid empty Buffer, false for invalid bytes or a stale handle.
- `length()`, `get(index)`, `set(index,value)`: size and checked byte access.
- `fill(value)`, `write(text,index)`: fill and write text.
- `wipe(index,count)`: zero part of a Buffer.
- `write_range(text,first,after,index)`: write part of a text.
- `read_int64_le(index)`, `write_int64_le(index,value)`: signed 64-bit integer.
- `to_string()`, `to_bytes()`: strict UTF-8 of any Buffer size or copied vector. Native service programs have a 128 MiB text arena.
- `text_range(first,after)`: strict UTF-8 of part of a Buffer, without a new allocation.
- `slice(first,after)`, `copy_to(target,target_index,source_index,count)`: independent slice and overlap-safe copy.
- `truncate(size)`, `free()`: shrink, or release and zero; all aliases become invalid after release.
The managed pool is 31 MiB total and up to 4,096 live allocations. IDs are never reused. Remaining allocations are discarded on exit. When mixing raw and managed calls, keep manually chosen offsets below 1,048,576. The raw API has a 32 MiB physical bank and freestanding AOT; service calls can access only the first MiB and the live managed extent; managed Buffer uses `astra native-services` in PE/ELF. The pool is not shared across threads. Native service programs on Windows and Linux share the byte bank with the launcher and resolve the size, place and liveness of live buffers without a call to it.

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

The private bank contains 33,554,432 bytes, numbered 0 through 33,554,431, and starts zeroed on each execution. A range is valid only if offset and length are nonnegative and their sum does not exceed 33,554,432; the one-past-end offset is allowed only for an empty range. A single byte needs an offset below the end. Signed integer overflow, out-of-range accesses, and values outside 0..255 are runtime errors (native executions trap); there is no negative return status for these failures. No arbitrary memory, OS descriptor or borrowed pointer is exposed.

Use explicit nonoverlapping offsets for active records and reserve output capacity before calling another library. Writing an i64 at 16 occupies bytes 16..23. The value 72623859790382856 (0x0102030405060708) is stored as 08 07 06 05 04 03 02 01. Descriptors consist of these eight-byte words in the order specified by each service. Raw bank storage is not typed or automatically allocated; the programmer chooses offsets and tracks lengths. Managed Buffer handles allocation separately.

## Example with managed classes

Expected output: 255, 128, -9223372036854775808, 2, 195, 169. Each Buffer owns its own allocation. Copying via slice is independent; the raw regression `native_service_vmjit.rs` still covers direct byte-bank primitives.

```mika
import { Buffer } from @buffer

func main() {
    bytes = Buffer::from_bytes([255,128])
    copy = bytes.slice(0,bytes.length())
    println(copy.get(0))
    println(copy.get(1))
    signed = Buffer::alloc(8)
    signed.write_int64_le(0,-9223372036854775807 - 1)
    println(signed.read_int64_le(0))
    encoded = Buffer::from("é")
    println(encoded.length())
    println(encoded.get(0))
    println(encoded.get(1))
    encoded.free()
    signed.free()
    copy.free()
    bytes.free()
}
```

Runnable file: [buffer_class_values.mika](../../examples/native/buffer_class_values.mika).

## Backends and limits

Available through `astra run`, `astra run --owned`, `astra jit` (Cranelift feature), and direct AOT (`astra native`, real PE/ELF). When combined with other libraries that use the gateway, use `astra native-services` with the runtime broker. The services command rejects the old raw-only buffer program because it needs no gateway; the managed Buffer uses the gateway. VM/JIT executions reset the bank between invocations; freestanding programs start with a new process bank. These operations have the io effect even when only memory is read, and are not permitted in Pure or guarded execution. The bank is not a thread-safe shared-memory abstraction, does not resize, and is not a Rust-transpilation fallback.

Next: [binary data processing](native_services_data.md).
