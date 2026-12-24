# @toml library: native documents

[English](en/native-toml-documents.md) · [Português (Brasil)](pt-br/native-toml-documents.md)

TOML uses the toml crate. Tables, arrays, integers, floating point, strings, booleans and local or offset dates/times are handled; comments and source formatting are not preserved. Serialization requires a valid TOML table; JSON null and KSON bytes are rejected when inserted into a TOML root. TOML datetime values use node kind 9 and scalar text.

[Shared API, complete signatures and limits](native-formats.md).

## Example with managed classes

The queried port is an independent Document snapshot. Expected output: 8080.

```mika
import { Document } from @toml
import { Buffer } from @buffer

func main() {
    doc = Document::parseTOML("[server]\nport = 8080\n")
    if doc.valid() {
        port = doc.get("/server/port")
        if port.valid() {
            data = Buffer::alloc(8)
            if port.intInto(data) == 8 { println(data.readInt64LE(0)) }
            data.free()
            port.close()
        }
        doc.close()
    }
}
```

Runnable file: [document_toml_class.mika](../examples/native/document_toml_class.mika).
