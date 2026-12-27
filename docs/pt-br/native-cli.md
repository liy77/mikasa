# CLI nativa e ferramentas integradas

[English](../en/native-cli.md)

Mikasa é o comando principal para programas e ferramentas. AOT nativo é o padrão para fontes comuns no Windows/Linux x86-64. O compilador emite código de máquina real; não tenta silenciosamente outra VM ou Cargo quando a fonte não é suportada. Comandos especializados do Astra continuam como opções de compatibilidade.

## Um comando por objetivo

| Objetivo | Comando |
| --- | --- |
| Checar sintaxe e imports | `mikasa check main.mika` |
| Checar alvo nativo | `mikasa check --backend native main.mika` |
| Compilar e executar nativo | `mikasa run main.mika` |
| Executar nativo com serviços gerenciados | `mikasa run --services main.mika` |
| Gerar executável independente | `mikasa build main.mika -o app` |
| Compilar PE Windows | `mikasa build main.mika --target windows-x86_64 -o app.exe` |
| Interpretar na VM | `mikasa run --backend vm main.mika` |
| Gerar artefato VM | `mikasa build --backend vm main.mika -o app.ast` |
| Rodar via Rust/Cargo | `mikasa run --backend rust main.mika` |
| Gerar projeto Rust | `mikasa build --backend rust main.mika` |
| Rodar JIT (feature habilitada) | `mikasa run --backend jit main.mika` |

O modo de serviços executa código de máquina PE/ELF real com um host explícito para E/S gerenciada. Não é um binário independente nem sandbox. Para outras arquiteturas de host, selecione um backend de execução suportado. Consulte `--help` e a [referência da CLI](cli-reference.md).

## Trabalhe com dados pelo terminal

As ferramentas rodam dentro do executável Mikasa compilado, sem depender dos executáveis externos jq, awk, grep ou FD, interpretador ou Cargo. Implementam subconjuntos documentados, não são substituições completas dos utilitários GNU.

```sh
mikasa jq -r '.items[] | .name' response.json
mikasa jq -r 'select(.level == "warn") | .message' events.jsonl
mikasa grep -F 'WARN' application.log
mikasa awk -F ',' '{print $2}' users.csv
mikasa fd -i --max-depth 2 log ./data
mikasa du ./data
```

Combine etapas com pipes normais do shell.

```sh
mikasa jq -r '.message' events.jsonl | mikasa grep -F 'timeout'
```

- JSON: entrada em fluxo, identidade, campos, índices, expansão, length, filtros de igualdade/desigualdade e pipelines. `-c` compacto; `-r` strings cruas. Programas jq completos e módulos não são suportados.
- Busca: filtro de texto literal por padrão; use -E para regex. O alias `mikasa rg` executa a mesma ferramenta, não toda a sintaxe regex e travessia do ripgrep.
- AWK: projeção de colunas, não linguagem de programação AWK completa; aspas CSV não são interpretadas.
- FD: busca literal de nomes de arquivo, opções de tipo/profundidade/ocultos.
- DU: bytes lógicos de arquivos regulares por raiz; consulte a ajuda para blocos alocados e hard links.

Use stdin omitindo o caminho de entrada ou usando `-` onde suportado. Confira o código de saída antes de consumir resultados de uma automação.

## Desempenho

[Painel de benchmarks](https://liy77.github.io/mikasa/docs/pt-br/benchmarks/#cli-tools): medições reais do processo inteiro, com saída equivalente verificada, incluindo jq, ripgrep e ferramentas Blood quando disponíveis. Os dados valem para as entradas, revisão, configuração release e máquina utilizados; não implicam que todas as bibliotecas Mikasa sempre superam Rust ou qualquer concorrente.

## Para agentes

Prefira caminhos explícitos e `--format json` / `--format compact` em inspect e verify. Teste a saída no backend selecionado e não desative proteções ou troque o backend para esconder recursos ainda não suportados. Veja o [fluxo para agentes](agent-workflow.md).

## Edição de linhas com sed

Use `mikasa sed 's/antigo/novo/g' arquivo.txt` ou envie texto por pipe para `mikasa sed -n '/WARN/p'`. A expressão `/padrão/d` exclui as linhas correspondentes da saída. Com `-i` o resultado é gravado nos próprios arquivos, como em `mikasa sed -i 's/antigo/novo/' arquivo.txt`. A substituição aceita outro delimitador, `i` para ignorar maiúsculas, `g` para todas as ocorrências, `&` para o trecho completo e `\1` a `\9` para os grupos. Os padrões usam a sintaxe regex do Rust. O comando aceita uma expressão, preserva as terminações de linha e escreve na saída padrão. A edição direta de arquivos e a execução de comandos externos ficam fora desse subconjunto.

Para usar os comandos separadamente, compile com `cargo build --release --locked -p mikasa-tools`. Execute `mikasa-tools grep`, `mikasa-tools awk` ou `mikasa-tools sed` com os argumentos desejados. Copie o executável com o nome do comando em uma pasta do PATH, por exemplo `sed.exe` no Windows.
