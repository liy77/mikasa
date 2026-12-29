# Portable text, characters and checksums

[Português (Brasil)](../pt-br/portable-text.md)

These bundled Mikasa source libraries perform pure calculations. They use no
host services, files, network or unsafe pointers. Named imports are intended
for the VM, generated Rust and the standalone x86-64 AOT scalar subset.
They do not provide Rust's generic traits, mutable String, Unicode
normalization, grapheme segmentation or cryptographic hashing.

| Import | Functions |
| --- | --- |
| `@ascii` | `is_ascii`, `is_ascii_digit`, `is_ascii_uppercase`, `is_ascii_lowercase`, `is_ascii_alphabetic`, `is_ascii_alphanumeric`, `is_ascii_hexdigit`, `is_ascii_whitespace`, `is_ascii_control`, `is_ascii_graphic`, `is_ascii_punctuation`, `to_ascii_uppercase`, `to_ascii_lowercase` |
| `@char` | `is_scalar`, `len_utf8`, `len_utf16`, `to_digit`, `from_digit` |
| `@str`, `@string` | `byte_count`, `char_count`, `is_ascii_text`, `starts_with`, `ends_with`, `find_byte`, `compare_bytes`, `parse_int` |
| `@hash` | `adler32`, `djb2_32` |

ASCII functions take an integer representing a byte or scalar, and predicates
return bool. Case transforms return the scalar unchanged outside an ASCII
letter. Whitespace follows Rust's ASCII whitespace definition: tab, newline,
form feed, carriage return, space, excluding vertical tab.

Character operations use integer Unicode scalar values (0 through U+10FFFF,
excluding surrogates), not a separate Rust char type. Length functions return
`Result<int,int>`. Digit conversions accept radix 2–36. Error 1 means invalid
scalar/radix, error 2 means an invalid digit. `from_digit` emits lowercase ASCII.

Text functions take immutable UTF-8 strings, bounded at 65,536 bytes each.
`char_count` counts Unicode scalars, not displayed characters. `find_byte`
returns a byte offset or -1 for no match; `compare_bytes` returns -1/0/1
using byte lexicographic order. Errors: 1 size limit, 2 invalid byte or decimal
syntax, 3 signed 64-bit decimal overflow. `parse_int` accepts an optional
sign and ASCII decimal digits only, no whitespace or digit separators.
Checksums operate on exact UTF-8 bytes including embedded NUL, are bounded
to the same size, and return a nonnegative 32-bit value in int or Err(1).
They are **not secure hashes**; use the documented cryptography library
for security.

Use explicit typed Result matching for native portability. The
[shared test program](../../examples/mikasa/portable-text.mika) exercises
Unicode, ASCII, boundary values, signs, and known checksum vectors.
See also [numbers and collections](stdlib-numeric.md) and
[Direct Rust imports](precise-stdlib.md) for the distinct Rust compiler dialect.

## Advanced portable text and incremental hashing

The same source exports the following checked functions from the standalone
portable library profile. Text operations work on valid UTF-8; text offsets
are **bytes**, not Unicode scalar indices. The new allocating operations
return `Result<Vec<int>,int>` containing UTF-8 bytes (use
`utf8_from_bytes` from `@text_data` to decode). The per-input/output cap
remains 65,536 bytes; `Err(1)` means the cap is exceeded and `Err(2)`
indicates an invalid parameter. There is no partial-success truncation.

- `@str` / `@string`: `find_text(text,pattern)` (linear-time prefix-table
  search, -1 absent, 0 for empty pattern), `count_text(text,pattern)`
  (non-overlapping), `replace_text_bytes(text,pattern,replacement)`
  (non-overlapping), `repeat_text_bytes(text,count)`,
  `trim_ascii_bytes(text)`, `uppercase_ascii_bytes(text)`,
  `lowercase_ascii_bytes(text)`. Count and replace reject empty patterns.
  ASCII trim removes space and U+0009–U+000D at either end. ASCII casing
  preserves all non-ASCII bytes; it is not Unicode case folding.
- `@char`: `is_unicode_whitespace`, `is_unicode_control`,
  `encode_utf8_scalar`, `encode_utf16_scalar`. Encoding rejects
  non-scalars (including surrogate code points) with `Err(1)`. UTF-16
  encoding returns code units, not serialized bytes; neither emits a BOM.
- `@ascii`: `eq_ignore_ascii_case` for scalar values and
  `ascii_equal_text` for UTF-8 byte strings with ASCII-only case folding.
- `@hash`: `adler32_update(state,text)`, `djb2_32_update(state,text)`,
  `fnv1a32(text)` and `fnv1a32_update(seed,text)`. Start with state 1,
  5381 and 2166136261 respectively; pass the prior result to process a new
  chunk. Returned values are unsigned 32-bit checksums represented as int.
  Invalid states return `Err(2)`. These are **noncryptographic** algorithms.

```mika
import { find_text, replace_text_bytes } from @str
import { utf8_from_bytes } from @text_data
func main() {
    match find_text("café","é") { Ok(index) => println(index), Err(code) => println(code) }
    match replace_text_bytes("hello hello","hello","oi") {
        Ok(bytes) => println(utf8_from_bytes(bytes).unwrap()),
        Err(code) => println(code),
    }
}
```

Expected output: `3` and `oi oi`.

The [UTF-8 conformance example](../../examples/mikasa/utf8-scalar-boundaries.mika)
distinguishes bytes and Unicode scalar values: precomposed ação (6/4), decomposed ação
(8/6), 👩🏽‍💻 (15/4), and a-NUL-b (3/3). These are not grapheme counts or normalization.
