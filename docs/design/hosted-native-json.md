# Astra native-hosted-json (experimental)

This x86-64 hosted AOT profile compiles the guest into a Windows PE or Linux
ELF with Astra's direct emitter. The launcher brokers checked JSON operations;
the native child performs branching, arithmetic, payload inspection and output.
No VM, JIT or generated Rust guest executes the program. Freestanding
`astra native` still rejects this host-only library.

## Run

```sh
astra native-hosted-json tests/fixtures/hosted_json_objects.mika --trace
```

Windows x86-64 defaults to PE; Linux x86-64 defaults to ELF. On Windows, add
`--wsl` only to explicitly launch an ELF under Ubuntu WSL. Trace reports the
target, image kind, broker profile and count of reached call sites.

Use an explicit regular UTF-8 `.mika` file with one non-generic `func main()`
and named imports from `hosted_json`. Calls must appear directly in exhaustive,
unguarded matches. This closed profile permits straight-line scalar
expressions, branches and output, but no additional imports, user loops,
user functions, foreign artifacts, or filesystem, network or process calls.

```mika
import { decode, lookup, array_len } from hosted_json

func main() {
    match decode("{\"scores\":[35,null]}") {
        Ok(doc) => {
            match lookup(doc, "/scores") {
                Ok(Some(scores)) => {
                    match array_len(scores) {
                        Ok(n) => { println("{}", n) },
                        Err(code) => { println("JSON error {}", code) },
                    }
                },
                Ok(None) => { println("missing") },
                Err(code) => { println("JSON error {}", code) },
            }
        },
        Err(code) => { println("JSON error {}", code) },
    }
}
```

| Operation | Hosted result |
| --- | --- |
| `decode(json_literal)` | `Ok(document)` / `Err(code)`. |
| `lookup(document, pointer_literal)` | `Ok(Some(document))` / `Ok(None)` / `Err(code)`. RFC 6901 object keys and array indexes, with empty pointer selecting the current value. Present null is not missing. |
| `as_int(document)`, `as_bool(document)`, `array_len(document)` | Exact signed integer, boolean or array length on success. No coercions. |
| `kind(document)` | 0 null, 1 bool, 2 integer, 3 float, 4 string, 5 array, 6 object. |
| `as_float(document)` | Opaque exact IEEE-754 float as parsed by the checked provider; `json_float_bits(f)` exposes its signed 64-bit bit pattern, not native float arithmetic. |
| `as_string(document)`, `encode(document)` | UTF-8 or compact JSON text (sorted object keys) accessed with `json_text_len(text)`, `json_text_byte_at(text, index)`, and `json_text_matches(text, literal)`. |
| `object_keys(document)` | Sorted UTF-8 keys accessed with `json_key_count(keys)`, `json_key_len(keys, index)`, `json_key_byte_at(keys, key_index, byte_index)`, and `json_key_matches(keys, key_index, literal)`. |

Accessors must also be named imports. Indexes are zero-based and bounds
misses return `-1` or `false` for comparisons. Document, float, text and key
bindings are immutable and only usable by their named consumers within
their success arm. They are not interchangeable with ordinary native
`String`, `Vec<String>`, pointers or generic runtime values. The shared encoder does not preserve source whitespace or original object
ordering and does not claim RFC 8785 canonicalization.

Legacy `int_at(json_literal, pointer_literal)`, `bool_at(...)`, and
`kind_at(...)` remain available; they return a scalar or `Err(code)`. Errors
are invalid JSON (-1), absent pointer (-2, legacy only), wrong type (-3),
invalid array index (-4), invalid pointer syntax (-5), limit (-6), integer
range (-7), and other provider failure (-8). All document operations share
the buffered checked JSON parser and pointer rules used by Mikasa/Astra.

## Boundaries

The 64 KiB source/4 KiB pointer limits and 16 static operation slots bound
admission. JSON input and pointers are source literals. The native child
sends a one-byte slot, and the host responds with a status and signed
little-endian 64-bit value. Successful text/key replies append bounded bytes
(65,527 maximum per slot); the native child keeps each slot in a distinct
64 KiB partition. The key frame contains a little-endian u32 count followed
by u32 lengths and raw UTF-8 for each key. Repeated slots, invalid slots and
use before a parent document exists fail the run. No host object pointer is
sent to native code.

Guest output uses a separate pipe, capped at 64 KiB. The child deadline is
15 seconds; failed runs do not relay partial output. This is a profile for
trusted compiler-generated native images, not a sandbox for arbitrary native
code. It does not add hosts or capabilities to ordinary VM/JIT/AOT routes.
