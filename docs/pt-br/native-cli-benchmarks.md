# Reproduzir os benchmarks da CLI nativa

[English](../en/native-cli-benchmarks.md)

O [resultado completo em JSON](../benchmarks/cli-tools.json) contém as amostras, hashes dos binários e da saída verificada. Os [gráficos públicos](https://liy77.github.io/mikasa/docs/pt-br/benchmarks/#cli-tools) usam esses dados, sem declarar que uma ferramenta sempre vence qualquer outra.

Compile Mikasa em release no host de medição e forneça os binários reais de jq, ripgrep, GNU awk e utilitários Blood bjq/bgrep/bawk. Use o mesmo filesystem local para executáveis e dados, sem builds concorrentes. O harness mede o processo inteiro com a saída encaminhada para o dispositivo nulo, compara SHA-256 e tamanho da saída antes e depois das amostras, intercala a ordem e usa p95 nearest-rank. Não compara toda a sintaxe de cada ferramenta.

O grep nativo literal inicia arquivos grandes elegíveis (a partir de 16 MiB, com três ou mais vagas de workers disponíveis) com dois workers reutilizáveis. Blocos com pouca saída passam a 512 KiB; ao observar um bloco que emite pelo menos metade dos bytes de entrada, o pipeline aumenta até o limite do host (quatro), preservando a ordem. Os blocos comuns são de 256 KiB abaixo de 64 MiB e 512 KiB acima. Registre essa política com `--mikasa-grep-available-parallelism N --mikasa-grep-adaptive` (apenas metadados). Para comparar uma revisão anterior em condições idênticas, acrescente `--baseline-mikasa /caminho/anterior --baseline-revision COMMIT`: a execução anterior usa a mesma entrada e as mesmas rodadas aleatórias, com resultado separado.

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

```sh
cd scripts
python3 -B -m unittest test_bench_native_cli -v
```
