# @kson library: native documents

[English](en/native-kson-documents.md) · [Português (Brasil)](pt-br/native-kson-documents.md)

KSON uses the repository's pinned lson-src toolkit (not a replacement parser). Canonical serialization retains typed dates, bytes, tags and arrays. This bounded profile excludes @env, @model, @import, anchors and reference expansion; it does not consult the environment or filesystem. Keys are restricted to ASCII letters/digits, underscore and hyphen; tag names to ASCII letters/digits and underscore. Nonfinite floats are rejected. Maximum 48 section declarations. The document root is an object.

[Shared API, complete signatures and limits](native-formats.md).

## Example with managed classes

KSON binary values are copied into a Buffer without UTF-8 conversion. Expected output: 255.

```mika
import { Document } from @kson
import { Buffer } from @buffer

func main() {
    doc = Document::parse_kson("blob = b\"00ff\"\n")
    if doc.valid() {
        blob = doc.get("/blob")
        if blob.valid() {
            data = Buffer::alloc(2)
            if blob.text(data) == 2 { println(data.get(1)) }
            data.free()
            blob.close()
        }
        doc.close()
    }
}
```

Runnable file: [document_kson_class.mika](../examples/native/document_kson_class.mika).
