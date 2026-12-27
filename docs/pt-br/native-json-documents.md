# Biblioteca @json: documentos nativos

[English](../en/native-json-documents.md)

JSON usa serde_json. Objetos, arrays, nulos, strings, booleanos e números finitos são tratados; inteiros fora de i64 assinado são rejeitados, chaves duplicadas usam o último valor e a serialização é compacta. As APIs tipadas conhecidas `parse`, `decode`, `lookup` e funções relacionadas do JSON permanecem inalteradas. As funções `json_doc_*` e operações compartilhadas `doc_*` são adicionais.

[API compartilhada, assinaturas completas e limites](native-formats.md).

## Exemplo com classes gerenciadas

Use a classe Document com snapshot e Buffer para inteiros exatos. Saída esperada: tipo 2 (inteiro) e 42.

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

Arquivo executável: [document_json_class.mika](../../examples/native/document_json_class.mika).
