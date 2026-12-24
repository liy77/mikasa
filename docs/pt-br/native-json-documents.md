# Biblioteca @json: documentos nativos

[English](../en/native-json-documents.md)

JSON usa serde_json. Objetos, arrays, nulos, strings, booleanos e números finitos são tratados; inteiros fora de i64 assinado são rejeitados, chaves duplicadas usam o último valor e a serialização é compacta. As APIs tipadas conhecidas `parse`, `decode`, `lookup` e funções relacionadas do JSON permanecem inalteradas. As funções `json_doc_*` e operações compartilhadas `doc_*` são adicionais.

[API compartilhada, assinaturas completas e limites](native-formats.md).

## Exemplo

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
