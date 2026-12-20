# Standalone JSON document locations

`std/portable_json_document.mika` is plain Mikasa source. Add a local file
import and build with `astra native`. The resulting Windows x86-64 PE or
Linux x86-64 ELF needs no Astra host, Cargo, or interpreter at runtime.

```mika
import("portable_json_document.mika")

func main() {
    text = "{\"scores\":[12,null]}"
    match portable_json_locate(text, "/scores/1") {
        Ok(location) => println("{} {} {}", location[0], location[1], location[2]),
        Err(code) => println("error {}", code),
    }
}
```

The owned `Vec<int>` contains three integers: type tag, inclusive UTF-8 byte
start, and exclusive end. Type tags are null (0), boolean (1), number (2),
string (3), array (4), object (5). The example selects an existing null, not a
missing member. The returned range refers to the original text. For strings
this includes the quotes and any source escapes.

The document is validated completely before lookup, even for unused siblings.
A JSON Pointer supports `~0` and `~1`, empty keys, and canonical zero-based
array indices. Escaped names, supplementary Unicode surrogate pairs, and raw
UTF-8 keys compare by their decoded scalars. Duplicate names select the last
value. `-1` means malformed JSON, `-2` malformed pointer, `-3` absent selection,
`-4` an input/depth limit, and `-5` invalid array-index syntax. An arbitrarily
large but syntactically valid decimal index is absent, not a machine overflow.

Limits: 65,536 source bytes, 4,096 pointer bytes, 128 pointer segments, and
48 nested arrays/objects. Number tags validate JSON grammar only; they do not
convert arbitrary numbers to machine integers or floats. Unpaired escaped
surrogates are rejected. The locator does not decode strings into values,
allocate a generic JSON tree, encode or mutate JSON, or replace
`json.decode` / `json.lookup` or the existing hosted AOT profile.

The conformance test pairs the same inputs against the checked `json`
implementation and the portable locator. In particular, `/~01` selects the
literal key `~1`, not `/`, and `/missing/~2` is an invalid pointer, not an
absent selection. The locator preserves the exact source span for a large
integer. Unlike `json.decode`, it accepts syntactically valid integers beyond
the checked API's exact range even in an unselected field.
