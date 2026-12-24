# Biblioteca @toml: documentos nativos

[English](../en/native-toml-documents.md)

TOML usa o crate toml. Suporta tabelas, arrays, inteiros, ponto flutuante, strings, booleanos e datas/horas locais ou com fuso; comentários e formatação da fonte não são preservados. A serialização exige uma tabela TOML válida; nulos JSON e bytes KSON são rejeitados quando inseridos na raiz TOML. Datas/horas TOML usam tipo de nó 9 e texto escalar.

[API compartilhada, assinaturas completas e limites](native-formats.md).

## Exemplo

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
