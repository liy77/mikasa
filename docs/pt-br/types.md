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

### Quando usar `auto`

`auto` pede que o compilador infira um tipo concreto na declaração ou no
retorno. Não introduz um novo tipo de runtime nem aloca um objeto auxiliar.
Por exemplo, `auto visitas = 42` infere `int`, enquanto
`auto ativo = true` infere `bool`. Use `mut visitas = 42` para um
contador mutável de tipo inferido; mudar para booleano é rejeitado no
Astra verificado e no Rust. A VM comum mantém suas regras gerais de
execução dinâmica; use `mikasa check --backend native` (ou a VM com
ownership) quando precisar das garantias estáticas. Especifique
`items: Vec<int> = []` em vez de presumir que uma coleção vazia revela
seu tipo de elemento. A inferência do retorno funciona nas expressões
suportadas; anotações explícitas tornam uma API pública mais estável e
evitam ambiguidades.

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

## Tipos phantom: identidade em compilação sem armazenar o marcador

Um parâmetro phantom permite distinguir dois tipos mesmo quando os campos
armazenados são idênticos. Isso é útil para identificadores de domínio (o ID
de um usuário não é o ID de um pedido), unidades de medida e estados de uma
API. Não é uma string, ponteiro ou objeto alocado em runtime.

```mika
struct UserKind {}
struct OrderKind {}

struct Identifier<Tag> {
    phantom Tag
    value: int
}

func int read_user(id: Identifier<UserKind>) {
    return id.value
}

func main() {
    auto user = Identifier::<UserKind> { value: 42 }
    auto order = Identifier::<OrderKind> { value: 42 }
    println(read_user(user))
    // read_user(order)  // error: different marker identity
}
```

`auto user` conserva `Identifier<UserKind>`: a inferência não apaga o
marcador. `Identifier<OrderKind>` é outro tipo nominal, não um alias para
um inteiro e não se converte implicitamente. Uma conversão de unidades deve
ser uma função explícita que valide ou transforme o valor interno.

No Rust gerado, `phantom Tag` é um `std::marker::PhantomData<Tag>` de
tamanho zero e participa da verificação de tipos do Rust. No Astra verificado,
cada combinação concreta de marcadores gera um registro nominal com
exatamente seus campos reais: o marcador ocupa **zero espaço ou posição
de argumento no nativo**. O compilador nativo e a VM verificada rejeitam
marcadores incompatíveis antes da execução; Rust rejeita a chamada em
compilação. A VM comum conserva o nome nominal e verifica os marcadores em
runtime nas declarações anotadas, campos de registros, atribuições diretas, conversões e
fronteiras de funções; não é o verificador estático completo.

O subconjunto portátil do Astra suporta:

- `struct Name<T> { phantom T; value: int }` e múltiplos marcadores
  (`phantom T, U`), com um a oito campos escalares reais `int`, `bool`
  ou `string`.
- Argumentos explícitos no literal `Name::<Tag> { ... }` e a anotação direta
  `Name<Tag>`; todo parâmetro genérico deve ser marcado exatamente uma vez.
- Marcadores concretos declarados como structs/enums, incluindo structs
  vazias usadas exclusivamente como marcadores; tipos primitivos
  `int`/`i64`, `bool`, `string` e `void`. As structs vazias são
  apenas tipos no Astra.
- Até quatro parâmetros e 256 tipos phantom concretos por programa.
  Continuam válidos os limites dos registros escalares.

O modelo completo de genéricos, variância, auto-traits e lifetimes do Rust,
registros/classes genéricos gerais, registros sem campos reais, containers
ou referências de registros phantom e garantias de ABI para FFI/reflexão
estão fora desse subconjunto portátil. O literal não adivinha o marcador:
use argumentos explícitos. O marcador não valida o valor ou a unidade por
si só (use um construtor ou função de validação para isso).

Execute o mesmo [exemplo de IDs e unidades tipados](../../examples/mikasa/phantom_native.mika):

```sh
mikasa run examples/mikasa/phantom_native.mika
mikasa run --backend vm examples/mikasa/phantom_native.mika
mikasa run --backend rust examples/mikasa/phantom_native.mika
```

## Qual tipo usar?

Prefira `int` para índices e contadores dentro do intervalo, `f64` para cálculo geral, `f32` para dados numéricos que economizam memória quando a precisão basta, `bool` para flags, `string` para texto e `Option`/`Result` em vez de valores sentinela. Use tipos explícitos nas APIs e `auto` para cálculos locais óbvios. Teste o backend alvo com `mikasa check --backend native` e execução real.

[Representação de tipos (repr)](repr.md).

## Bits

| Operador | Em `int` | Em `bool` |
| --- | --- | --- |
| `&` `\|` `^` | bit a bit | os dois, algum, só um; os dois lados sempre rodam |
| `<<` `>>` | desloca; `>>` mantém o sinal | não é aceito |

Cada um tem a sua atribuição: `&=`, `|=`, `^=`, `<<=`, `>>=`. A ordem é a do Rust: `*`, depois `+`, os deslocamentos, `&`, `^`, `|` e, por fim, as comparações. Um deslocamento fora de 0 a 63 encerra o programa na VM, no JIT e no AOT. [Exemplo](../../examples/native/bits.mika).
