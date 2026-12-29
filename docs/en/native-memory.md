# Checked memory operations (@mem, @alloc, @ptr)

[Português (Brasil)](../pt-br/native-memory.md)

These source-only APIs operate on owned Vec<int> byte sequences and logical
offsets, without system allocator calls, host services or foreign pointers.
The same portable source is intended for the checked VM, generated Rust and
standalone Native AOT. This is not Rust's raw pointer or arbitrary allocator
API. Generated Rust resolves the [real Rust modules](precise-stdlib.md) instead.

| Module | Function | Result |
| --- | --- | --- |
| @mem | is_aligned_offset(offset, alignment) | Whether a nonnegative offset satisfies positive power-of-two alignment |
| @mem | padding_needed_for(offset, alignment) | Logical padding bytes |
| @mem | align_up(offset, alignment) | Round up logical offset, rejecting overflow |
| @mem | array_layout_size(element_size, alignment, count) | Padded stride times count, checked |
| @mem | checked_range(length, offset, count) | Whether a half-open range fits without overflowing |
| @alloc | alloc_byte_limit() | 65,536 logical bytes |
| @alloc | alloc_zeroed_bytes(size) | New zeroed vector |
| @alloc | alloc_filled_bytes(size, byte) | New vector filled with byte 0–255 |
| @alloc | resize_bytes(&data, size) | New owned vector, preserving prefix and zero-extending |
| @ptr | read_byte(&data, offset) | Byte value |
| @ptr | read_i64_le(&data, offset) | Signed 64-bit little-endian integer (8 bytes) |
| @ptr | write_byte(&data, offset, value) | New vector with one byte replaced |
| @ptr | write_i64_le(&data, offset, value) | New vector with eight bytes replaced |
| @ptr | copy_within_bytes(&data, source, target, count) | New vector with overlapping copy from original snapshot |
| @ptr | zero_range_bytes(&data, offset, count) | New vector with a zero-filled range |

Alignment is logical arithmetic, not a guarantee about the vector's actual
address or another type's ABI. Each logical byte is held in an int element;
underlying heap limits still apply. No uninitialized memory or native
allocation handle is exposed. Normal vector lifetime rules reclaim memory.

All input bytes are validated (size ≤ 65,536 and elements 0–255). Offsets
and counts are checked before allocation/indexing. Zero-length ranges at
the end are valid. The borrowed original is unchanged even on success;
the caller chooses whether to replace it. Zeroing a copy is not secure
erasure of the original memory.

Result error codes: 1 invalid size/range/index, 2 invalid byte, 3 invalid
alignment, 4 signed integer overflow.

```mikasa
import { alloc_zeroed_bytes } from @alloc
import { write_byte } from @ptr
import { align_up } from @mem

func int padded() {
    return match align_up(13,8) { Ok(n) => n, Err(e) => -e }
}
func int sample() {
    return match alloc_zeroed_bytes(4) {
        Ok(data) => edit(&data),
        Err(e) => -e
    }
}
func int edit(data: &Vec<int>) {
    return match write_byte(data,1,42) {
        Ok(copy) => copy[1],
        Err(e) => -e
    }
}
func main() {
    println(padded())
    println(sample())
}
```

The [regression example](../../examples/mikasa/native-memory.mika) tests
bounds, byte validation, maximum and empty allocations, alignment, overflow,
both overlap directions and signed little-endian limits.

## Layout composition and byte-order operations

The expanded standalone API composes checked logical layouts without
exposing physical addresses. A vector can be copied, joined or sliced,
and signed 8/16/32/64-bit or unsigned 8/16/32-bit values read and written
in either byte order. Invalid widths/ranges return Err(1), non-byte elements
Err(2), invalid alignment Err(3), and values that do not fit Err(4).
Unsigned 64-bit values are deliberately excluded from the signed int result.

| Module | Additional functions |
| --- | --- |
| @mem | layout_extend_offset, layout_extend_size, layout_max_alignment, align_down, ranges_overlap |
| @alloc | clone_bytes, concat_bytes, slice_bytes |
| @ptr | read_signed(data,offset,width,big_endian), read_unsigned, write_signed(data,offset,width,value,big_endian), write_unsigned, fill_range_bytes |

For example, read_signed(&bytes,0,2,true) interprets two bytes as a
big-endian signed integer. Writes return a new checked byte vector;
the original stays unchanged. Layout extent excludes trailing padding;
call align_up on the extent with the maximum alignment if required.

See [extended standalone regression](../../examples/mikasa/native-memory-extended.mika).
