# Bibliotecas portáteis de arrays, vetores, opcionais, resultados, defaults e operadores

[English](../en/portable-std.md).

Os seis módulos são escritos em Mikasa, sem broker, código estrangeiro ou
acesso ao sistema. Usam o perfil escalar/vetorial/ADT verificado do AOT
independente, VM, VM com ownership e Rust gerado. No Rust gerado, as importações
referem-se aos módulos originais `std::array`, `std::vec`, `std::option`,
`std::result`, `std::default`, `std::ops` do Rust. A API ordinária não
promete genéricos constantes, traits, iteradores ou alocação arbitrários.

## Início rápido — leitura com menos código

```mika
import { Array } from @array
import { IntVec } from @vec
func main() {
    values = Array::repeat(7,3)
    println(IntVec::get_or(&values,2,0))
}
```

Imprime 7. Array::repeat e Array::repeat_bool verificam comprimento
0–65.536 antes da alocação. Comprimento inválido encerra a execução
verificada; use array_repeat_int para erros recuperáveis.
IntVec::get_or, first_or, last_or usam valores alternativos explícitos
em ausência. BoolVec::get_or, any, all, count_true consultam vetores
bool. São classes escritas em Mikasa, compatíveis com VM, VM owned, Rust
gerado e AOT independente. Não alteram a biblioteca padrão Rust no Rust gerado.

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

### Formatação nativa com @fmt

`@fmt` produz vetores UTF-8 próprios (`Vec<int>`) sem Cargo nem broker.
Use `@text_data` para decodificá-los e exibir o texto:

```mika
import { Fmt } from @fmt
import { utf8_from_bytes } from @text_data

func main() {
    bytes = Fmt::grouped(1234567)
    println(utf8_from_bytes(bytes).unwrap())
}
```

Resultado: `1,234,567`. Rode com `mikasa run main.mika` ou compile com
`mikasa build main.mika -o report` (use `report.exe` no Windows).
O resultado é código de máquina independente, não um programa gerado em Rust. O exemplo também foi verificado na VM, artefato owned, JIT opcional e Rust gerado; a API nativa não depende deles.

| Necessidade | API |
| --- | --- |
| Formas curtas | `Fmt::integer`, `Fmt::boolean`, `Fmt::hex`, `Fmt::binary`, `Fmt::octal`, `Fmt::grouped`, `Fmt::decimal` (duas casas decimais) |
| Inteiro personalizado | `fmt_int_options_bytes(value,radix,upper,prefix,sign,group,separator,min_digits)`: base 2–36, prefixo apenas em 2/8/16, sinal 0 apenas negativo / 1 mais explícito / 2 espaço em não negativos, agrupamento 0 desativado ou 1–64, separador ASCII 32–126 quando agrupado, mínimo de dígitos 0–64 |
| Inteiros avulsos | `fmt_int_bytes`, `fmt_int_radix_bytes`, `fmt_radix_valid`, `fmt_bool_bytes` originais e `fmt_hex_bytes`, `fmt_binary_bytes`, `fmt_octal_bytes`, `fmt_grouped_bytes`; magnitude com sinal inclusive i64.MIN |
| Ponto flutuante | `fmt_float_fixed_bytes(value,precision)`, `fmt_float_scientific_bytes(value,precision,upper)`; 0–18 casas, conversão IEEE binary64 exata e arredondamento ao par mais próximo, preserva zero com sinal, `inf`, `-inf`, `nan`; expoente com sinal e no mínimo dois dígitos |
| Alinhamento | `fmt_align_bytes(text,width,fill,direction)` com 0 esquerda/1 direita/2 centro (excedente ímpar à direita), ou `fmt_pad_left_bytes`, `fmt_pad_right_bytes`, `fmt_center_bytes`; preenchimento é escalar Unicode inteiro |
| Truncamento | `fmt_truncate_bytes(text,maximum,ellipsis)`; não divide escalar UTF-8, U+2026 opcional ocupa uma posição do máximo |
| Repetição e junção | `fmt_repeat_text_bytes(text,count)`; `fmt_join_ints_bytes(values,separator)` consome vetor de inteiros próprio |
| Tabelas numéricas | `fmt_table_row_bytes(&values,&widths,separator)`: campos decimais alinhados à direita, larguras mínimas, vetores de mesmo comprimento, separador ASCII imprimível, sem separador final |
| Diagnósticos | `fmt_quote_bytes(text)`: escapa aspas, barras invertidas e controles ASCII; preserva UTF-8; não é serializador JSON |

As funções avançadas retornam `Result<Vec<int>,int>`. `Err(1)` indica opções
ou dimensões inválidas e `Err(2)` indica entrada/saída acima do limite de
65.536 bytes/itens. Alinhamento e truncamento contam escalares Unicode,
**não clusters de grafemas nem colunas de terminal**. Formatação regionalizada,
representação float mais curta, traits genéricos, templates arbitrários e
aritmética decimal monetária não fazem parte da API. O arredondamento usa o
valor binário real, não a grafia decimal original: 1.125 com duas casas vira
1.12, e 1.375 vira 1.38.

Veja o [exemplo legível](../../examples/mikasa/fmt-showcase.mika) e os
[testes de limites](../../examples/mikasa/fmt-extended.mika). Os formatadores
em bytes usam fonte Mikasa no AOT independente, AOT hospedado quando combinado
com serviços, VM e VM verificada; a rota Rust opcional reaproveita o mesmo
algoritmo e a conversão nativa de bits. Não há renderer nem serviço JSON.
O suporte nativo continua específico ao perfil, sem promessa de compatibilidade
genérica com formatação do Rust.

### Outros auxiliares escalares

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
Rust gerado continua importando os módulos reais do Rust. Traits de formatação
arbitrários, Any/reflexão, Pin, marker, hints de otimização e backtraces
não estão implícitos.

### Formatação tipada, unidades de bytes e contexto de erros

`Fmt::template("tarefas: {}", [42])` retorna bytes UTF-8 verificados. Cada
`{}` consome um inteiro; `{{` e `}}` produzem chaves literais. Todos os valores
precisam ser consumidos. Chaves inválidas ou aridade incorreta retornam erro 1.
Mais de 65.536 bytes de saída retorna erro 2, sem resultado parcial.
`Fmt::byte_size(1536,true)` retorna `1.5 KiB`; false utiliza unidades decimais
(`kB`, `MB`, etc.). Valores não negativos até i64::MAX são arredondados para
uma casa decimal por aritmética inteira exata, promovendo a unidade quando
necessário. As funções de nível inferior são `fmt_template_ints_bytes` e
`fmt_byte_size_bytes`. `Fmt::fixed`, `scientific`, `align`, `truncate` e
`quote` expõem as operações verificadas existentes pela classe tipada.

`ErrorInfo::new(code,domain,detail)` preserva status, domínio e detalhe numéricos
definidos pelo aplicativo. Consulte `is_error()`, `is_success()`, `kind()` ou
`matches(domain,code)`. `error_first(primary,cleanup)` preserva o primeiro
status diferente de zero; `error_require_int(condition,value,code)` retorna
Result explícito. Campos de mensagem dinâmica ainda não são suportados para
records standalone. `panic_assert_message` e `panic_with_message` escrevem o
diagnóstico fornecido em stderr antes da terminação fatal verificada;
`panic_assert_eq_int` e `panic_assert_ne_int` verificam comparações de inteiros.
Não simulam unwind ou catch.

Veja o [exemplo completo de conformidade](../../examples/mikasa/fmt-errors-native.mika)
com saídas equivalentes no Native AOT e na VM e exemplos de limites.
