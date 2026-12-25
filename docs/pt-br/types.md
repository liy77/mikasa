# Tipos, variáveis e inferência

[English](../en/types.md)

Um tipo descreve o significado de um valor, quais operações são permitidas e como ele entra em uma função. Mikasa consegue inferir tipos locais quando há informação suficiente. Um valor inferido com `auto` não é uma variável sem tipo que pode trocar livremente de tipo.

## Declare uma variável

```mika
func auto twice(value: int) {
    return value * 2
}

func main() {
    auto count = 21
    mut total: int = twice(count)
    total += 1
    label: string = "Total"
    println("${label}: ${total}")
}
```

- `count = 21` e `auto count = 21` introduzem um valor imutável com tipo inferido.
- `mut total: int = ...` declara explicitamente um inteiro com sinal que pode ser reatribuído. `mut` altera a mutabilidade, não o tipo.
- `func auto twice(value: int)` infere um tipo de retorno pelo corpo. Se faltar informação, anote o retorno: `func int twice(value: int)`.
- Use tipo concreto nos parâmetros de APIs públicas portáteis. A VM comum aceita `x: auto`; o Astra verificado pode especializar chamadas diretas suportadas quando o tipo do argumento é concreto e consistente entre chamadas. O Rust gerado exige parâmetro com tipo explícito ou parâmetro genérico declarado. `auto` não significa polimorfismo genérico.

O [exemplo de auto](../../examples/mikasa/auto_bindings.mika) imprime 14 na forma portátil de inferência do retorno. Rode `mikasa run` em um host nativo suportado ou escolha `--backend vm` / `--backend rust` explicitamente.

## Valores escalares

| Sintaxe Mikasa | Significado | Sintaxe Rust |
| --- | --- | --- |
| int, int64, i64 | Inteiro de 64 bits com sinal, de -2^63 a 2^63-1 | i64 |
| int8, int16, int32 | Inteiros com sinal de 8, 16 e 32 bits | i8, i16, i32 |
| uint, uint64, u64 | Inteiro de 64 bits sem sinal, de 0 a 2^64-1 | u64 |
| uint8, uint16, uint32 | Inteiros sem sinal de 8, 16 e 32 bits | u8, u16, u32 |
| float32, f32 | IEEE 754 binary32, cerca de 7 dígitos decimais significativos | f32 |
| float, float64, f64 | IEEE 754 binary64, cerca de 15–17 dígitos significativos | f64 |
| bool | Valor lógico true ou false | bool |
| string, String | Texto UTF-8 | String |
| str, &str | Fatia de texto / empréstimo no Rust; lane de texto no Astra verificado | str, &str |
| void, () | Função sem valor útil como retorno (unit) | () |

As larguras na tabela descrevem a sintaxe e o Rust gerado. A VM comum armazena os inteiros em uma lane de 64 bits com sinal e floats em binary64. O compilador nativo verificado aceita operações escalares com inteiros de 64 bits e aritmética binary32/binary64 explícita. Escrever uma largura menor ou sem sinal não garante, por si só, overflow, layout ou representação idênticos em todos os backends Astra. Use o perfil portátil `int` e as conversões verificadas de `@convert` para validar intervalos entre backends. Para larguras de ABI externa, use os bindings C explícitos. `usize`, `isize`, `i128` e `u128` podem ser emitidos em Rust; não suponha que todos existam no Astra.

Dividir um inteiro por zero é erro no perfil inteiro verificado. Divisão de ponto flutuante segue as regras IEEE (pode gerar infinito ou NaN). Floats têm precisão finita: use tolerância ou comparação apropriada ao domínio em vez de exigir que cada resultado decimal seja exato.

```mika
func main() {
    value: int = 42
    precise: f64 = 2.5
    single: f32 = 2.5
    println(value)
    println(precise * 2.0)
    println(single.sqrt() > 1.0)
}
```

Use `as f32`, `as f64` ou `as int` para casts escalares nativos documentados. Conversões com checagem e saturação estão nos [auxiliares numéricos](stdlib-numeric.md). Nem todo método de um primitivo Rust existe em todos os backends.

Texto é UTF-8: tamanho em bytes não equivale à quantidade de caracteres Unicode. Use os auxiliares de texto e UTF-8 documentados, sem tratar cada byte como se fosse um caractere. Para dados binários arbitrários, use `@buffer`.

## Tipos compostos

| Tipo | Utilização |
| --- | --- |
| Vec<T> | Sequência redimensionável de T |
| [T; N] | Array de tamanho fixo nas formas Rust suportadas; vetores nativos têm regras próprias |
| (A, B) | Tupla com valores de tipos independentes |
| Option<T> ou T? | Some(value) ou None, valor opcional |
| Result<T,E> | Ok(value) ou Err(error), falha explícita |
| &T | Empréstimo compartilhado, sem transferir propriedade |
| &mut T | Empréstimo mutável exclusivo, pode atualizar o proprietário |
| &[T] | Fatia compartilhada de uma sequência, vinculada à vida da fonte nas formas verificadas |
| HashMap<K,V>, HashSet<T>, VecDeque<T> | Coleções tipadas; coleções genéricas nativas especializam int/bool |

O subconjunto nativo verificado aceita os tipos de elemento, campos de registros, formas de tuplas e payloads Result documentados. Rust aceita tipos genéricos mais amplos; a VM comum não implementa o borrow checker completo de Rust. Veja [coleções](native-collections.md), [empréstimos](astra-ownership.md), [lifetimes](astra-lifetimes.md) e [garantias de cada backend](astra-safety.md).

```mika
struct Point { x: int, y: int }

func int area(point: Point) {
    return point.x * point.y
}

func main() {
    point = Point { x: 6, y: 7 }
    values: Vec<int> = [10, 20, 30]
    println(area(point))
    println(values[1])
}
```

Um `struct` cria um tipo nomeado; um `enum` define variantes alternativas. Classes agrupam campos e métodos e aceitam as formas documentadas de herança/interfaces. A representação interna não é automaticamente uma ABI C ou Rust. Para layouts em fronteiras externas, consulte [integração C](native-c-ffi.md).

## Qual tipo usar?

Prefira `int` para índices e contadores dentro do intervalo, `f64` para cálculo geral, `f32` para dados numéricos que economizam memória quando a precisão basta, `bool` para flags, `string` para texto e `Option`/`Result` em vez de valores sentinela. Use tipos explícitos nas APIs e `auto` para cálculos locais óbvios. Teste o backend alvo com `mikasa check --backend native` e execução real.

[Representação de tipos (repr)](repr.md).
