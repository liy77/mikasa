# Bibliotecas portáteis de arrays, vetores, opcionais, resultados, defaults e operadores

[English](../en/portable-std.md).

Os seis módulos são escritos em Mikasa, sem broker, código estrangeiro ou
acesso ao sistema. Usam o perfil escalar/vetorial/ADT verificado do AOT
independente, VM, VM com ownership e Rust gerado. No Precise, as importações
referem-se aos módulos originais `std::array`, `std::vec`, `std::option`,
`std::result`, `std::default`, `std::ops` do Rust. A API ordinária não
promete genéricos constantes, traits, iteradores ou alocação arbitrários.

## Início rápido — leitura com menos código

```mika
import { Array } from @array
import { IntVec } from @vec
func main() {
    values = Array::repeat(7,3)
    println(IntVec::getOr(&values,2,0))
}
```

Imprime 7. Array::repeat e Array::repeatBool verificam comprimento
0–65.536 antes da alocação. Comprimento inválido encerra a execução
verificada; use array_repeat_int para erros recuperáveis.
IntVec::getOr, firstOr, lastOr usam valores alternativos explícitos
em ausência. BoolVec::getOr, any, all, countTrue consultam vetores
bool. São classes escritas em Mikasa, compatíveis com VM, VM owned, Rust
gerado e AOT independente. Não alteram a biblioteca padrão Rust no Precise.

## @array — forma de comprimento fixo

A representação portátil é `Vec<int>` ou `Vec<bool>` de comprimento
explícito; o perfil verificado não aceita arrays Rust `[T; N]` cruzando
fronteiras de funções.

- `array_repeat_int(value,length) -> Result<Vec<int>,int>`: repete o valor.
- `array_copy_exact_ints(&values,length)`: valida o comprimento e copia.
- `array_swap_ints(values,a,b)` e `array_replace_int(values,index,value)`:
  consomem e alteram o vetor sem mudar o comprimento; verificam índices.
- `array_repeat_bool(value,length) -> Vec<bool>`: comprimento exato,
  com precondição 0–65.536; comprimento inválido aborta antes de alocar,
  pois `Result<Vec<bool>,int>` ainda não está disponível no AOT verificado.

## @vec — vetores verificados

- `vec_get_int(&values,index)` e `vec_get_bool(&values,index)` retornam
  `Result<int,int>` e `Result<bool,int>`; rejeitam índices negativos
  e fora dos limites.
- `vec_concat_ints(&left,&right)`, `vec_insert_int(&values,index,value)`,
  `vec_remove_int(&values,index)`, `vec_resize_ints(&values,length,fill)`,
  `vec_take_ints(&values,length)`, `vec_drop_ints(&values,length)` criam
  novos vetores. Inserção permite índice == comprimento; take/drop exigem
  comprimento dentro da entrada; resize permite crescer.
- `vec_count_true(&values)`, `vec_any_true(&values)`,
  `vec_all_true(&values)` consultam vetores bool. Em vetor vazio, all retorna
  verdadeiro e any falso.

Operações de array/vetor com Result retornam `Err(1)` para forma/índice
inválido e `Err(2)` quando a saída excederia 65.536 elementos. O limite
não representa cota global de memória. Use `@collections` para ordenar,
inverter e deduplicar; `@slice` para comparar e copiar intervalos;
`@iter` para busca/min/max inteiros.

## @option e @result — alternativas tipadas

As funções retornam as variantes reais da linguagem. Faça match exaustivo
imediatamente no chamador:

```mika
import { option_get_int } from @option
import { result_require_range } from @result
func main() {
    values: Vec<int> = [4,5,6]
    match option_get_int(&values,1) {
        Some(v) => { println(v) }
        None => { println("missing") }
    }
    match result_require_range(5,0,10,42) {
        Ok(v) => { println(v) }
        Err(code) => { println(code) }
    }
}
```

- `option_int_if(condition,value)`, `option_nonzero_int(value)`,
  `option_get_int(&values,index)`, `option_first_int(&values)`,
  `option_last_int(&values)`: retornam `Option<int>`; ausência é `None`.
- `result_int_if(condition,value,error)`, `result_bool_if(condition,value,error)`,
  `result_require_nonzero(value,error)`,
  `result_require_range(value,lower,upper,error)`: retornam
  `Result<int,int>` ou `Result<bool,int>`, preservando o código fornecido.
  Os limites são inclusivos; faixa invertida falha.

AOT verificado não suporta combinadores genéricos com argumentos
Option/Result arbitrários, closures de map, nem os payloads `Option<bool>`
e `Result<Vec<bool>,int>` aqui. Não confunda ausência com valor falso.

## @default e @ops

- `default_int()` → 0; `default_bool()` → false;
  `default_vec_int()` / `default_vec_bool()` → vetores vazios novos.
  Funções explícitas, não o trait Rust `Default`.
- `ops_floor_div(a,b)`: divisão arredondada para menos infinito;
  `ops_euclidean_rem(a,b)`: resto não negativo. Rejeitam divisor zero
  e i64.min / -1.
- `ops_checked_shift_left(value,count)`: multiplica por potência de dois
  com verificação de overflow, diferentemente do shift Rust que verifica
  apenas a largura; `ops_arithmetic_shift_right(value,count)`: desloca
  preservando sinal. Contagens aceitas: 0–63.
  Retornam `Result<int,int>`: erro 1 overflow; erro 2 divisor zero ou
  contagem inválida. Outras operações verificadas estão em `@num` e `@bits`.

[Exemplo executável completo](../../examples/mikasa/portable-std.mika).

```sh
mikasa vm run examples/mikasa/portable-std.mika
mikasa vm build examples/mikasa/portable-std.mika --native -o portable-std
./portable-std
```

A última rota gera código de máquina independente, não um launcher de serviços.

## @fmt, @primitive, @error e @panic

Também escritas em Mikasa puro; não são os traits originais do Rust.

- `fmt_int_bytes(value)`, `fmt_int_radix_bytes(value,radix)`,
  `fmt_bool_bytes(value)` produzem bytes ASCII em `Vec<int>`. Base 2–36,
  letras minúsculas e sinal negativo. Formatação por base retorna Result;
  Err(1) indica base inválida; `fmt_radix_valid` verifica a base.
  O algoritmo representa i64.min sem overflow. A saída em bytes é
  deliberada: formatação arbitrária de strings e traits Rust não estão em
  todos os perfis verificados.
- `int_min()`, `int_max()`, `int_bits()`, `int_is_negative(value)`,
  `int_is_positive(value)`, `int_signum(value)`, `int_is_even(value)`,
  `bool_not(value)`, `bool_xor(a,b)` operam nos tipos i64/bool
  portáteis existentes; não importam aliases primitivos Rust.
- `error_is_status(status)`, `error_from_status(status,value)`,
  `error_require(condition,code)`, `error_status_kind(status)`
  ajudam a tratar códigos explicitamente. Status zero é sucesso; não
  zero vira Err(status). Kind retorna -1, 0 ou 1 conforme o sinal.
  Não implementa objetos Error dinâmicos nem cadeia de causas.
- `panic_assert(condition)` é uma asserção fatal verificada.
  `panic_now()` falha incondicionalmente. Usam precondições em runtime,
  encerrando a execução verificada em falha. O AOT poderá reportar
  erro genérico aritmético/de contrato; não oferece catch_unwind,
  continuação em erro nem garantias de unwinding Rust.

[Exemplo escalar](../../examples/mikasa/portable-scalar.mika).
Precise continua importando os módulos reais do Rust. Traits de formatação
arbitrários, Any/reflexão, Pin, marker, hints de otimização e backtraces
não estão implícitos.
