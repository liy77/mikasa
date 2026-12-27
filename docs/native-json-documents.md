# @json library: native documents

[English](en/native-json-documents.md) · [Português (Brasil)](pt-br/native-json-documents.md)

JSON uses serde_json. Objects, arrays, null, strings, booleans and finite numbers are handled; integers beyond signed i64 are rejected, duplicate object keys use the last value, serialization is compact. The familiar typed `parse`, `decode`, `lookup` and related JSON APIs are unchanged. The `json_doc_*` functions and shared `doc_*` operations are additive.

[Shared API, complete signatures and limits](native-formats.md).

## Example with managed classes

Use the managed Document snapshot and Buffer for exact integers. Expected output: kind 2 (integer) and 42.

```mika
import { Document } from @json
import { Buffer } from @buffer

func main() {
    doc = Document::parse_json("{\"count\":42}")
    if doc.valid() {
        number = doc.get("/count")
        if number.valid() {
            data = Buffer::alloc(8)
            println(number.kind())
            if number.int_into(data) == 8 { println(data.read_int64_le(0)) }
            data.free()
            number.close()
        }
        doc.close()
    }
}
```

Runnable file: [document_json_class.mika](../examples/native/document_json_class.mika).
