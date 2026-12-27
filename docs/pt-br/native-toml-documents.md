# Biblioteca @toml: documentos nativos

[English](../en/native-toml-documents.md)

TOML usa o crate toml. Suporta tabelas, arrays, inteiros, ponto flutuante, strings, booleanos e datas/horas locais ou com fuso; comentários e formatação da fonte não são preservados. A serialização exige uma tabela TOML válida; nulos JSON e bytes KSON são rejeitados quando inseridos na raiz TOML. Datas/horas TOML usam tipo de nó 9 e texto escalar.

[API compartilhada, assinaturas completas e limites](native-formats.md).

## Exemplo com classes gerenciadas

A porta consultada é um snapshot Document independente. Saída esperada: 8080.

```mika
import { Document } from @toml
import { Buffer } from @buffer

func main() {
    doc = Document::parse_toml("[server]\nport = 8080\n")
    if doc.valid() {
        port = doc.get("/server/port")
        if port.valid() {
            data = Buffer::alloc(8)
            if port.int_into(data) == 8 { println(data.read_int64_le(0)) }
            data.free()
            port.close()
        }
        doc.close()
    }
}
```

Arquivo executável: [document_toml_class.mika](../../examples/native/document_toml_class.mika).
