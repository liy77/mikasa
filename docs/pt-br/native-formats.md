# Bibliotecas nativas de documentos

[English](../en/native-formats.md)

O serviço compartilhado de documentos nativos suporta JSON, TOML, KSON e XML
com analisadores e serializadores reais, identificadores limitados, navegação
em árvore e edições transacionais. É uma implementação comum ao interpretador,
fonte com ownership verificado, JIT Cranelift opcional e AOT nativo hospedado
(PE/ELF). Não transpila Mikasa para Rust e não é o AOT independente. O JIT exige
a feature jit. Imports nomeados de `@xml`, `@kson`, `@toml`, `@formats` e
`@json_native` resolvem para a mesma biblioteca; as APIs tipadas existentes de
`@json` e `json` sem prefixo continuam usando seus nomes originais. Importe os
novos símbolos de documentos, como `json_doc_parse_text` e `doc_query_text`,
de `@json` para usar esta rota. Veja [serviços compartilhados](native-services.md).

Todos os deslocamentos referenciam o banco verificado de 1 MiB. O texto é UTF-8,
com comprimento explícito em bytes e sem terminador. Funções de texto por
conveniência gravam a entrada na faixa temporária escolhida pelo chamador no
mesmo banco; não sobreponha dados em uso. Cada argumento e retorno é int
assinado de 64 bits em Mikasa. Verifique identificadores positivos e códigos
negativos de erro antes de reutilizar. Feche também as cópias de consultas/filhos.

O exemplo completo de composição exercita os quatro formatos, leitura exata de
inteiros, edição, cópias independentes, KSON binário, entidades XML e rejeição
de DTD.

```sh
astra run examples/native/easy_documents.mika
astra run --owned examples/native/easy_documents.mika
astra jit examples/native/easy_documents.mika
astra native-services examples/native/easy_documents.mika
```

**API recomendada:** [Document e Buffer](native-easy-formats.md). O [fixture ABI bruto](../../examples/native/document_composition.mika) continua disponível para regressão.

## Formatos

- [JSON](native-json-documents.md)
- [TOML](native-toml-documents.md)
- [KSON](native-kson-documents.md)
- [XML](native-xml-documents.md)

## API comum completa

| Assinatura (retorna int) | Sucesso |
|---|---|
| `json_doc_parse(offset: int, length: int)` | Analisa bytes JSON |
| `toml_doc_parse(offset: int, length: int)` | Analisa bytes TOML |
| `kson_doc_parse(offset: int, length: int)` | Analisa bytes KSON |
| `xml_doc_parse(offset: int, length: int)` | Analisa bytes XML |
| `doc_input(offset: int, text: &str)` | Copia UTF-8 para a faixa escolhida no banco; retorna bytes |
| `json_doc_parse_text(offset: int, text: &str)` | Analisa texto JSON usando faixa temporária escolhida pelo chamador |
| `toml_doc_parse_text(offset: int, text: &str)` | Analisa texto TOML usando faixa temporária escolhida pelo chamador |
| `kson_doc_parse_text(offset: int, text: &str)` | Analisa texto KSON usando faixa temporária escolhida pelo chamador |
| `xml_doc_parse_text(offset: int, text: &str)` | Analisa texto XML usando faixa temporária escolhida pelo chamador |
| `doc_serialize(handle: int, offset: int, capacity: int)` | Serializa no formato do identificador; retorna bytes |
| `doc_close(handle: int)` | Fecha o identificador; retorna 0 |
| `doc_query(handle: int, path: int, length: int)` | Copia um nó por JSON Pointer; novo identificador |
| `doc_query_text(handle: int, offset: int, path: &str)` | Mesma consulta com faixa de texto explícita |
| `doc_kind(handle: int)` | Retorna o código de tipo do nó |
| `doc_len(handle: int)` | Conta filhos de array/objeto (conteúdo de tag = 1) |
| `doc_child(handle: int, index: int)` | Copia filho pelo índice; novo identificador |
| `doc_key(handle: int, index: int, offset: int, capacity: int)` | Copia chave indexada ou índice de array como texto; bytes |
| `doc_scalar(handle: int, offset: int, capacity: int)` | Copia valor escalar, bytes brutos para binário; quantidade |
| `doc_set(handle: int, path: int, length: int, value: int)` | Insere ou substitui nó por valor copiado de outro identificador; 0 |
| `doc_set_text(handle: int, offset: int, path: &str, value: int)` | Mesma edição com faixa de texto explícita |
| `doc_remove(handle: int, path: int, length: int)` | Remove campo ou item de array; 0 |
| `doc_remove_text(handle: int, offset: int, path: &str)` | Mesma remoção com faixa de texto explícita |
| `doc_append(handle: int, path: int, length: int, value: int)` | Acrescenta valor copiado de outro identificador a um array; 0 |
| `doc_append_text(handle: int, offset: int, path: &str, value: int)` | Mesmo acréscimo com faixa de texto explícita |
| `doc_format(handle: int)` | Retorna o código de formato |
| `doc_has(handle: int, path: int, length: int)` | Retorna 1 se presente, 0 se ausente |
| `doc_has_text(handle: int, offset: int, path: &str)` | Mesma verificação de existência com faixa de texto explícita |
| `doc_int(handle: int, offset: int, capacity: int)` | Copia inteiro assinado exato em 8 bytes LE |

## Modelo de árvore, caminhos e erros

Identificadores de documento e nó se comportam como cópias independentes; uma
consulta é uma cópia instantânea, não um ponteiro vivo. As cópias compartilham
a árvore na memória e só a duplicam ao editar. O caminho vazio acessa a raiz.
Outros caminhos usam JSON Pointer: `/server/port`, `/items/0`, `~0` para
til literal, `~1` para barra literal. Índices decimais começam em zero e não
podem ter zeros à esquerda. Um nó KSON com tag expõe seu conteúdo em
`/payload`. As chaves são indexadas na ordem armazenada do objeto; a
serialização canônica pode reordená-las.

`doc_set` substitui a raiz ou insere/substitui um campo final em um objeto
existente; em arrays substitui um índice existente ou insere no final com
`-`. Os pais intermediários precisam existir. `doc_remove` remove um campo
ou item, não a raiz. `doc_append` acrescenta a um array existente. Os valores
são copiados de outro identificador; edições incompatíveis da raiz são
rejeitadas antes de aplicar a alteração. Cópias de consultas não mudam quando o
documento original é editado. `doc_serialize` retorna UTF-8 do formato original
e pode rejeitar a cópia que não é um documento (por exemplo, um escalar
TOML, KSON ou XML); use `doc_scalar` para texto, binário e escalares ou
`doc_int` para i64 exato. A serialização normaliza espaços, comentários e ordem
de objetos; não é um editor que preserva todos os bytes da fonte.

Códigos de formato: JSON=1, TOML=2, KSON=3, XML=4. Tipos dos nós:
nulo=0, booleano=1, inteiro=2, float=3, string=4, array=5, objeto=6, bytes=7,
data=8, data/hora=9, tag=10. Elementos XML são objetos com `name`,
`attributes`, `children`; filhos de texto são strings. TOML/KSON mantêm
seus tipos de data/hora e valores binários/com tag do KSON em vez de convertê-los
em strings. Inteiros JSON acima do i64 assinado são rejeitados sem arredondamento.

| Código | Significado |
|---|---|
| -1 | Faixa do banco, formato ou sintaxe do caminho inválidos |
| -2 | Nó ou índice ausente |
| -3 | Entrada malformada ou proibida |
| -6 | Capacidade de saída insuficiente; banco não muda |
| -7 | Identificador desconhecido ou fechado |
| -9 | Limite de recursos ou numérico |
| -10 | UTF-8 inválido |
| -11 | Tipo incorreto ou serialização/edição incompatível |

Documentos não têm cota de tamanho de entrada ou saída, de nós, de
identificadores ativos nem de memória. O aninhamento vai até 128 níveis para
proteger a pilha nativa. O aninhamento de elementos XML é menor (42) por causa de sua
estrutura de objetos projetada. Os caminhos aceitam até 128 segmentos.
O analisador KSON também limita aninhamento e declarações de seção a 48.
Entradas malformadas não alocam identificadores. Isto não é uma sandbox; use
programas confiáveis. A execução protegida e funções Pure não autorizam o
gateway nativo compartilhado; operações desconhecidas causam erro de execução.
