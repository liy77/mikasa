# Document gerenciado: JSON, TOML, KSON e XML

[English](../en/native-easy-formats.md)

A classe Document fornece uma interface de strings e Buffer ao serviço nativo
de documentos na VM, fonte com ownership verificado, JIT e AOT nativo hospedado.
Importe Document de @json, @xml, @toml, @kson, @formats ou @json_native;
os auxiliares tipados de JSON existentes continuam disponíveis. A classe não
exige deslocamentos no banco de bytes gerenciados pela aplicação. Veja a
[API nativa completa de documentos](native-formats.md) para regras dos formatos,
tipos de nó, erros, sintaxe dos caminhos e limites.

## API

| Método | Resultado e comportamento |
|---|---|
| Document::parse_json(text), parse_toml(text), parse_kson(text), parse_xml(text) | Document com identificador ativo no sucesso ou erro negativo exato de análise |
| Document::from_text(text) | Document de string JSON; aspas e escapes seguros para qualquer UTF-8 |
| status() | 0 se ativo; caso contrário erro negativo, incluindo o erro original de análise/consulta |
| valid() | true somente enquanto o identificador estiver ativo |
| get(path) | Document de cópia independente no caminho JSON Pointer |
| exists(path) | 1 presente, 0 ausente ou erro negativo |
| read_at(path, scratch: Buffer) | Uma chamada para o nó inteiro. scratch guarda o tipo em 0, em 8 o inteiro, o booleano ou o número de filhos, e os bytes do escalar a partir de 16. Retorna a quantidade de bytes ou um erro negativo; scratch mantém o tamanho |
| kind(), type_code() | Código de tipo do nó ou erro negativo |
| format() | Código de formato ou erro negativo |
| len() | Quantidade de filhos de objeto/array/nó com tag, ou erro negativo |
| child(index) | Cópia independente do filho pelo índice |
| key(index, output: Buffer) | Chave ou índice de array codificado como texto |
| text(output: Buffer) | Bytes escalares (bytes brutos para binário KSON) |
| int_into(output: Buffer) | i64 exato em 8 bytes little-endian |
| serialize(output: Buffer) | Texto do documento no formato original |
| replace(path, value: Document) | Copia valor para caminho existente; -2 se ausente |
| insert(path, value: Document) | Insere campo ausente de objeto; -4 se já existir |
| append(path, value: Document) | Acrescenta valor a array existente |
| replace_text(path, value: str) | Substitui nó existente por string |
| insert_text(path, value: str) | Insere campo ausente de objeto com string |
| remove(path) | Remove campo ou item de array |
| close() | Libera o identificador de documento ou nó ativo; 0 no sucesso |

Os quatro métodos de saída retornam a quantidade de bytes escritos ou um
código negativo. No sucesso, o Buffer fornecido é truncado exatamente para
a quantidade escrita (inclusive zero). Em erro do serviço, permanece intacto.
Aloque um novo Buffer com capacidade suficiente para uma escrita posterior maior;
capacidade insuficiente retorna -6. Use Buffer.to_string() somente para UTF-8
válido, ou Buffer.get()/to_bytes() para valores binários. int_into grava um inteiro
little-endian, que pode ser lido localmente com Buffer.read_int64_le(0).

Os identificadores de Document são verificados pelo serviço. Métodos chamados
em um Document cujo identificador armazenado seja negativo propagam seu erro
original. Uma cópia de Document compartilha o mesmo identificador; fechar uma
cópia invalida todas. get() e child(), por outro lado, alocam cópias independentes:
feche-as separadamente. Uma cópia de consulta não muda quando o documento original
é editado. Edições copiam o novo valor; fechar o Document de entrada não invalida
a árvore editada. Cópias de valor e escopo léxico não implicam fechamento
automático. Libere cada Buffer explicitamente também.

Exemplos de caminhos JSON Pointer são /server/port e /items/0. A string vazia
seleciona a raiz. replace exige caminho existente; insert só cria campo ausente
de objeto existente (não cria pais intermediários nem desloca itens de array).
Use append para acrescentar item de array. Edições de texto por conveniência
escapam strings corretamente, inclusive aspas, barras invertidas, caracteres
de controle e UTF-8.

O serviço de documentos não impõe cota de tamanho, de comprimento de caminho,
de nós, de identificadores ativos nem de memória. O pool de Buffer gerenciado tem capacidade compartilhada
de 31 MiB e seu próprio limite verificado de alocações; alocações inválidas ou
pool esgotado geram erro conforme o contrato de Buffer. Não misture escritas
brutas em sua região reservada do banco. O código da aplicação não precisa
referenciar deslocamentos brutos do banco.

## Exemplo: analisar, consultar, editar e serializar

```mika
import { Document } from @json
import { Buffer } from @buffer

func main() {
    doc = Document::parse_json("{\"name\":\"Ana\"}")
    if doc.valid() {
        println(doc.replace_text("/name","Maria"))
        name = doc.get("/name")
        if name.valid() {
            data = Buffer::alloc(64)
            n = name.text(data)
            if n >= 0 { println(data.to_string()) }
            data.free()
            name.close()
        }
        out = Buffer::alloc(1024)
        if doc.serialize(out) >= 0 { println(out.to_string()) }
        out.free()
        doc.close()
    } else {
        println(doc.status())
    }
}
```

## Exemplo: editar atributo XML

```mika
import { Document } from @xml
import { Buffer } from @buffer

func main() {
    doc = Document::parse_xml("<root id=\"old\"/>")
    if doc.valid() {
        println(doc.replace_text("/attributes/id","new & safe"))
        out = Buffer::alloc(256)
        if doc.serialize(out) >= 0 { println(out.to_string()) }
        out.free()
        doc.close()
    }
}
```

O exemplo completo está em examples/native/easy_documents.mika. Ele exercita os quatro formatos, erros e ciclo de vida dos identificadores.
