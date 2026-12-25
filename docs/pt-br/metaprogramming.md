# Metaprogramação em tempo de compilação

[English](../en/metaprogramming.md)

O Mikasa avalia as formas de metaprogramação em um frontend compartilhado, após a expansão de macros declarativas e seleção de alvo, antes da geração para VM, VM com ownership, JIT, AOT nativo ou Rust. Não há chamadas em runtime, interpretador externo ou plugin do compilador.

## Constantes nomeadas e asserções

```mika
comptime_const(BASE, 16)
comptime_const(CAPACITY, BASE * 4)
comptime_assert(CAPACITY >= 64, "capacity contract")

func main() {
    println(comptime(CAPACITY))
}
```

Saída: 64. A constante é local ao arquivo, declarada antes do uso, imutável e acessível exclusivamente em expressões comptime, outras constantes ou asserções. Nomes usam letras ASCII maiúsculas, dígitos e sublinhados, começando por letra. Nomes repetidos, referências futuras, variáveis de runtime, tipos escalares incompatíveis e overflow inteiro são erros de compilação. Declarações e asserções bem-sucedidas são removidas por completo. Uma asserção falsa interrompe a compilação antes de executar main; a mensagem opcional é uma string avaliada na compilação. Ambas as formas são declarações independentes no escopo do arquivo.

## Metadados estáticos de registros

```mika
struct Profile { score: int, label: string, active: bool }

comptime_const(FIELD, ct_field_name("Profile", 1))
comptime_assert(ct_field_count("Profile") == 3, "layout changed")
comptime_assert(ct_field_type("Profile", "score") == "int")

func main() {
    println(comptime(FIELD)) // label
    println(comptime(ct_has_field("Profile", "active"))) // true
}
```

Os metadados vêm da declaração real de um struct concreto local ao arquivo, depois de macros e seleção de alvo. Não é necessária uma instância. Os campos seguem a ordem de declaração (diferente da ordenação alfabética de `@reflect` em runtime). A grafia dos tipos declarados é normalizada para os tipos e containers do Mikasa, não informa layout de ABI, tamanho em bytes, resolução de aliases ou especialização de tipos. Tipos importados, classes/herança, structs genéricos ou com invariantes, nomes ambíguos e declarações malformadas estão fora deste perfil; consultar esses casos falha. Campo inexistente ou índice fora do intervalo causa erro de compilação, exceto `ct_has_field`, que retorna falso para um campo ausente em struct suportado.

| Intrínseca em forma comptime | Retorno |
|---|---|
| `ct_type(value)` | `int`, `bool` ou `str` de um escalar avaliado |
| `ct_len(text)` / `ct_bytes(text)` | Quantidade de escalares Unicode / bytes UTF-8 |
| `ct_min(a,b)` / `ct_max(a,b)` | Menor / maior inteiro |
| `ct_field_count("Type")` | Quantidade de campos diretos |
| `ct_field_name("Type",index)` | Nome do campo pelo índice de declaração (base zero) |
| `ct_field_type("Type","field")` | Tipo declarado do campo |
| `ct_has_field("Type","field")` | Se o campo existe |

## Composição com macros e seleção de alvo

Macros declarativas podem gerar declarações reais, asserções e expressões comptime, inclusive structs introspectados depois. Veja [macros declarativas](macros.md). A seleção por atributo funciona para constantes e asserções, removendo variantes incompatíveis antes da avaliação:

```mika
#[config(windows)]
comptime_const(FLAVOR, "win")
#[config(not(windows))]
comptime_const(FLAVOR, "other")
func main() { println(comptime(FLAVOR)) }
```

Use `comptime(if condition { a } else { b })` para avaliação condicional escalar: ambos os ramos devem ter tipo escalar compatível, e só o escolhido é avaliado na compilação. Não há execução arbitrária de código-fonte, leitura de arquivos, rede, callbacks arbitrários, reflexão de instâncias em runtime ou geração irrestrita de código. Expressões têm limite de 4 KiB, 128 tokens e profundidade 32; cada arquivo suporta até 128 constantes e 1024 formas. Metadados limitam-se a 128 registros concretos, 256 campos por registro e 16 KiB por declaração. Mensagens de asserção têm até 256 bytes. Veja o [exemplo executável](../../examples/native/metaprogramming.mika).

```sh
mikasa run examples/native/metaprogramming.mika
mikasa run --backend vm examples/native/metaprogramming.mika
mikasa check examples/native/metaprogramming.mika
```

`--backend rust` funciona em um projeto Mikasa com Cargo; o JIT opcional usa o mesmo frontend. O executável nativo independente não depende de metaprogramação em runtime.