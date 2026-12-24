# @json library: native documents

[English](en/native-json-documents.md) · [Português (Brasil)](pt-br/native-json-documents.md)

JSON uses serde_json. Objects, arrays, null, strings, booleans and finite numbers are handled; integers beyond signed i64 are rejected, duplicate object keys use the last value, serialization is compact. The familiar typed `parse`, `decode`, `lookup` and related JSON APIs are unchanged. The `json_doc_*` functions and shared `doc_*` operations are additive.

[Shared API, complete signatures and limits](native-formats.md).

## Example

```mika
import { json_doc_parse_text, doc_query_text, doc_kind, doc_int, doc_close } from @json
import { buffer_read_i64 } from @buffer

func main() {
    doc = json_doc_parse_text(0,"{\"count\":42}")
    if doc > 0 {
        n = doc_query_text(doc,1024,"/count")
        if n > 0 {
            println(doc_kind(n))
            if doc_int(n,2048,8) == 8 { println(buffer_read_i64(2048)) }
            doc_close(n)
        }
        doc_close(doc)
    }
}
```
