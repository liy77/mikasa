# Managed Document: JSON, TOML, KSON and XML

[English](en/native-easy-formats.md) · [Português (Brasil)](pt-br/native-easy-formats.md)

The Document class provides a string-and-Buffer interface to the native
document service on VM, ownership-checked source, JIT and hosted native AOT.
Import Document from @json, @xml, @toml, @kson, @formats or @json_native;
the existing typed JSON helpers remain available. This class does not require
application-managed byte-bank offsets. See [complete native document APIs](native-formats.md)
for format rules, node kinds, errors, path syntax and resource limits.

## API

| Method | Result and behavior |
|---|---|
| Document::parse_json(text), parse_toml(text), parse_kson(text), parse_xml(text) | Document with live handle on success, or exact negative parse error |
| Document::from_text(text) | JSON string Document; safely quotes and escapes arbitrary UTF-8 |
| status() | 0 live; otherwise negative service error, including original parse/query error |
| valid() | true only for a currently live handle |
| get(path) | Independent snapshot Document at JSON Pointer path |
| exists(path) | 1 present, 0 missing, or negative error |
| read_at(path, scratch: Buffer) | One call for a whole node. scratch holds the kind at 0, at 8 the integer, boolean or child count, and the scalar bytes from 16. Returns the byte count or a negative error; scratch keeps its size |
| kind(), type_code() | Node kind code, or negative error |
| format() | Format code, or negative error |
| len() | Child count for object/array/tagged node, or negative error |
| child(index) | Independent snapshot of indexed child |
| key(index, output: Buffer) | Key or array index encoded as text |
| text(output: Buffer) | Scalar bytes (raw binary bytes for KSON bytes) |
| int_into(output: Buffer) | Exact i64 in 8 little-endian bytes |
| serialize(output: Buffer) | Original-format document text |
| replace(path, value: Document) | Copy value into existing path; -2 if absent |
| insert(path, value: Document) | Insert absent object field; -4 if already present |
| append(path, value: Document) | Append value to existing array |
| replace_text(path, value: str) | Replace existing node with a string |
| insert_text(path, value: str) | Insert absent object field with a string |
| remove(path) | Remove field or array item |
| close() | Release this live document or node handle; 0 on success |

The four output methods return the number of bytes written, or a negative
status. On success the supplied Buffer is truncated to exactly the bytes written
(including zero). On a service error it is untouched. Allocate a fresh Buffer
with sufficient capacity for a larger later write; insufficient capacity
returns -6. Use Buffer.to_string() only for valid UTF-8, or Buffer.get()/to_bytes()
for binary values. int_into writes a little-endian value, which can be read
locally with Buffer.read_int64_le(0).

Document handles are checked by the service. Calling a method on a Document
with a negative stored handle propagates its original error; a copied Document
aliases the same handle, so closing one invalidates all copies. get() and child()
instead allocate independent snapshots: close those separately. A snapshot
does not change when the original document is edited. Edits copy the new value;
closing the input Document does not invalidate the edited tree. No automatic
close is implied by a copied value or by lexical scope. Free each Buffer
explicitly too.

JSON Pointer path examples are /server/port and /items/0. The empty string
selects the root. replace requires an existing path; insert only adds an absent
field to an existing object (it does not create intermediate parents or shift
array items). Use append to add an array element. Text convenience edits quote
strings correctly, including quotes, backslashes, control characters and UTF-8.

The document service sets no quota on document size, path length, node count,
live handles or tree memory.
The managed Buffer pool has 31 MiB shared capacity and its own checked
allocation limit; exhausted/invalid Buffer allocations trap according to the
Buffer contract. Do not mix raw writes into its reserved bank region. No raw
bank offsets are needed for application code.

## Example: parse, query, edit and serialize

```mika
import { Document } from @json
import { Buffer } from @buffer

func main() {
    doc = Document::parse_json("{\"name\":\"Ana\"}")
    if doc.valid() {
        println(doc.replace_text("/name","Maria"))
        name = doc.get("/name")
        if name.valid() {
            data = Buffer::alloc(64)
            n = name.text(data)
            if n >= 0 { println(data.to_string()) }
            data.free()
            name.close()
        }
        out = Buffer::alloc(1024)
        if doc.serialize(out) >= 0 { println(out.to_string()) }
        out.free()
        doc.close()
    } else {
        println(doc.status())
    }
}
```

## Example: edit XML attribute

```mika
import { Document } from @xml
import { Buffer } from @buffer

func main() {
    doc = Document::parse_xml("<root id=\"old\"/>")
    if doc.valid() {
        println(doc.replace_text("/attributes/id","new & safe"))
        out = Buffer::alloc(256)
        if doc.serialize(out) >= 0 { println(out.to_string()) }
        out.free()
        doc.close()
    }
}
```

The complete example is examples/native/easy_documents.mika. It exercises all four formats, error results and handle lifetime.
