# Expansão da biblioteca padrão nativa

[English](../en/native-library-expansion.md)

Os módulos abaixo são escritos em Mikasa, não são crates Rust importados do
host. Eles usam int e bool, Result verificado, Vec<int> com ownership e
empréstimos compartilhados. Imports nomeados são resolvidos pelo Astra. O
executável AOT independente não precisa de Cargo nem runtime Rust. São
subconjuntos concretos das APIs inspiradas em Rust, não compatibilidade
integral com traits e iteradores genéricos.

```mika
import { count_ones, test_bit } from @bits
import { sort_unstable_ints, lower_bound_ints } from @collections
import { position } from @iter
import { try_u8 } from @convert
import { starts_with_ints } from @slice

func main() {
    println(count_ones(-1))
    values = sort_unstable_ints([7, 1, 7, 4])
    println(lower_bound_ints(&values, 7))
    prefix: Vec<int> = [1, 4]
    println(starts_with_ints(&values, &prefix))
    match position(&values, 7) {
        Ok(index) => { println(index) },
        Err(code) => { println(code) }
    }
}
```

| Módulo | APIs portáveis |
| --- | --- |
| bits | count_ones, count_zeros, is_power_of_two, test_bit, set_bit, clear_bit, toggle_bit |
| collections | reverse_ints, sort_unstable_ints, lower_bound_ints, contains_sorted_ints, dedup_ints |
| iter | count, position, any_equal, all_equal, min_value, max_value |
| convert | try_i8, try_i16, try_i32, try_u8, try_u16, try_u32, bool_to_int, try_bool |
| slice | equal_ints, starts_with_ints, ends_with_ints, copy_range_ints |

bits trabalha com a representação em complemento de dois de 64 bits; índices
fora de 0 a 63 retornam Err(1). convert verifica intervalos sem mudar a largura
de armazenamento do int; try_bool aceita somente 0 e 1.

collections consome o vetor para inverter, ordenar por heapsort (tempo
O(n log n), memória adicional O(1)) e remover duplicatas consecutivas (novo
vetor possuído). lower_bound e contains_sorted exigem dados ordenados; a
posição retornada pelo primeiro é a ocorrência inicial ou índice de inserção.
iter lê um vetor emprestado; position retorna Err(1) se ausente, min/max
retornam Err(1) se vazio; all_equal de vetor vazio é true. slice compara
vetores emprestados e copia um intervalo semiaberto para um novo Vec, ou
retorna Err(1) para limites inválidos.

As rotas exercitadas pelos testes CLI são VM comum, bytecode, Rust e Astra
AOT direto; JIT opcional precisa de teste próprio. Ownership e locks de fonte
verificados exigem uma cópia explícita do módulo no projeto. Não há retornos
arbitrários de referências, iteradores definidos pelo usuário ou sincronização.

Exemplos: [bits/collections/iter](../../examples/mikasa/native-collections-bits.mika)
e [convert/slice](../../examples/mikasa/native-convert-slice.mika).
