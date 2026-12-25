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

## Grep atual no SDK e no executável convencional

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
