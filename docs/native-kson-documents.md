# @kson library: native documents

[English](en/native-kson-documents.md) · [Português (Brasil)](pt-br/native-kson-documents.md)

KSON uses the repository's pinned lson-src toolkit (not a replacement parser). Canonical serialization retains typed dates, bytes, tags and arrays. This bounded profile excludes @env, @model, @import, anchors and reference expansion; it does not consult the environment or filesystem. Keys are restricted to ASCII letters/digits, underscore and hyphen; tag names to ASCII letters/digits and underscore. Nonfinite floats are rejected. Maximum 48 section declarations. The document root is an object.

[Shared API, complete signatures and limits](native-formats.md).

## Example

```mika
import { kson_doc_parse_text, doc_query_text, doc_scalar, doc_close } from @kson
import { buffer_get } from @buffer

func main() {
    doc = kson_doc_parse_text(0,"blob = b\"00ff\"\n")
    if doc > 0 {
        blob = doc_query_text(doc,1024,"/blob")
        if blob > 0 {
            if doc_scalar(blob,2048,2) == 2 { println(buffer_get(2049)) }
            doc_close(blob)
        }
        doc_close(doc)
    }
}
```
