# Validação JSON: @schema / @zod

[English](../en/native-schema.md)

```mikasa
import { Schema } from @schema

func main() {
    player = Schema::object("{\"name\":{\"type\":\"string\",\"minLength\":2},\"score\":{\"type\":\"integer\",\"min\":0,\"default\":0}}")
    result = player.safe_parse("{\"name\":\"Ana\"}")
    if result.ok() { println(result.data()) }
    else {
        println(result.path())
        println(result.message())
    }
    result.close()
    player.close()
}
```

A saída é o JSON normalizado `{"name":"Ana","score":0}`. API nativa de validação JSON inspirada no [Zod](https://zod.dev/basics), não no pacote npm ou inferência de tipos TypeScript. `@zod` é um alias de `@schema`.

## Construtores e resultados

| Método | Significado |
|---|---|
| `Schema::from_spec(spec)` | Compila um descritor JSON com as palavras-chave abaixo |
| `Schema::string()`, `number()`, `integer()`, `boolean()` | Schemas primitivos |
| `Schema::object(fields)` | Objeto JSON que mapeia nomes de propriedades para descritores |
| `Schema::array(items)` | Array com descritor JSON dos elementos |
| `valid()` | Schema compilado e aberto |
| `safe_parse(input)` | Retorna `SchemaResult`, com primeiro erro ou JSON normalizado |
| `parse(input)` | Retorna JSON normalizado ou string vazia na falha (não é JSON válido); use safe_parse para detalhes. |
| `close()` | Libera schema/resultado (0 na primeira vez, -7 se fechado) |

`SchemaResult.ok()` indica validação bem-sucedida; `valid()` indica resultado aberto. `data()`, `path()`, `message()` retornam strings. Em falha os dados ficam vazios; no sucesso o caminho e mensagem ficam vazios. O caminho usa JSON Pointer (RFC 6901), cuja raiz é vazia e `/a~1b/0` indica índice 0 da chave `a/b`. Feche cada resultado e schema; o runtime nativo suporta 64 handles vivos e retorna objeto inválido ao esgotar.

## Builder com classes, sem montar JSON

As mutações retornam 0 no sucesso ou -3 se a alteração for incompatível; o schema anterior é preservado. O status -7 indica schema fechado. Os métodos de limite numérico aceitam inteiros; use descritor para decimais. `field(name,child)` e `array_of(child)` **consomem** o schema filho (inclusive em falha), de modo que não deve mais ser usado. O schema pai contém uma cópia do descritor. `unknown(policy)` configura a política do objeto.

```mikasa
import { Schema } from @schema

func main() {
    name = Schema::string()
    score = Schema::integer()
    player = Schema::record()
    name_status = name.min_length(2)
    score_status = score.min(0)
    default_status = score.default_json("0")
    first = player.field("name",name)
    second = player.field("score",score)
    if name_status == 0 && score_status == 0 && default_status == 0 && first == 0 && second == 0 {
        println(player.parse("{\"name\":\"Ana\"}"))
    }
    player.close()
}
```

## Palavras-chave do descritor

`type` é obrigatório: `string`, `number`, `integer`, `boolean`, `null`, `array`, `object`. Strings e arrays aceitam `minLength`/`maxLength` (escalares Unicode ou quantidade de elementos). Números aceitam `min`/`max` inclusivos. Inteiros exigem representação JSON inteira, não decimal/expoente. Limites inteiros são comparados exatamente; decimais usam binary64 finito e rejeitam comparações mistas sem precisão segura. Objetos exigem `fields` e aceitam `unknown`: `strip` (padrão), `keep`, `reject`. Arrays exigem `items`. Propriedades aceitam `optional`: true (omissão, não null) ou `default` (valor padrão validado quando ausente). Palavras-chave desconhecidas, limites invertidos e defaults inválidos falham na compilação.

```mikasa
import { Schema } from @zod

func main() {
    names = Schema::array("{\"type\":\"string\",\"maxLength\":8}")
    failed = names.safe_parse("[\"Ana\",false]")
    println(failed.path()) // /1
    failed.close()
    names.close()
}
```

JSON estrito (chaves duplicadas rejeitadas, inclusive equivalentes escapadas e dentro de campos desconhecidos). Documentos e descritores limitados a 32 KiB, profundidade 32, orçamento de 4096 nós e saída 64 KiB. Não há referências externas, callbacks arbitrários, coerção, regex, uniões ou inferência estática automática. A API utiliza o mesmo validador na VM Astra, no nativo com serviço host e no backend Rust; AOT sem runtime não invoca serviços host.