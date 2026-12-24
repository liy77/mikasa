# @toml library: native documents

[English](en/native-toml-documents.md) · [Português (Brasil)](pt-br/native-toml-documents.md)

TOML uses the toml crate. Tables, arrays, integers, floating point, strings, booleans and local or offset dates/times are handled; comments and source formatting are not preserved. Serialization requires a valid TOML table; JSON null and KSON bytes are rejected when inserted into a TOML root. TOML datetime values use node kind 9 and scalar text.

[Shared API, complete signatures and limits](native-formats.md).

## Example

```mika
import { toml_doc_parse_text, doc_query_text, doc_int, doc_close } from @toml
import { buffer_read_i64 } from @buffer

func main() {
    doc = toml_doc_parse_text(0,"[server]\nport = 8080\n")
    if doc > 0 {
        port = doc_query_text(doc,1024,"/server/port")
        if port > 0 {
            if doc_int(port,2048,8) == 8 { println(buffer_read_i64(2048)) }
            doc_close(port)
        }
        doc_close(doc)
    }
}
```
