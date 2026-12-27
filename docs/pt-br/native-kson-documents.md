# Biblioteca @kson: documentos nativos

[English](../en/native-kson-documents.md)

KSON usa o toolkit lson-src fixado no repositório (não um analisador alternativo). A serialização canônica mantém datas tipadas, bytes, tags e arrays. Este perfil limitado exclui @env, @model, @import, âncoras e expansão de referências; não consulta ambiente nem sistema de arquivos. Chaves são restritas a letras/dígitos ASCII, sublinhado e hífen; nomes de tags a letras/dígitos ASCII e sublinhado. Floats não finitos são rejeitados. Máximo de 48 declarações de seção. A raiz do documento é um objeto.

[API compartilhada, assinaturas completas e limites](native-formats.md).

## Exemplo com classes gerenciadas

Valores binários KSON são copiados para Buffer sem conversão UTF-8. Saída esperada: 255.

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

Arquivo executável: [document_kson_class.mika](../../examples/native/document_kson_class.mika).
