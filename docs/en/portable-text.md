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
[Precise imports](precise-stdlib.md) for the distinct Rust compiler dialect.
