# Native document libraries

[English](en/native-formats.md) · [Português (Brasil)](pt-br/native-formats.md)

The shared native document service supports JSON, TOML, KSON and XML with
real parsers and serializers, bounded handles, tree traversal and transactional
edits. It is one implementation across the interpreter, ownership-checked
source, optional Cranelift JIT and hosted native AOT (PE/ELF). It does not
transpile Mikasa to Rust and is not the freestanding AOT path. JIT requires the
jit feature. Named imports under `@xml`, `@kson`, `@toml`, `@formats` and
`@json_native` resolve to the same library; the existing `@json` and bare
`json` typed APIs still use their original names. Import new document symbols
such as `json_doc_parse_text` and `doc_query_text` from `@json` to use this
route. See [shared services](native-services.md).

All offsets address the checked 1 MiB byte bank. Text is UTF-8 with explicit byte
length and no terminator. The text convenience functions write input into the
caller's chosen scratch range using the same bank; do not overlap live data.
Every argument and return is signed 64-bit Mikasa int. Check positive handles
and negative error results before reuse. Close query/child snapshots separately.

The complete composition fixture exercises all four formats, exact integer
reads, edits, snapshots, binary KSON, XML entities and DTD rejection.

```sh
astra run examples/native/easy_documents.mika
astra run --owned examples/native/easy_documents.mika
astra jit examples/native/easy_documents.mika
astra native-services examples/native/easy_documents.mika
```

**Recommended API:** [Document and Buffer classes](native-easy-formats.md). The [raw ABI fixture](../examples/native/document_composition.mika) remains available for regression.

## Formats

- [JSON](native-json-documents.md)
- [TOML](native-toml-documents.md)
- [KSON](native-kson-documents.md)
- [XML](native-xml-documents.md)

## Complete shared API

| Signature (returns int) | Success |
|---|---|
| `json_doc_parse(offset: int, length: int)` | Parse JSON bytes |
| `toml_doc_parse(offset: int, length: int)` | Parse TOML bytes |
| `kson_doc_parse(offset: int, length: int)` | Parse KSON bytes |
| `xml_doc_parse(offset: int, length: int)` | Parse XML bytes |
| `doc_input(offset: int, text: &str)` | Copy UTF-8 into the chosen bank range; returns bytes |
| `json_doc_parse_text(offset: int, text: &str)` | Parse JSON text using caller-selected scratch |
| `toml_doc_parse_text(offset: int, text: &str)` | Parse TOML text using caller-selected scratch |
| `kson_doc_parse_text(offset: int, text: &str)` | Parse KSON text using caller-selected scratch |
| `xml_doc_parse_text(offset: int, text: &str)` | Parse XML text using caller-selected scratch |
| `doc_serialize(handle: int, offset: int, capacity: int)` | Serialize in the handle's format; return bytes |
| `doc_close(handle: int)` | Close the handle; return 0 |
| `doc_query(handle: int, path: int, length: int)` | Snapshot a node by JSON Pointer; new handle |
| `doc_query_text(handle: int, offset: int, path: &str)` | Same query with explicit text scratch |
| `doc_kind(handle: int)` | Return node kind code |
| `doc_len(handle: int)` | Count array/object children (tag payload = 1) |
| `doc_child(handle: int, index: int)` | Snapshot indexed child; new handle |
| `doc_key(handle: int, index: int, offset: int, capacity: int)` | Copy indexed key or array index as text; bytes |
| `doc_scalar(handle: int, offset: int, capacity: int)` | Copy scalar value, raw bytes for binary; bytes |
| `doc_set(handle: int, path: int, length: int, value: int)` | Insert or replace a node with a copied handle value; 0 |
| `doc_set_text(handle: int, offset: int, path: &str, value: int)` | Same edit with explicit text scratch |
| `doc_remove(handle: int, path: int, length: int)` | Remove a field or array item; 0 |
| `doc_remove_text(handle: int, offset: int, path: &str)` | Same removal with explicit text scratch |
| `doc_append(handle: int, path: int, length: int, value: int)` | Append copied handle value to a target array; 0 |
| `doc_append_text(handle: int, offset: int, path: &str, value: int)` | Same append with explicit text scratch |
| `doc_format(handle: int)` | Return format code |
| `doc_has(handle: int, path: int, length: int)` | Return 1 if present, 0 if missing |
| `doc_has_text(handle: int, offset: int, path: &str)` | Same existence check with explicit text scratch |
| `doc_int(handle: int, offset: int, capacity: int)` | Copy an exact signed integer as 8 LE bytes |

## Tree model, paths and errors

Document and node handles behave as independent copies; a query is a snapshot,
not a live pointer. Snapshots share the tree in memory and copy only on edit. The empty path addresses the root. Other paths use JSON
Pointer syntax: `/server/port`, `/items/0`, `~0` for a literal tilde, `~1`
for a literal slash. Indexes are zero-based decimal without leading zeros.
A tagged KSON node exposes its payload at `/payload`. Keys are indexed in
the stored object's ordering; canonical serializers may reorder them.

`doc_set` replaces a root or inserts/replaces a final field in an existing
object; for arrays it replaces an existing index or appends at `-`.
Intermediate parents must exist; `doc_remove` removes an object field or array
item, not the root. `doc_append` adds to an existing array. Values are copied
from another handle; incompatible root edits are rejected before committing.
Query snapshots remain unchanged when the original document changes.
`doc_serialize` returns format-native UTF-8 and may reject a non-document
snapshot (e.g. TOML, KSON or XML scalar); use `doc_scalar` for text, binary and
scalar values or `doc_int` for exact i64. Serialization normalizes whitespace,
comments and object ordering; it is not a byte-identical source editor.

Format codes: JSON=1, TOML=2, KSON=3, XML=4. Node kinds:
null=0, bool=1, int=2, float=3, string=4, array=5, object=6, bytes=7,
date=8, datetime=9, tagged=10. XML elements are objects with
`name`, `attributes`, `children`; text children are strings. TOML/KSON retain
their typed datetime and KSON binary/tagged values rather than treating them as
strings. JSON integers beyond signed i64 are rejected instead of rounded.

| Code | Meaning |
|---|---|
| -1 | Invalid bank range, format or path syntax |
| -2 | Missing node or index |
| -3 | Malformed or disallowed input |
| -6 | Output capacity too small; bank unchanged |
| -7 | Unknown or closed handle |
| -9 | Resource or numeric limit |
| -10 | Invalid UTF-8 |
| -11 | Wrong node type or incompatible serialization/edit |

Documents have no quota on input or output size, node count, live handles or
tree memory. Nesting is limited to 128 levels to protect the native stack. XML's
element nesting is lower (42) to account for its projected object structure.
Paths may have up to 128 segments. The KSON parser additionally
limits nesting and section declarations to 48. Invalid malformed inputs do not allocate
handles. This is not a sandbox; use trusted programs, guarded execution and
Pure functions do not authorize the shared native gateway. Unknown opcodes trap.
