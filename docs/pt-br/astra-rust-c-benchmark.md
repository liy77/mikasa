# Mikasa (Astra nativo) × Rust × C

[English](../en/astra-rust-c-benchmark.md)

O tempo para criar um executável e o tempo que ele leva para rodar são
medidas diferentes. Aqui o Mikasa usa **AOT nativo**: o Astra escreve o
A [rodada de 17/12/2026](astra-benchmark-2026-12-17.md) inclui comparações
com o C comum, revisão anterior e JIT, além de uma carga de vetores.

ELF diretamente, sem VM, JIT, Cargo ou etapa de link externa.
O executável do compilador Astra é preparado antes do benchmark.

## Reproduzir

Linux x86-64, Bash, Rust e um compilador C23 com `<stdckdint.h>` (por
exemplo, GCC 14). Na raiz do repositório:

```sh
git submodule update --init lson-src
cargo build --locked --release -p astra-vm --bin astra
bash scripts/bench_astra_rust_c.sh --smoke target/release/astra
taskset -c 2 bash scripts/bench_astra_rust_c.sh target/release/astra | tee bench.log
```

Troque `2` por uma CPU disponível. O teste rápido apenas valida saídas e
erros. Para escolher compiladores, passe os caminhos de `rustc` e `cc`,
nessa ordem, após o binário do Astra. O script registra a afinidade da
CPU, o SHA-256 do Astra, versões, amostras brutas em nanossegundos,
medianas e p90 em microssegundos. Use `--case links` antes do caminho
do Astra para medir só a carga de coleção (ou passe outro nome de caso).
Não exige Python.

## Protocolo

- [Cinco programas escalares nos três idiomas](../../scripts/benchmarks/native/) fazem
  12 milhões de iterações cada: recorrência modular, soma/subtração com
  condição, desvio dependente dos dados, chamadas aninhadas e restos com
  sinal variável. Um programa adicional encadeia 512 funções e mede
  apenas a compilação, pois o otimizador pode calcular a resposta inteira
  antes da execução. Há também uma carga de coleção (`links`), descrita abaixo.
- Inteiros com sinal de 64 bits. Rust:
  `rustc --edition=2021 -C opt-level=3 -C overflow-checks=yes -C panic=abort`.
  C padrão: `cc -std=c23 -O3`, sem biblioteca externa. O C usa as macros
  `ckd_add`, `ckd_sub` e `ckd_mul` e verifica o divisor antes de usar
  `%`. Os contadores limitados a 12 milhões não podem transbordar.
  Nenhum compilador recebe restrições de inlining, nem otimizações
  especiais para o processador local.
- Antes de medir, os três executáveis devem rejeitar `MAX + 1`,
  `MIN - 1`, `MAX * 2`, `MIN % -1` e `123 % 0`. Erros precisam de
  diagnóstico aritmético e nenhuma saída numérica. Cada programa válido
  precisa imprimir exatamente o resultado conhecido. Aprovar esses
  testes não comprova equivalência de segurança de memória.
- Cada fase descarta três aquecimentos e mede 12 amostras. As seis
  permutações da ordem dos compiladores são usadas duas vezes. A mediana
  é a média das posições 6 e 7; p90 é a posição 11 (ordem crescente).
  O relógio monotônico mede processos completos. Compilar inclui ler o
  fonte e produzir um executável novo, inclusive o linker de Rust e C.
  Executar inclui iniciar o processo e imprimir uma linha. Cada artefato
  gerado é executado e conferido; a conferência não entra no tempo.
- Os arquivos e compiladores já estão em disco, com caches do sistema
  aquecidos. Não se mede compilação incremental, download, construção das
  ferramentas, nem o tempo de preparar ou executar um JIT. Os programas
  não comparam aplicações completas, rede, concorrência ou
  compatibilidade com bibliotecas.

## Resultados

Linux 6.18.64 x86-64, AMD EPYC 9V74, CPU lógica 8, Rust 1.100.1
(LLVM 23.1.5), GCC 14.2.0. Tempos em **milissegundos**: mediana (p90).
Os resultados de outro host podem variar. Menor é melhor.

### Compilação de um executável novo

| Programa | Mikasa | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recorrência | 1,665 (2,524) | 62,327 (85,789) | 35,736 (49,617) |
| Soma e subtração | 1,546 (1,611) | 61,225 (89,551) | 34,777 (36,392) |
| Desvio | 1,581 (1,728) | 53,445 (91,158) | 36,719 (37,929) |
| Chamadas aninhadas | 1,620 (1,715) | 53,625 (55,088) | 37,117 (37,615) |
| Restos com sinal | 1,612 (2,391) | 54,028 (59,480) | 37,930 (39,573) |
| 512 funções | 6,466 (9,374) | 91,027 (100,086) | 100,253 (106,500) |

### Execução dos binários prontos

| Programa | Mikasa | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recorrência | 44,883 (51,434) | 49,317 (58,597) | 48,532 (57,909) |
| Soma e subtração | 6,792 (6,818) | 10,728 (11,542) | 10,577 (10,792) |
| Desvio | 85,053 (87,337) | 87,661 (89,339) | 84,505 (88,300) |
| Chamadas aninhadas | 95,107 (95,953) | 105,741 (121,999) | 96,478 (97,613) |
| Restos com sinal | 52,958 (55,574) | 55,886 (63,642) | 61,763 (68,342) |

Nessa rodada o Astra apresentou a menor mediana de compilação nos seis
programas. Em execução foram cinco medianas menores que as de Rust e
quatro menores que as de C23. **O ganho mais claro foi em soma e
subtração:** 36,7% menos tempo que Rust e 35,8% menos que C23, sem
sobreposição dos intervalos observados. No desvio, C23 foi 0,55 ms mais
rápido que Mikasa, mas houve sobreposição. As faixas também se
sobrepuseram nas demais cargas, exceto em chamadas entre Mikasa e Rust.
Não é uma garantia para outros programas ou CPUs.

Na [medição anterior à promoção de locais para registradores](../benchmarks/native-fc35784.txt)
(`fc35784`), as medianas do Astra eram 51,641 ms (recorrência), 11,028 ms
(soma/subtração), 95,047 ms (desvio), 95,734 ms (chamadas) e 53,204 ms
(restos com sinal). Em relação a essa medição, o tempo caiu cerca de 13%,
38% e 11% nos primeiros três casos e variou menos de 1% nos dois últimos.
Em compilação, as medianas do Astra passaram de 1,52–1,61 ms para
1,55–1,67 ms nos programas menores e de 6,08 para 6,47 ms em 512 funções.
São comparações entre rodadas de um host compartilhado; não isole o custo
de uma única transformação a partir delas.

[Amostras da comparação com os três compiladores](../benchmarks/native-comparison.txt).
A versão do Astra medida inclui a otimização nativa `62f2cd4`, com o
recurso opcional de JIT desligado. O identificador SHA-256 completo do
compilador está no arquivo de amostras.

### Confirmação com o verificador de empréstimos atualizado

Na [segunda medição](../benchmarks/native-confirmation.txt), um build
independente com o verificador de empréstimos de `37a972e` e o JIT
desligado gerou os mesmos seis executáveis do teste anterior, byte por
byte. As seis comparações de compilação e as cinco de execução repetiram
a mesma ordem das medianas. O C continuou ligeiramente à frente no
desvio, com variação maior que a diferença entre as medianas. Houve
outra compilação em CPUs distintas do mesmo host durante esta confirmação.

| Programa | Mikasa | Rust | C23 |
| --- | ---: | ---: | ---: |
| Recorrência | 44,080 (45,227) | 48,710 (49,762) | 48,352 (49,289) |
| Soma e subtração | 7,630 (7,734) | 12,024 (12,206) | 11,679 (12,215) |
| Desvio | 85,993 (91,026) | 88,719 (91,231) | 84,886 (88,460) |
| Chamadas aninhadas | 95,786 (102,829) | 103,619 (105,214) | 96,521 (98,487) |
| Restos com sinal | 52,964 (54,021) | 54,830 (55,703) | 60,271 (61,708) |

A tabela mostra **execução**. Na compilação, os cinco programas pequenos
ficaram em 1,54–1,68 ms no Astra, 53,78–56,66 ms no Rust e 34,91–38,64 ms
no C23. Com 512 funções foram 6,62 ms, 103,42 ms e 108,69 ms,
respectivamente.

## Controle separado: C com operadores simples

```sh
taskset -c 2 bash scripts/bench_astra_rust_c.sh --c-control
```

Este controle alterna duas versões dos mesmos arquivos de C: a do teste
principal e outra que troca somente o cabeçalho de aritmética verificada
por operadores comuns. Mede apenas execução, com 3 aquecimentos e 12
amostras por versão. As duas precisam imprimir o mesmo resultado. É uma
rodada separada; compare as colunas entre si, não com outra rodada. Os
casos de erro não passam pelo cabeçalho de controle.

Os limites das entradas fixas impedem overflow em C, mesmo sem as
checagens. Todas as divisões usam divisores estritamente positivos. O
índice vai de 0 a 11.999.999; além disso:

- **Recorrência:** `0 ≤ x < 2.147.483.647` e o maior intermediário fica
  abaixo de 3,6 × 10¹⁵.
- **Soma e subtração:** `0 ≤ x ≤ 1.056.767` e o acumulador não ultrapassa
  12.000.000 vezes esse valor.
- **Desvio:** `0 ≤ x < 1.000.033`. Mesmo o maior produto somado ao índice
  fica abaixo de 84 milhões.
- **Chamadas:** `0 ≤ x < 1.000.003` a cada passo; multiplicar por 31 e
  somar o índice fica abaixo de 44 milhões.
- **Restos com sinal:** `|x| < 1.000.003`, diferença abaixo de 86 milhões
  em módulo e `|acumulador| ≤ 12.000.000 × 255`.

Os dez programas de C (cinco por versão) também foram compilados e
executados fora do cronômetro com `-std=c23 -O3 -pedantic-errors -Wall
-Wextra -Werror -fsanitize=undefined -fno-sanitize-recover=all`.

| Programa | C23 verificado | C23 com operadores simples |
| --- | ---: | ---: |
| Recorrência | 48,481 (49,385) | 48,292 (65,403) |
| Soma e subtração | 10,796 (10,987) | 10,279 (10,798) |
| Desvio | 84,160 (86,078) | 86,620 (87,378) |
| Chamadas aninhadas | 95,479 (99,474) | 95,202 (101,400) |
| Restos com sinal | 60,570 (61,438) | 51,733 (70,863) |

Na [rodada de controle](../benchmarks/native-c-control.txt), o custo de
verificar as operações variou de acordo com o programa. Em restos com
sinal, por exemplo, a versão sem checagens explícitas teve a menor
mediana. Resultados do C verificado não devem ser apresentados como se
valessem para qualquer compilação de C.

## Coleção: travessia de um vetor de índices

```sh
taskset -c 7 bash scripts/bench_astra_rust_c.sh --case links target/release/astra
```

As três versões começam com um vetor vazio, acrescentam 65.536 inteiros
de 64 bits e embaralham os índices pelo algoritmo de Sattolo, com a mesma
semente. Cada índice aponta para o seguinte em um único ciclo. A travessia
faz 4 milhões de leituras dependentes da leitura anterior em 512 KiB de
dados. Soma os índices visitados e o último índice: `131068846558`. A
soma inclui 61 voltas completas e 2.304 passos adicionais. O tempo de
execução inclui a criação, o embaralhamento, a travessia e a saída, não só
as leituras. Em C o vetor cresce por duplicação com `realloc`; os acessos
via índice calculado validam os limites. Rust e Mikasa usam seus vetores
nativos. A estratégia interna de alocação não precisa ser idêntica.

[Uma rodada do caso](../benchmarks/native-links-f0437d2.txt), Astra
`f0437d2`, Linux x86-64, CPU lógica 7, GCC 14.2.0 e Rust 1.100.1.
Milissegundos, mediana (p90), 12 amostras por célula:

| Fase | Mikasa | Rust | C23 verificado |
| --- | ---: | ---: | ---: |
| Compilar | 1,487 (1,659) | 65,751 (106,724) | 36,615 (40,828) |
| Executar | 15,399 (15,451) | 15,660 (15,897) | 15,458 (15,715) |

A diferença de execução entre Mikasa e C foi de apenas 0,059 ms (0,38%).
As faixas observadas se sobrepõem nos três idiomas; não há base nessa
rodada para dizer que Mikasa é mais rápido em coleções. Havia outros
trabalhos em CPUs distintas no mesmo host. As tabelas escalares anteriores
não incluem esta carga.
