# @reflect — Reflexão verificada de registros

[English](../en/native_reflect.md)

`@reflect` inspeciona valores reais e seus tipos nominais. A VM Astra comum e o backend Rust mantêm a biblioteca existente (`of`, `reflect`, `Value` dinâmico, `keys`, `values`, `fields`, `get`, `show`). O compilador verificado também suporta snapshot de registros escalares concretos diretamente no código nativo: copia os campos suportados do valor para variáveis imutáveis, emite nomes e tipos a partir da declaração verificada real e compara chaves em tempo de execução com esses nomes. Não há broker, ponteiros arbitrários, layouts presumidos, tradução de fonte nem fallback para interpretador.

## Importação e execução

Use `import { of } from @reflect` (módulo canônico `reflect`). `r = of(record)`, `r = of(&record)` e `r = record.reflect()` criam um snapshot local. Nos modos verificados, o receptor deve ser um registro concreto já avaliado (variável local ou parâmetro), ou uma projeção de registro aninhado; associe o registro a uma variável antes de refletir um construtor temporário. Use um novo binding imutável. Alterar campos escalares do original após criar o snapshot não altera o snapshot. O perfil verificado não oferece objeto de reflexão no heap nem transferência entre funções; use os métodos no escopo léxico.

```sh
astra run examples/native/reflect_records.mika
astra run --owned examples/native/reflect_records.mika
astra jit examples/native/reflect_records.mika
astra native examples/native/reflect_records.mika
```

O exemplo funciona na VM Astra comum, execução de fonte com ownership verificado, JIT Cranelift com recurso `jit` e AOT x86-64 PE/ELF direto. Diferentemente das bibliotecas de serviços do host, compila com `astra native` e produz executável independente. Execute o `.exe` resultante no Windows ou a imagem nativa no Linux. Para JIT, habilite o recurso na compilação do Astra. A reflexão verificada não elimina as restrições existentes ao empacotar imports do host em artefatos owned portáteis.

## API verificada

Os nomes de campos são ordenados alfabeticamente no perfil verificado e na VM comum; `field_name(index)` usa ordem alfabética na API compartilhada. Índices começam em zero. Os argumentos dos métodos são avaliados uma única vez; o fallback fornecido explicitamente é avaliado mesmo quando existe campo correspondente.

| Método | Retorno | Significado |
| --- | --- | --- |
| `type_name()` | `string` | Nome nominal concreto do registro/classe |
| `len()` | `int` | Quantidade de campos diretos |
| `is_empty()` | `bool` | Se não há campos |
| `has(name: string)` | `bool` | Verdadeiro quando o campo direto existe |
| `field_name(index: int)` | `string` | Nome do campo pela ordem alfabética, string vazia fora da faixa |
| `field_type(name: string)` | `string` | `int`, `bool`, `str`, `float` (f64) ou nome concreto do registro aninhado; vazio se ausente |
| `get_int(name: string, fallback: int)` | `int` | Inteiro real do snapshot ou fallback em ausência/tipo diferente |
| `get_bool(name: string, fallback: bool)` | `bool` | Booleano real do snapshot ou fallback |
| `get_str(name: string, fallback: string)` | `string` | Texto real do snapshot ou fallback |
| `get_float(name: string, fallback: f64)` | `f64` | f64 real do snapshot ou fallback |
| `get("campo-literal").unwrap()` | escalar tipado | Idioma legado para campo int/bool/str/f64 existente e conhecido estaticamente; campo ausente ou busca heterogênea dinâmica é rejeitada no modo verificado |

Getters tipados não convertem valores. Por exemplo, `get_int("name", -1)` devolve -1 se `name` for string, mesmo quando `has("name")` é verdadeiro. Use `field_type` para distinguir ausência, tipo errado e valor real igual ao fallback. Campos de registros aninhados podem ser enumerados por nome e tipo; reflita o registro aninhado independentemente para consultar seus campos escalares. Os métodos heterogêneos existentes `get(name): Option<Value>`, `keys`, `values`, `fields`, `show` e `to_value` continuam disponíveis na VM comum/Rust; objetos heterogêneos dinâmicos e `Vec<string>` não são suportados por este perfil de reflexão verificada.

## Exemplo: snapshot e consulta tipada

O [exemplo executável](../../examples/native/reflect_records.mika) demonstra campos reais string/int/bool/f64, metadados, chaves em tempo de execução, fallback por tipo incorreto, unwrap legado por chave constante e independência do snapshot após alteração. Imprime 17 linhas `true`.

```mika
// Checked scalar reflection, using the legacy of() entry and typed accessors.
import { of } from @reflect

struct Profile { visible: bool, name: string, age: int, rating: f64 }

func int age_by_key(person: Profile, key: string) {
    snapshot = of(person)
    return snapshot.get_int(key,-1)
}

func f64 rating_by_key(person: Profile, key: string) {
    snapshot = of(person)
    return snapshot.get_float(key,0.0)
}

func main() {
    mut person = Profile { visible: true, name: "Ana", age: 37, rating: 2.5 }
    snapshot = of(person)
    println(snapshot.type_name() == "Profile")
    println(snapshot.len() == 4 && !snapshot.is_empty())
    println(snapshot.field_name(0) == "age" && snapshot.field_name(1) == "name" && snapshot.field_name(2) == "rating" && snapshot.field_name(3) == "visible")
    println(snapshot.field_name(4) == "" && snapshot.field_name(-1) == "")
    println(snapshot.field_type("age") == "int" && snapshot.field_type("name") == "str" && snapshot.field_type("visible") == "bool" && snapshot.field_type("rating") == "float")
    key = "age"
    println(snapshot.has(key) && !snapshot.has("absent"))
    println(snapshot.get_int(key,-1) == 37)
    println(snapshot.get_int("name",99) == 99 && snapshot.get_int("missing",88) == 88)
    println(snapshot.get_str("name","") == "Ana")
    println(snapshot.get_str("age","fallback") == "fallback")
    println(snapshot.get_bool("visible",false))
    println(!snapshot.get_bool("age",false))
    println(snapshot.get_float("rating",0.0) == 2.5 && snapshot.get_float("age",2.5) == 2.5 && rating_by_key(person,"rating") == 2.5)
    println(snapshot.get("age").unwrap() == 37)
    person.age = 42
    person.rating = 4.25
    println(snapshot.get_int("age",0) == 37 && snapshot.get_float("rating",0.0) == 2.5)
    println(age_by_key(person,"age") == 42)
    another = person.reflect()
    println(another.get_int("age",0) == 42)
}
```

## Classes, resolução de métodos e limites

Classes concretas que são convertidas em registros escalares suportados também podem ser refletidas após construção. Métodos inerentes são resolvidos pelo tipo concreto do receptor; `get`, `set`, `len` ou `byte_len` de uma classe não sobrescrevem outra classe nem operações nativas de vetor/texto com o mesmo nome. As restrições de representação de classes e tipos de campos continuam valendo: não é paridade completa com traits, runtime genérico, heap arbitrário ou classes.

O ABI de registros nativos aceita registros concretos com int, bool, string, registros aninhados compatíveis e campos f64 em registros locais e parâmetros por valor. Retornos empacotados (incluindo construtores de classe e writeback exclusivo) e enums empacotados com campos f64 rejeitam explicitamente esse layout; campos f32 não são suportados. Vetores arbitrários como campos, `Value` dinâmico, reflexão de enums ou registros genéricos, mutação de tipo, atribuição de snapshot, escape de snapshots e introspecção de funções/closures ficam fora deste perfil. Reflexão primitiva/heterogênea permanece disponível na VM/Rust. Formas verificadas não suportadas são diagnosticadas em vez de simuladas. Consulte [garantias do backend nativo](astra-safety.md), [runtime de reflexão](../../crates/astra-vm/src/reflect.rs), [lowering de reflexão verificada](../../crates/astra-vm/src/native_contract/named_adt/reflect.rs) e [testes CLI nativos](../../crates/astra-vm/tests/native_reflect_cli.rs).
