# Mikasa × Rust × C: rodada de 17/12/2026

[English](../en/astra-benchmark-2026-12-17.md)

Veja também a [rodada seguinte de otimizações AOT/JIT](astra-benchmark-speed-follow.md).

O compilador Astra medido é o **`39c6b65`**. Referência anterior: `f0437d2`.
Linux x86-64, AMD EPYC 9V45, Rust 1.100.1 e GCC 14.2.0. Os processos
cronometrados foram fixados na CPU lógica 2, exceto na rodada de controle adicional da CPU 6.
O host é compartilhado; diferenças próximas ou com grande dispersão
não contam como vitórias firmes.

Astra compilou mais rápido nas sete cargas. Na comparação direta com C
sem as checagens extras, as medianas favoreceram o Mikasa em recorrência,
soma/subtração, desvio e chamadas, favoreceram o C em resto com sinal e
praticamente empataram no vetor. O maior ganho entre revisões do Astra
foi nas chamadas: 27,04% menos tempo por par, com 20 de 20 pares melhores.

## Rust e C com checagens

Milissegundos, **mediana (p90)**, 12 amostras e três aquecimentos por
caso. A ordem das três ferramentas alterna. A compilação mede do fonte
até o executável; a execução mede o processo do binário já pronto.
A suíte confere todas as saídas, além de cinco falhas aritméticas esperadas.

### Compilação

| Caso | Mikasa AOT | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recorrência | 1,33 (3,50) | 51,63 (57,01) | 28,18 (31,71) |
| Soma/subtração | 1,27 (1,54) | 48,72 (74,69) | 27,32 (28,80) |
| Desvio | 1,40 (1,59) | 51,94 (61,61) | 29,78 (35,82) |
| Chamadas aninhadas | 1,30 (1,42) | 50,17 (51,05) | 27,43 (29,36) |
| Resto com sinal | 1,32 (1,72) | 48,00 (50,93) | 29,78 (30,24) |
| Travessia de vetor | 1,43 (1,55) | 64,02 (65,97) | 33,58 (34,39) |
| 512 funções | 4,15 (6,26) | 73,77 (83,13) | 55,63 (58,25) |

### Execução

| Caso | Mikasa AOT | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recorrência | 35,97 (36,69) | 39,64 (40,16) | 39,59 (40,19) |
| Soma/subtração | 5,26 (5,38) | 9,02 (9,29) | 8,63 (8,94) |
| Desvio | 74,62 (76,92) | 81,80 (84,64) | 80,60 (82,09) |
| Chamadas aninhadas | 62,14 (70,19) | 86,00 (108,62) | 78,97 (82,33) |
| Resto com sinal | 40,79 (41,10) | 42,53 (43,15) | 42,01 (42,51) |
| Travessia de vetor | 15,25 (15,67) | 15,55 (16,73) | 15,28 (15,63) |

A carga de 512 funções mede apenas compilação: o Rust e o C podem
pré-calcular a resposta. A carga de vetor inclui alocação, embaralhamento
e 4 milhões de acessos dependentes, não apenas o laço final.

## Antes e depois no Astra

Vinte pares alternados na mesma CPU, com quatro aquecimentos. A melhora
pareada é a mediana da redução de tempo em cada par (positiva é melhor);
as medianas absolutas das duas colunas são calculadas separadamente.

| Execução | Antes (ms) | Depois (ms) | Menos tempo por par | Pares mais rápidos |
| --- | ---: | ---: | ---: | ---: |
| Recorrência | 35,42 | 35,40 | -0,05% | 9/20 |
| Soma/subtração | 5,51 | 5,44 | 1,81% | 12/20 |
| Desvio | 79,47 | 75,21 | 6,74% | 16/20 |
| Chamadas aninhadas | 83,92 | 61,12 | 27,04% | 20/20 |
| Resto com sinal | 41,22 | 41,46 | -0,23% | 9/20 |
| Travessia de vetor | 15,66 | 15,54 | 0,68% | 13/20 |

O backend x86-64 agora otimiza certos testes de resto por potência
de dois sem perder o sinal; usa produto de duas metades para resto em
certos auxiliares, com divisão assinada para entradas fora do intervalo
provado; e embute a leitura de vetor em laços com os mesmos testes de
nulo e de limites. Os testes de compilador cobrem valores extremos,
avaliação única e falhas de índice. Não se desativaram checagens do Mikasa.

## Comparação direta com C comum

Aqui, o C usa `-std=c23 -O3`, operadores comuns e, apenas na carga de
vetor herdada da suíte, indexação direta. Só se usa essa versão para as
entradas fixas com limites matematicamente conhecidos. A permutação
contém exclusivamente índices válidos; o cursor começa em zero e nunca
sai dela. O gerador produz um resto em `[0, i)` antes de cada troca,
o produto cabe em i64 e o total da travessia não supera
`4_000_001 * 65_535`. O fixture de C comum passou também sob ASan
(sem detecção de leaks) e UBSan, fora da cronometragem.

As duas versões são executadas alternadamente sobre os mesmos casos
(CPU 2, 12 amostras, milissegundos, mediana e p90).
Há uma repetição independente na CPU 6, incluída nos dados brutos.

| Caso | Mikasa AOT com checagens | C comum |
| --- | ---: | ---: |
| Recorrência | 36,66 (44,95) | 39,64 (40,64) |
| Soma/subtração | 5,35 (5,45) | 8,60 (9,09) |
| Desvio | 72,23 (75,44) | 79,86 (82,83) |
| Chamadas aninhadas | 63,40 (82,58) | 84,99 (115,23) |
| Resto com sinal | 45,44 (60,25) | 41,36 (47,13) |
| Travessia de vetor | 15,75 (17,51) | 15,81 (18,07) |

## JIT e AOT (recorrência)

Rodada separada, CPU 2, 11 amostras por cenário. Medianas em ms.
O JIT compila uma vez por processo; o grupo AOT abre um processo novo a
cada repetição. AOT usa um binário já compilado. Não é um teste de JIT
contra Rust ou C nem uma conclusão sobre outros programas.

| Repetições | Processo JIT | Preparação JIT | Execução JIT | Processos AOT |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 51,02 | 1,62 | 47,31 | 36,28 |
| 8 | 403,40 | 1,87 | 392,19 | 293,86 |

## Reprodução

```sh
cargo build --locked --release -p astra-vm --bin astra
taskset -c 2 bash scripts/bench_astra_rust_c.sh target/release/astra
taskset -c 2 bash scripts/bench_astra_revisions.sh ASTRA_ANTERIOR target/release/astra
taskset -c 2 bash scripts/bench_astra_rust_c.sh --compare-bounded target/release/astra
cargo build --locked --release -p astra-vm --features jit --bin astra
taskset -c 2 bash scripts/bench_astra_jit.sh target/release/astra
```

Nesta revisão, 730 testes do workspace passaram (um ignorado) e
Clippy estrito passou. O benchmark não cobre Windows, macOS, WebAssembly,
rede, concorrência nem aplicativos completos. O executável Windows
é emitido pela suíte, não medido no Linux.

Dados brutos: [três compiladores](../benchmarks/native-39c6b65-three-way.txt),
[revisões pareadas](../benchmarks/native-39c6b65-paired.txt),
[C sem checagens extras](../benchmarks/native-39c6b65-bounded.txt),
[repetição com C na CPU 6](../benchmarks/native-39c6b65-bounded-cpu6.txt) e
[JIT/AOT](../benchmarks/native-39c6b65-jit.txt).
