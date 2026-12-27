# Biblioteca @xml: documentos nativos

[English](../en/native-xml-documents.md)

XML usa quick-xml. Exige exatamente uma raiz; elementos são objetos com name (QName lexical), attributes (objeto de valores string) e children (array ordenado de elementos e texto). Conteúdo misto é mantido; texto adjacente e CDATA são combinados, referências predefinidas e numéricas são decodificadas. DTDs, entidades externas/desconhecidas e instruções de processamento são rejeitadas; não existe resolvedor externo. Comentários e a declaração opcional XML 1.0 UTF-8 são descartados, os nomes seguem perfil QName ASCII; prefixos e declarações de namespace são lexicais, sem validação de schema. É uma API de árvore, não XPath. Use /attributes/id ou /children/0/children/0. A serialização escapa texto/atributos e valida a estrutura.

[API compartilhada, assinaturas completas e limites](native-formats.md).

## Exemplo com classes gerenciadas

Leia o atributo decodificado em Buffer gerenciado. Saída esperada: a&b.

```mika
import { Document } from @xml
import { Buffer } from @buffer

func main() {
    doc = Document::parse_xml("<root id=\"a&amp;b\"><child>hello</child></root>")
    if doc.valid() {
        attr = doc.get("/attributes/id")
        if attr.valid() {
            data = Buffer::alloc(64)
            if attr.text(data) >= 0 { println(data.to_string()) }
            data.free()
            attr.close()
        }
        doc.close()
    }
}
```

Arquivo executável: [document_xml_class.mika](../../examples/native/document_xml_class.mika).
