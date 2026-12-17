# UTF-8 text and small dictionaries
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
