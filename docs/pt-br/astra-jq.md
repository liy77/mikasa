# `mikasa jq`: fluxo JSON no binário Astra

[English](../en/astra-jq.md)

`mikasa jq` roda dentro do executável Astra já compilado. Não inicia o
programa `jq`, a VM, Cargo, rustc ou um shell para ler ou filtrar os dados.
Não é um programa Mikasa freestanding nem uma implementação completa de jq.

```sh
mikasa jq -r '.items[] | .["display name"]' response.json
mikasa jq -c '.[-1] | length' arrays.jsonl
mikasa jq -r 'select(.level == "warn") | .message' events.jsonl
mikasa jq -ce '.ok' checks.json
mikasa jq -c '.status' first.json - second.json
```

O filtro aceita identidade (`.`), campos (`.name`, `.["display name"]`),
índices inteiros incluindo negativos, iteração de arrays e objetos
(`.[]`), `length` para strings/arrays/objetos/null e pipelines (`|`).
`select(caminho == valor)` e `select(caminho != valor)` mantêm o
documento inteiro quando o teste passa. O caminho usa chaves/índices sem
expansão; o valor de comparação é string JSON, booleano ou null.
Campos e índices ausentes retornam null. Iteração de objetos é por chave
ordenada, não pela ordem de entrada. Não aceita expressões gerais, módulos,
variáveis, `--slurp`, nem as opções do jq completo.

Entrada: zero ou mais valores JSON por arquivo, inclusive JSON em várias
linhas. Sem arquivo, ou com `-`, consome stdin. Cada documento é processado
separadamente; não há uma lista com todos os documentos ou resultados em
memória. O limite padrão é de 16 MiB de entrada por valor, incluindo espaço
em branco inicial, configurável por `--max-value-bytes` até 64 MiB. O parser
também limita a profundidade de aninhamento; a representação em memória de
um valor pode ocupar mais bytes que seu JSON. O limite não é uma garantia de
memória total do processo. Um erro pode ocorrer depois de resultados
anteriores já terem sido emitidos.

Saída: JSON indentado por padrão; `-c` escreve um resultado compacto por
linha, `-r` escreve strings sem aspas JSON e `--unbuffered` faz flush após
cada resultado para pipelines longos. `-n` usa um único null como entrada.
O retorno padrão é 0 em caso de sucesso. Com `-e`, o último resultado false
ou null retorna 1, e nenhum resultado retorna 4. Erros: 2 para uso ou I/O,
3 para filtro inválido, 4 para JSON inválido/limite excedido e 5 para tipo
incompatível com o filtro.
