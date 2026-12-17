# Astra: otimizações de resto assinado e JIT

[English](../en/astra-benchmark-speed-follow.md)

Referência anterior: `57a386a` (código medido na época: `39c6b65`).
AOT medido: `798b673`. JIT medido: `c79896d`.
Linux x86-64, AMD EPYC 9V45, Rust 1.100.1, GCC 14.2.0. Os pares e
comparações abaixo alternaram os executáveis na CPU lógica 2.
O host é compartilhado; não trate diferenças pequenas como vitórias.

O AOT teve a menor mediana de compilação nas sete cargas. Frente ao
C comum, cinco cargas de execução tiveram diferença clara nas medianas;
a travessia de vetor ficou praticamente empatada. Em relação à versão
anterior, os maiores ganhos foram o resto com sinal no AOT e a
recorrência no JIT, ambos com 20 de 20 pares favoráveis.

## AOT: desempenho antes e depois

Medianas em ms, 20 pares depois de quatro aquecimentos. A redução é
calculada par a par, não dividindo as duas medianas mostradas.

| Carga | Antes (ms) | Depois (ms) | Menos tempo por par | Pares mais rápidos |
| --- | ---: | ---: | ---: | ---: |
| Recorrência | 36,39 | 36,59 | -0,55% | 7/20 |
| Soma/subtração | 5,61 | 5,64 | 0,92% | 12/20 |
| Desvio | 73,84 | 66,28 | 10,44% | 19/20 |
| Chamadas | 61,29 | 60,91 | 0,61% | 14/20 |
| Resto com sinal | 44,17 | 34,90 | 19,86% | 20/20 |
| Vetor | 15,95 | 16,03 | -0,32% | 10/20 |

Para resto por constante no laço, o caminho rápido verifica se o dividendo
cabe em i32 com sinal, usa o produto exato de duas metades e preserva o sinal
do resto. No domínio mais largo usa a implementação anterior. Potências
de dois e divisores adjacentes mantêm a via especializada anterior.
Nenhuma checagem sobre valores fornecidos pelo programa foi desligada.

## AOT: contra Rust e C23 com checagens

Mediana (p90) em ms, 12 amostras após três aquecimentos. A suíte verifica
todos os resultados e cinco falhas aritméticas. Compilar mede a produção
do executável pronto; executar mede o processo completo daquele binário.

### Compilação

| Carga | Mikasa | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recorrência | 1,26 (1,38) | 47,23 (49,35) | 26,76 (28,24) |
| Soma/subtração | 1,30 (2,81) | 48,11 (51,64) | 26,72 (28,78) |
| Desvio | 1,29 (1,45) | 50,71 (56,54) | 30,45 (32,81) |
| Chamadas | 1,48 (1,79) | 56,90 (65,36) | 30,36 (39,96) |
| Resto com sinal | 1,31 (1,55) | 59,63 (126,80) | 28,99 (30,78) |
| Vetor | 1,36 (1,51) | 61,99 (65,19) | 34,26 (35,48) |
| 512 funções | 4,18 (4,46) | 70,55 (75,62) | 57,44 (63,59) |

### Execução

| Carga | Mikasa | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recorrência | 35,30 (37,41) | 38,50 (40,38) | 38,53 (38,94) |
| Soma/subtração | 5,34 (5,47) | 8,99 (9,09) | 8,57 (8,69) |
| Desvio | 67,31 (76,03) | 81,32 (84,03) | 81,43 (93,94) |
| Chamadas | 60,90 (64,76) | 83,60 (90,51) | 77,27 (82,38) |
| Resto com sinal | 32,74 (33,70) | 41,80 (46,10) | 41,50 (44,15) |
| Vetor | 15,97 (19,48) | 15,92 (19,96) | 16,21 (20,21) |

## AOT: comparação direta com C comum

Mediana (p90) em ms. Usa as mesmas entradas fixas, com os limites
de C descritos no [relatório anterior](astra-benchmark-2026-12-17.md#comparação-direta-com-c-comum).
Só o C de referência roda sem essas checagens explícitas, sob o
pressuposto demonstrado de que essas entradas são seguras.

| Carga | Mikasa com checagens | C comum, -O3 |
| --- | ---: | ---: |
| Recorrência | 35,50 (37,00) | 38,83 (39,20) |
| Soma/subtração | 5,37 (5,45) | 8,70 (8,97) |
| Desvio | 66,61 (68,97) | 80,76 (82,80) |
| Chamadas | 63,19 (65,85) | 80,44 (83,06) |
| Resto com sinal | 34,25 (35,88) | 41,05 (44,81) |
| Vetor | 15,67 (16,77) | 15,87 (16,90) |

## JIT: antes e depois

Execução interna (tempo de máquina do convidado incluindo a saída),
20 pares após quatro aquecimentos. A rotina também registra preparação
e tempo do processo inteiro. Cada processo executa a carga uma vez;
o combustível continua finito.

A análise considera todas as escritas de cada local. Se não consegue
provar que uma soma, subtração ou multiplicação cabe no tipo, a
verificação de overflow permanece. Para certos restos não negativos
por uma constante da forma `2^k-1`, soma os grupos de `k` bits e
corrige uma vez, somente com limite provado. Os testes diferenciais
incluem ramos que invalidariam uma inferência baseada só na inicialização.

| Carga | Antes (ms) | Depois (ms) | Menos tempo por par | Pares mais rápidos |
| --- | ---: | ---: | ---: | ---: |
| Recorrência | 46,90 | 21,71 | 53,63% | 20/20 |
| Soma/subtração | 11,84 | 12,12 | -2,35% | 5/20 |
| Desvio | 87,56 | 83,37 | 4,14% | 18/20 |
| Chamadas | 91,91 | 91,42 | 0,63% | 12/20 |
| Resto com sinal | 44,86 | 43,68 | 2,40% | 18/20 |
| Vetor | 25,20 | 25,09 | 0,41% | 13/20 |

Na [rodada direta JIT/AOT](../benchmarks/jit-speed-follow-vs-aot.txt) da
recorrência, a mediana do processo JIT foi **25,12 ms**, incluindo
preparação e execução, contra **36,60 ms** para o binário AOT pronto.
Com oito execuções, foram **185,97 ms** no mesmo processo JIT e
**288,91 ms** em oito processos AOT. São 11 amostras em cada cenário;
esse resultado não se estende às outras cargas.

## Reproduzir

Salve a compilação anterior como um binário separado antes de compilar
a nova. Os dois binários para a etapa `--jit` precisam do recurso
`jit` ligado. Não se cronometra o tempo do Cargo para construir o Astra.

```sh
taskset -c 2 bash scripts/bench_astra_revisions.sh ASTRA_ANTES ASTRA_DEPOIS
taskset -c 2 bash scripts/bench_astra_rust_c.sh ASTRA_DEPOIS
taskset -c 2 bash scripts/bench_astra_rust_c.sh --compare-bounded ASTRA_DEPOIS
taskset -c 2 bash scripts/bench_astra_revisions.sh --jit JIT_ANTES JIT_DEPOIS
taskset -c 2 bash scripts/bench_astra_jit.sh JIT_DEPOIS
```

Dados brutos: [AOT antes/depois](../benchmarks/native-speed-follow-paired.txt),
[três compiladores](../benchmarks/native-speed-follow-checked.txt),
[C comum](../benchmarks/native-speed-follow-bounded.txt) e
[JIT antes/depois](../benchmarks/jit-speed-follow-paired.txt).
Não é uma comparação de todos os programas, plataformas ou compiladores de C.

Passaram 732 testes do workspace com JIT habilitado (um ignorado) e
Clippy estrito. O PE para Windows é gerado nos testes, mas não foi
executado ou medido nesta rodada.
