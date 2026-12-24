# Biblioteca @kson: documentos nativos

[English](../en/native-kson-documents.md)

KSON usa o toolkit lson-src fixado no repositório (não um analisador alternativo). A serialização canônica mantém datas tipadas, bytes, tags e arrays. Este perfil limitado exclui @env, @model, @import, âncoras e expansão de referências; não consulta ambiente nem sistema de arquivos. Chaves são restritas a letras/dígitos ASCII, sublinhado e hífen; nomes de tags a letras/dígitos ASCII e sublinhado. Floats não finitos são rejeitados. Máximo de 48 declarações de seção. A raiz do documento é um objeto.

[API compartilhada, assinaturas completas e limites](native-formats.md).

## Exemplo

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
