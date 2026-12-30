# Reproduzir os benchmarks da CLI nativa

[English](../en/native-cli-benchmarks.md)

O [resultado completo em JSON](../benchmarks/cli-tools.json) contém as amostras, hashes dos binários e da saída verificada. Os [gráficos públicos](https://liy77.github.io/mikasa/docs/pt-br/benchmarks/#cli-tools) usam esses dados, sem declarar que uma ferramenta sempre vence qualquer outra.

Compile Mikasa em release no host de medição e forneça os binários reais de jq, ripgrep, GNU awk e utilitários Blood bjq/bgrep/bawk. Use o mesmo filesystem local para executáveis e dados, sem builds concorrentes. O harness mede o processo inteiro com a saída encaminhada para o dispositivo nulo, compara SHA-256 e tamanho da saída antes e depois das amostras, intercala a ordem e usa p95 nearest-rank. Não compara toda a sintaxe de cada ferramenta.

Quando o grep nativo literal entra no pipeline paralelo, inicia arquivos grandes elegíveis (a partir de 16 MiB, com três ou mais vagas de workers disponíveis) com dois workers reutilizáveis. Blocos com pouca saída passam a 512 KiB; ao observar um bloco que emite pelo menos metade dos bytes de entrada, o pipeline aumenta até o limite do host (quatro), preservando a ordem. Os blocos comuns são de 256 KiB abaixo de 64 MiB e 512 KiB acima. A versão híbrida começa lendo blocos sequenciais reutilizáveis de até 128 KiB (mínimo 4 KiB). Em arquivos a partir de 8 MiB, um bloco cuja saída ocupa pelo menos um oitavo da entrada ativa o pipeline; quatro blocos consecutivos com saída inferior a um trinta e dois avos esvaziam a fila em ordem e retomam a leitura sequencial. Há no máximo duas sessões paralelas por arquivo, sem reler dados, e arquivos pequenos ou esparsos evitam criar threads. Invocações literais inequívocas com um único caminho ou stdin também podem dispensar a construção da árvore de comandos; demais formas preservam o parser canônico. Registre essa política com `--mikasa-grep-available-parallelism N --mikasa-grep-adaptive --mikasa-grep-hybrid` (apenas metadados). Para comparar uma revisão anterior em condições idênticas, acrescente `--baseline-mikasa /caminho/anterior --baseline-revision COMMIT`: a execução anterior usa a mesma entrada e as mesmas rodadas aleatórias, com resultado separado.

As versões e hashes dos arquivos oficiais de distribuição estão no [relatório de procedência](../native-cli-benchmarks.md). Os binários Blood são os distribuídos pela AnomalyCo, não reimplementações. Uma vitória ou derrota só vale para a operação, entrada, máquina e configuração medidas.

```sh
cargo build --locked --release --bin mikasa
python3 scripts/bench_native_cli.py \
    --mikasa target/release/mikasa \
    --revision "$(git rev-parse HEAD)" \
    --jq /path/to/jq --bjq /path/to/bjq \
    --ripgrep /path/to/rg --bgrep /path/to/bgrep \
    --gawk /usr/bin/gawk --bawk /path/to/bawk \
    --workspace /path/to/local/benchmark-workspace \
    --rows 400000 --samples 20 --warmup 3 \
    --output docs/benchmarks/cli-tools.json
```

A versão híbrida é medida no [resultado pareado atual](../benchmarks/cli-tools.json), na [confirmação independente](../benchmarks/grep-confirmation.json) e em [13 cargas adicionais](../benchmarks/grep-variants.json): arquivos pequenos mistos, esparsos, densos ou sem correspondências, arquivos grandes, transições de densidade, registros de tamanho variável e entrada padrão redirecionada. Todos os executáveis precisam produzir os mesmos bytes e status de saída; sem correspondências, o status é 1. A [procedência dos builds](../benchmarks/grep-hybrid-build.json) identifica os binários exatos; a [tabela de grep](https://liy77.github.io/mikasa/docs/pt-br/lib-grep/#grep-verification) exibe cada vitória e perda.

Historicamente, no [teste pareado do grep adaptativo](../benchmarks/cli-tools-0c9fb6b.json) de 28,8 MB, a mediana caiu de 9,681 para 8,825 ms (Blood bgrep: 8,938 ms). A [confirmação independente de 40 amostras](../benchmarks/grep-adaptive-confirmation.json) deu 9,988 ms contra 10,901 ms da versão anterior e 9,776 ms do Blood; a pequena diferença entre concorrentes oscilou entre as rodadas. Os [testes adicionais históricos](../benchmarks/grep-adaptive-variants.json) e a [procedência histórica](../benchmarks/grep-adaptive-build.json) preservam os resultados.

## mikasa-tools independente

O [recibo do executável independente](../benchmarks/cli-tools-standalone-2026-12-30.json) mede `mikasa-tools` nas mesmas rodadas aleatórias que o `mikasa` completo e os concorrentes. Ryzen 7 5700G no WSL2, 400.000 linhas, 30 amostras após 3 aquecimentos, sem compilações simultâneas. `mikasa` foi compilado com `--release` e sem símbolos; `mikasa-tools` também usou `codegen-units=1`, como no workflow de release. Esta rodada é separada do recibo acima.

| Carga | Ferramenta | Mediana (ms) | p95 (ms) | Bytes |
|---|---|---:|---:|---:|
| Projeção de campo JSONL | mikasa-tools | 72,14 | 78,96 | 4.679.568 |
| Projeção de campo JSONL | Mikasa | 72,65 | 79,80 | 66.911.536 |
| Projeção de campo JSONL | Blood bjq | 133,92 | 157,98 | 3.533.512 |
| Projeção de campo JSONL | jq | 770,16 | 813,02 | 2.267.912 |
| Filtro e projeção JSONL | mikasa-tools | 47,96 | 53,06 | 4.679.568 |
| Filtro e projeção JSONL | Mikasa | 48,58 | 55,39 | 66.911.536 |
| Filtro e projeção JSONL | Blood bjq | 96,55 | 98,34 | 3.533.512 |
| Filtro e projeção JSONL | jq | 805,30 | 814,55 | 2.267.912 |
| Busca literal em um arquivo de log | mikasa-tools | 10,80 | 11,71 | 4.679.568 |
| Busca literal em um arquivo de log | Mikasa | 12,40 | 13,10 | 66.911.536 |
| Busca literal em um arquivo de log | Blood bgrep | 12,59 | 13,05 | 4.451.248 |
| Busca literal em um arquivo de log | ripgrep | 17,54 | 17,81 | 5.445.512 |
| Busca literal em um arquivo de log | GNU grep | 24,24 | 25,21 | 191.056 |
| Extração de campo por delimitador | mikasa-tools | 6,67 | 7,17 | 4.679.568 |
| Extração de campo por delimitador | Mikasa | 8,49 | 9,01 | 66.911.536 |
| Extração de campo por delimitador | Blood bawk | 13,39 | 13,80 | 1.489.752 |
| Extração de campo por delimitador | GNU awk | 62,22 | 63,07 | 901.712 |

Nesta rodada todas as ferramentas gravam a saída em um arquivo comum, e o script confere a quantidade de bytes de cada execução medida. O GNU grep para na primeira ocorrência quando a saída é `/dev/null`, por isso `--grep` seleciona `--sink file`. A [primeira tentativa](../benchmarks/cli-tools-standalone-devnull-2026-12-30.json) usou `/dev/null` e fica só como referência. GNU grep e GNU awk usam bibliotecas compartilhadas, que ficam fora do tamanho. Acrescente `--mikasa-tools CAMINHO`, `--grep CAMINHO` e `--build-flags FERRAMENTA=OPÇÕES` ao comando de `bench_native_cli.py` para repetir.

## Histórico: grep no SDK e executável convencional (WSL2)

Na máquina WSL2 Ryzen 7 5700G registrada, o SDK completo da revisão `6c1281f`
ficou à frente de Blood e ripgrep na mediana das 13 cargas, tanto na
[primeira rodada de 40 amostras](../benchmarks/grep-sdk-6c-main.json) quanto
na [repetição separada](../benchmarks/grep-sdk-6c-repeat.json). O p95 venceu
Blood em 11/13 e 13/13 casos, respectivamente. O compilador convencional da
mesma revisão venceu Blood em 4/13 medianas na sua [rodada de 40 amostras](../benchmarks/grep-standalone-6c.json).
Os tempos incluem inicialização. São perfis diferentes e resultados destas
cargas e desta máquina, sem garantia de liderança universal.

```sh
cd scripts
python3 -B -m unittest test_bench_native_cli -v
```

## Frontend grep compacto atual (Linux tmpfs)

O perfil selecionado para Linux x86-64 com **runtime C vinculado
estaticamente (CRT estática)** executa o grep real do Mikasa sem iniciar o
compilador associado. O executável medido tem **3,96 MiB** (4.148.432 bytes),
menor que Blood bgrep (**4,25 MiB**) e ripgrep (**5,19 MiB**). O núcleo do
compilador tem 47.975.376 bytes e não foi cronometrado. O tamanho não
representa a instalação do SDK inteiro nem um programa independente gerado
pelo AOT do Mikasa.

Duas rodadas de 30 amostras intercaladas em uma área de testes Linux tmpfs
conferiram a saída e o status exatos das 13 cargas. O Mikasa teve a menor
mediana em **13/13 nas duas rodadas**, contra Blood e ripgrep. São resultados
dessas cargas e configurações, não de todo uso possível do grep ou de todos
os valores p95.

O arquivo grande sem correspondências era o gargalo restante. Nas novas
rodadas em tmpfs, levou 6,162 e 6,214 ms contra 6,471 e 7,148 ms do frontend
de referência medido nas mesmas condições, 8,178 e 8,310 ms do Blood e
15,362 e 14,824 ms do ripgrep. Os ganhos pareados medianos sobre a referência
foram 0,633 e 0,648 ms (21 de 30 rodadas pareadas mais rápidas em cada).
O experimento focado de 30 amostras mediu 6,180 contra 7,606 ms, ganho
pareado de 1,362 ms (23/30). Experimentos rejeitados continuam registrados.
A variação de agendamento na nuvem e do filesystem limita generalizações.

No Unix, arquivos regulares médios ou grandes com densidade moderada de
saída observada podem usar leituras posicionais de intervalos de registros
disjuntos com até oito workers. Cada worker acumula até 8 MiB de saída;
registros longos, metadados alterados, erros de leitura ou alocação e limites
fazem o algoritmo recuar para a leitura em fluxo antes de publicar a saída
acumulada. Ordem, CRLF, bytes arbitrários e registros finais sem quebra de
linha são preservados. Arquivos pequenos evitam consultar a capacidade de
threads; a busca esparsa em arquivos grandes começa mais cedo, usa blocos
reutilizáveis de 256 KiB e a thread principal processa a primeira faixa com
até sete outros workers, preservando a ordem. São estratégias gerais de leitura, não condições baseadas nos
nomes dos testes. A CRT estática reduz o custo de inicialização, com um
executável maior que o frontend dinâmico.

[Primeira rodada](../benchmarks/grep-compact-local-scout-first-2026-12-25.json) ·
[Repetição](../benchmarks/grep-compact-local-scout-repeat-2026-12-25.json) ·
[Build, hashes e todos os experimentos](../benchmarks/grep-compact-optimization-round3-provenance-2026-12-25.json).

### Não confia? Teste você mesmo

Em um host Linux x86-64 com toolchain C GNU e as dependências Rust e
submódulos fixados, compile o frontend no perfil indicado. O alvo explícito
mantém dinâmicas as macros procedurais do host:

```sh
CARGO_PROFILE_COMPACT_SDK_LTO=thin RUSTFLAGS="-C target-feature=+crt-static" \
  cargo build --locked --profile compact-sdk -p mikasa-frontend \
    --target x86_64-unknown-linux-gnu
```

Use o frontend compilado como `mikasa` e coloque um núcleo de compilador
compatível ao lado, com o nome `mikasa-core` do SDK, para a consulta de
versão do harness. O grep cronometrado não inicia esse núcleo. Mantenha
separado o frontend de referência indicado como baseline e use os binários
exatos dos concorrentes. Execute o
[harness completo de variações](https://github.com/liy77/mikasa/blob/main/scripts/bench_native_grep_variants.py)
com `--samples 30 --warmup 3` e um novo arquivo de saída. Veja
[todos os scripts de benchmark](https://github.com/liy77/mikasa/tree/main/scripts/benchmarks).
Uma nova máquina produz novas medições, não substituições dos dados brutos.

### CRT estática: somente referência histórica

O frontend com CRT estática anterior mediu 4.148.240 bytes, venceu 11/13 e
12/13 medianas e perdeu por 0,006 ms no arquivo grande sem correspondências
na repetição. Os dados continuam disponíveis:
[primeira rodada](../benchmarks/grep-compact-static-scout-first-2026-12-25.json),
[repetição](../benchmarks/grep-compact-static-scout-repeat-2026-12-25.json) e
[procedência](../benchmarks/grep-compact-optimization-round2-provenance-2026-12-25.json).
São referência histórica, não o perfil selecionado atual.

### Frontends dinâmicos: somente referência histórica

O frontend dinâmico otimizado anteriormente mediu 3,05 MiB (3.202.024 bytes)
em overlayfs e venceu 6/13 e 8/13 medianas nas duas rodadas. Seus dados permanecem:
[primeira rodada](../benchmarks/grep-compact-coalesced-first-2026-12-25.json),
[repetição](../benchmarks/grep-compact-coalesced-repeat-2026-12-25.json) e
[procedência](../benchmarks/grep-compact-provenance-2026-12-25.json).
A experiência adaptativa dinâmica mais recente em tmpfs mediu 3,07 MiB e venceu
11/13 contra os dois concorrentes e 13/13 contra Blood sozinho em uma rodada
de 20 amostras ([dados](../benchmarks/grep-compact-adaptive-dynamic-2026-12-25.json)).
São perfis distintos da CRT estática; não compare diretamente os tempos
de tmpfs aos resultados históricos de overlayfs ou WSL2.

## Tamanhos verificados dos executáveis

Os comprovantes CLI originais não registravam todos os tamanhos. A [evidência de tamanhos verificados](../benchmarks/executable-sizes-verified.json) recupera os binários exatos dos concorrentes das suas distribuições Linux oficiais e associa os tamanhos ao histórico **somente pelo SHA-256 idêntico** (os tempos permanecem inalterados). São bytes do executável descompactado, não do arquivo de download, pacote instalado ou compilador.

| Executável | Bytes | Tamanho |
| --- | ---: | ---: |
| Blood bgrep 0.1.9 | 4.451.248 | 4,25 MiB |
| ripgrep 15.1.0 | 5.445.512 | 5,19 MiB |
| Blood bjq 0.1.2 | 3.533.512 | 3,37 MiB |
| jq 1.8.2 | 2.267.912 | 2,16 MiB |
| Blood bawk 0.1.3 | 1.489.752 | 1,42 MiB |
| GNU awk 5.3.2-1ubuntu1 | 897.616 | 876,58 KiB |

O frontend CLI compacto e o compilador Mikasa completo são artefatos diferentes. Compare **o executável realmente cronometrado em cada linha**; um frontend menor não significa que o compilador completo ou todo o SDK possua esse tamanho.

## Executável convencional e SDK completo: teste pareado

A revisão 73a72e6 foi compilada no perfil release convencional e empacotada
como SDK completo, com o núcleo idêntico ao binário convencional. No WSL2,
40 amostras por cenário intercalaram os executáveis e os mesmos competidores,
conferindo saída e status antes e depois. Houve compilação externa no Windows
durante a rodada; não é uma medição isolada.

O executável convencional venceu Blood e ripgrep em 4/13 medianas; o SDK
integral venceu ambos em 12/13. Em 82,8 MB sem correspondências, as medianas
foram 11,38 ms (convencional), 10,09 ms (SDK) e 9,15 ms (Blood). Arquivo
vazio: 4,72 ms, 2,71 ms e 3,02 ms respectivamente. O teste vazio inclui
inicialização, abertura, fechamento e saída, não só o tempo de busca.
Os resultados compactos estáticos medidos em outro ambiente não representam
o compilador completo.

- [Recibo completo pareado](../benchmarks/grep-paired-73a72e6-first.json)
- [Proveniência e hashes](../benchmarks/grep-paired-73a72e6-provenance.json)
- [Diagnóstico anterior de inicialização, A/B e RELR (experimentos)](../benchmarks/grep-paired-49662dc-provenance.json)

### Experimento static-PIE: executável completo sem SDK

A mesma revisão foi vinculada com CRT estática (PIE preservado). Comparando
os executáveis convencionais na mesma rodada, melhorou as medianas em
13/13 cargas, mas venceu Blood e ripgrep em 6/13. Em um diagnóstico separado
de 100 amostras do arquivo vazio, reduziu a mediana de 2,632 para 2,046 ms
(22,3% menos tempo; Blood: 1,670 ms). Emissão e execução ELF/PE, FFI C
e TCP localhost foram verificados. Não é o padrão: compatibilidade geral
com NSS e bibliotecas dinâmicas não foi estabelecida.

Para reproduzir o perfil experimental em Linux GNU, na revisão medida:

```sh
cargo rustc --locked --release --target x86_64-unknown-linux-gnu -p mikasa --bin mikasa -- -C target-feature=+crt-static
```

- [Recibo formal (compilação concorrente)](../benchmarks/grep-paired-73a72e6-static-contended.json)
- [Diagnóstico de inicialização](../benchmarks/grep-startup-73a72e6-static-diagnostic.json)
