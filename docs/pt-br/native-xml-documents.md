# Biblioteca @xml: documentos nativos

[English](../en/native-xml-documents.md)

XML usa quick-xml. Exige exatamente uma raiz; elementos são objetos com name (QName lexical), attributes (objeto de valores string) e children (array ordenado de elementos e texto). Conteúdo misto é mantido; texto adjacente e CDATA são combinados, referências predefinidas e numéricas são decodificadas. DTDs, entidades externas/desconhecidas e instruções de processamento são rejeitadas; não existe resolvedor externo. Comentários e a declaração opcional XML 1.0 UTF-8 são descartados, os nomes seguem perfil QName ASCII; prefixos e declarações de namespace são lexicais, sem validação de schema. É uma API de árvore, não XPath. Use /attributes/id ou /children/0/children/0. A serialização escapa texto/atributos e valida a estrutura.

[API compartilhada, assinaturas completas e limites](native-formats.md).

## Exemplo

```mika
import { xml_doc_parse_text, doc_query_text, doc_scalar, doc_close } from @xml
import { stdout_write, stdout_flush } from @io

func main() {
    doc = xml_doc_parse_text(0,"<root id=\"a&amp;b\"><child>hello</child></root>")
    if doc > 0 {
        attr = doc_query_text(doc,1024,"/attributes/id")
        if attr > 0 {
            n = doc_scalar(attr,2048,64)
            if n >= 0 { stdout_write(2048,n); stdout_flush() }
            doc_close(attr)
        }
        doc_close(doc)
    }
}
```
