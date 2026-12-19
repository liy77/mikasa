# UTF-8 text and small dictionaries

[Português (Brasil)](../pt-br/portable-utf8-map.md)
Immutable string literals and function parameters support `s.byte_len()` and
`s.byte_at(i)` in source VM, checked VM, x86-64 AOT, JIT and generated Rust.
A byte is an integer 0–255, including embedded NUL. Negative indices and
indices at or past the end return -1, not a truncated byte or a panic.
These methods do not promise an owned, growable native String.

Copy `std/utf8.mika` into a project and file-import it for
`utf8_boundary(text, offset)`, `utf8_scalar_at(text, offset)` (code point
or -1) and `utf8_find_from(text, needle, start)` (exact byte offset or -1).
All three take immutable strings; none allocates a substring.
For a mutable byte buffer, `utf8_copy_span(text,start,end)` copies a
boundary-aligned range of up to 65,536 bytes (empty on invalid range).
`utf8_push_scalar(&mut bytes,codepoint)` appends one complete UTF-8 scalar
or leaves the buffer unchanged on invalid scalar/insufficient capacity.
`utf8_can_push_scalar(&bytes,codepoint)` distinguishes rejection in advance.
The buffer is a Vec<int> with one integer per byte, not a String; modifying
it through raw vector writes can invalidate the UTF-8 invariant.

For owned data, `utf8_bytes_scalar_at(&bytes, i)` decodes the sequence
starting at byte index `i` (a `usize`), or returns -1. This is a local
check; it doesn't require that the preceding or following bytes are valid.
`utf8_bytes_scalar_count(&bytes)` validates the entire vector, returning
its Unicode scalar count, 0 for empty, or -1 on the first malformed
sequence. Neither operation allocates or imposes a 64 KiB reading limit.
Validation rejects non-byte integers, stray continuations, truncation,
overlong encodings, surrogates and values above U+10FFFF. NUL is valid.

For diagnostics, `utf8_bytes_first_invalid(&bytes)` returns the zero-based byte offset where the first malformed sequence starts, including when a continuation byte is missing or malformed. `-1` means the vector is valid, including if it is empty or contains NUL.

`utf8_append_bytes(&mut dst,&src)` appends all of a distinct source
buffer or does nothing if the source is malformed or the resulting
destination would exceed 65,536 bytes. It validates the source before
writing; it **doesn't** revalidate the existing destination. Start with a
valid destination or validate it first. Use
`utf8_can_append_bytes(&dst,&src)` when you need the success flag before
mutation. To append part of an immutable string, first copy it with
`utf8_copy_span`.

For example, after importing the module:
```text
mut message = utf8_copy_span("Hi:",0,3)
suffix = utf8_copy_span("🦜",0,4)
utf8_append_bytes(&mut message,&suffix)
println(message.len(), utf8_bytes_scalar_count(&message))  // 7 4
println(utf8_bytes_scalar_at(&message,3))                   // 129436
```
To traverse valid data, advance the byte index by `utf8_scalar_width(cp)`
after each decoded scalar. That helper returns 1–4 for Unicode scalars
and 0 otherwise. Scalar counts are not counts of visible characters:
combining marks are separate scalars.

Copy/import `std/bounded_map.mika`, or declare
`type Map<K,V> = Vec<(K,V)>`. Start with an empty typed vector.
`map_put(key,value)` inserts or replaces, returning false only when a new
key would exceed 4096 entries. `map_has(key)` tests membership;
`map_get_or(key,fallback)` reads without inserting. Both the key and
fallback are evaluated exactly once per call. Use `.len()` for row count.
The checking/native backends accept int and bool in either lane. They do not
support string keys, hashing, or arbitrary struct values. This representation
is transparent: direct vector writes bypass the map's size/uniqueness
rules; use the map methods to preserve the invariants. Keys compare by
exact equality in insertion order. Lookup is O(n), no sorting or hash seeds.

See `examples/mikasa/utf8-map.mika` for a portable executable program.
