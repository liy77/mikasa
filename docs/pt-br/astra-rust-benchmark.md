# Benchmark: Astra nativo e Rust

[English](../en/astra-rust-benchmark.md)

Veja também o [comparativo com C23 e Rust](astra-rust-c-benchmark.md),
com os mesmos quatro programas e um caso adicional com valores negativos.

No Linux x86-64, com Bash 5, Rust e linker do sistema disponíveis:

```sh
git submodule update --init lson-src
cargo build --locked --release -p astra-vm --bin astra
taskset -c 2 bash scripts/bench_astra_rust.sh target/release/astra | tee astra-rust.log
```

Troque `2` por uma CPU disponível no ambiente. O script cria os pares de
fontes em um diretório temporário, alterna qual linguagem roda primeiro,
descarta três rodadas de aquecimento e relata mediana, p90, mínimo e máximo de
11 amostras por etapa. Não aciona Cargo no tempo medido.

- **Compilação:** processo e geração de um executável novo por amostra. O
  comando de Rust inclui o linker; Astra emite ELF diretamente.
- **Execução:** executáveis prontos, um processo e uma impressão por amostra.
  Cada par executa o mesmo algoritmo com aritmética verificada de 64 bits.
  Rust usa `-C opt-level=3 -C overflow-checks=yes -C panic=abort`, com inlining
  e demais otimizações habilitadas, sem `target-cpu=native`. O script compara o resultado de cada
  execução e verifica, fora do cronômetro, que ambos falham em `i64::MAX + 1`.
- **Escala de compilação:** 512 funções distintas, todas chamadas por
  `main`. O resultado é conferido, mas a execução não é cronometrada:
  um compilador pode eliminar o trabalho em tempo de compilação.

## Baseline: commit `64074bb`

Linux 6.18.64, AMD EPYC 9V74, CPU lógica 8, Rust 1.100.1 / LLVM 23.1.5.
Tempo em milissegundos, mediana (p90). Cada carga de execução tem 12 milhões
de iterações.

| Carga | Compila Astra | Compila Rust | Executa Astra | Executa Rust |
|---|---:|---:|---:|---:|
| Recorrência com resto | 1,770 (1,998) | 63,420 (87,450) | 61,831 (85,975) | 59,417 (76,897) |
| Soma, subtração e condição, sem resto | 1,903 (2,310) | 63,184 (92,924) | 13,724 (13,748) | 11,073 (11,170) |
| Condição dependente dos dados | 1,776 (2,140) | 62,576 (78,654) | 107,079 (110,881) | 85,772 (88,182) |
| Chamadas aninhadas | 1,827 (2,056) | 58,435 (68,692) | 93,759 (94,584) | 101,475 (102,681) |
| 512 funções, só compilação | 6,232 (8,084) | 88,536 (137,432) | — | — |

Astra compilou em menos tempo nas cinco cargas. Rust executou com menor
mediana em três das quatro cargas, e Astra nas chamadas aninhadas. Para a
recorrência, as faixas de medição se sobrepõem. Este teste não mede builds
incrementais, aplicações reais, bibliotecas, outros alvos ou a VM. Os
resultados não estabelecem que um compilador ou linguagem seja universalmente
mais rápido.

## Backend otimizado: commit `c8b1208`

Mesmo protocolo e host, com compilador Astra reconstruído em um diretório de
build isolado. Todos os quatro checksums, o resultado do caso de escala e a
falha de overflow coincidiram.

| Carga | Compila Astra | Compila Rust | Executa Astra | Executa Rust |
|---|---:|---:|---:|---:|
| Recorrência com resto | 1,601 (3,507) | 56,680 (311,331) | 53,480 (54,715) | 51,885 (53,188) |
| Soma, subtração e condição, sem resto | 1,582 (1,704) | 55,549 (59,066) | 11,197 (11,558) | 11,365 (11,554) |
| Condição dependente dos dados | 1,847 (3,710) | 64,149 (100,205) | 94,139 (101,596) | 88,816 (104,340) |
| Chamadas aninhadas | 1,608 (1,713) | 59,094 (59,890) | 98,804 (101,687) | 108,626 (131,337) |
| 512 funções, só compilação | 6,192 (9,023) | 97,227 (102,545) | — | — |

Nesta rodada, a mediana de compilação do Astra ficou entre 1,58 e 1,85 ms
para os quatro programas pequenos, contra 55,55 a 64,15 ms para Rust; no
caso de 512 funções, 6,19 contra 97,23 ms. São medições de executáveis novos,
não comparações de builds incrementais. Os p90 mostram a dispersão do host
compartilhado.

Comparado ao Astra de base, o novo backend baixou a mediana de execução em
13,5% na recorrência, 18,4% em soma/subtração e 12,1% na condição. O caso de
chamadas aninhadas subiu 5,4% frente ao Astra de base, embora tenha ficado
9,0% abaixo da mediana do Rust na rodada final. As faixas Astra/Rust se
sobrepuseram nos quatro casos. Estes benchmarks pequenos não sustentam
uma alegação geral de liderança em execução.
