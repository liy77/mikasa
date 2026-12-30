# Bibliotecas de utilitários do Astra

[English](../en/astra-utilities.md)

## Comandos do executável

Além das bibliotecas abaixo, `mikasa jq`, `mikasa fd` e `mikasa du` são
comandos compilados no executável do Mikasa. Não executam a VM, um shell
ou as ferramentas externas de mesmo nome. Para o subconjunto de filtros,
limites e códigos de retorno, veja [`mikasa jq`](astra-jq.md).

```sh
mikasa jq -r '.items[] | .name' events.json
mikasa fd -i --max-depth 2 log ./dados
mikasa fd --type dir --hidden cache .
mikasa du ./dados
```

- **`fd`** procura uma substring literal no nome. Selecione arquivos,
  diretórios ou ambos com `--type`. Use `--hidden` para incluir entradas
  iniciadas por ponto e `-0` para separar caminhos com NUL. No Unix, os
  bytes originais do nome são preservados. A ordem é a do sistema de arquivos.
- **`du`** imprime os bytes lógicos de arquivos regulares por raiz (não soma
  o tamanho do diretório em si). No Unix, reduz duplicatas de *hard links*
  dentro de cada raiz por padrão; `--count-links` conta cada caminho,
  e `--allocated` mede os blocos de arquivos regulares. No Windows os
  caminhos são contados separadamente. `-0` separa os registros com NUL.

Ambos caminham árvore por árvore, sem carregar toda a lista de caminhos.
Não seguem links simbólicos encontrados na caminhada e relatam falhas
de leitura. Não isolam a operação de alterações concorrentes na árvore.

## grep independente, escrito em Mikasa

Em Linux x86-64, o Mikasa compila [`grep.mika`](../../examples/native/grep.mika)
para um ELF independente. O executável usa operações nativas de leitura e
escrita com limites, sem VM, Cargo, rustc ou subprocessos:

```sh
astra native examples/native/grep.mika -o /tmp/mikasa-grep
/tmp/mikasa-grep -Fi 'alerta' arquivo.log
cat arquivo.log | /tmp/mikasa-grep 'ALERTA'
```

É uma busca literal em bytes, não um motor de regex. Suporta arquivo único
ou stdin, `-i` para ignorar caixa ASCII e `-v` para inverter a seleção.
Preserva os bytes das linhas selecionadas, inclusive a ausência de quebra
de linha final. Os limites são 4 KiB por padrão de busca e 948 KiB por linha,
incluindo a quebra de linha. Os códigos 0, 1 e 2 significam correspondência,
ausência de correspondência e erro, respectivamente.
O [teste de pipeline](../../scripts/check-astra-data-pipeline.sh) passa JSONL
por `mikasa jq` e por esse `grep`, e confere cada linha de saída.
Na validação Linux x86-64, o teste leu 240.000 registros (33.008.895 bytes)
e conferiu 60.000 linhas selecionadas, tanto por arquivo quanto por stdin.

## CSV independente, escrito em Mikasa

Em Linux x86-64, `astra native examples/native/csv_filter.mika -o mika-csv`
compila a CLI que valida e normaliza arquivos ou stdin. O módulo
[`csv`](astra-csv.md) também pode ser importado diretamente por um programa
nativo, sem VM ou comando externo.

## Módulos embutidos na VM

Estes módulos em Mikasa são incorporados ao Astra. Não abrem shell nem
invocam os programas de mesmo nome. Use importações nomeadas ou `import *`.
Um módulo local homônimo tem precedência. O carregador inclui o código na
árvore do programa e no artefato portátil. São APIs em memória, não
implementações completas das CLIs Unix. O AOT nativo compila as mesmas
funções; veja os limites na [cobertura do AOT](aot-stdlib-coverage.md).

```sh
astra run examples/mikasa/astra-utilities.mika
astra build examples/mikasa/astra-utilities.mika -o demo.ast
astra run demo.ast
```

- **grep**: `grep(texto, padrão)` retorna as linhas que contêm o texto
  literal (não regex). `grep_select(texto, padrão, ignorar_caixa, inverter)`
  compara em minúsculas Unicode quando solicitado. Mantém a grafia original.
- **awk**: `awk(texto, coluna, separador)` retorna uma coluna por linha;
  `awk_field(linha, coluna, separador)` retorna um campo. A coluna 0 devolve
  a linha, 1 é o primeiro campo e campos ausentes viram uma string vazia.
  Um espaço agrupa espaços e tabulações; outros separadores são literais.
  Coluna negativa e separador vazio são erros. Não interpreta scripts ou CSV.
- **fd**: `fd(raiz, padrão)` procura por substring literal no nome de arquivos
  regulares e devolve caminhos ordenados. O padrão vazio seleciona todos.
  Por padrão ignora entradas iniciadas por ponto; `fd_all` inclui essas entradas.
- **du**: `du(raiz)` soma bytes lógicos, não blocos alocados. Inclui entradas
  iniciadas por ponto e conta cada caminho de um *hard link* separadamente.
  Tanto `fd` quanto `du` aceitam um arquivo ou diretório. A caminhada é
  iterativa, ignora links simbólicos e arquivos especiais e relata erros de
  leitura, inclusive caminhos não representáveis em UTF-8. Não é um mecanismo
  de isolamento contra alterações concorrentes na árvore.
- **jq**: `jq(documento, seletor)` retorna um vetor de fragmentos JSON compactos;
  `jq_raw` retira as aspas e decodifica escapes dos resultados do tipo string.
  Suporta identidade (`.`), campos com letras ASCII, dígitos e sublinhado,
  índices não negativos (`.[0]`) e expansão de objetos ou arrays (`.items[].id`).
  Campo ou índice ausente produz `null`. JSON, seletor ou tipo incompatível
  gera erro. A ponte usa o mesmo leitor de JSON da VM. Não há filtros arbitrários.

Os algoritmos residem em `std/*.mika`. A VM existente, construída em Rust,
fornece as operações básicas de sistema de arquivos e o codec de JSON.
Nenhuma toolchain externa é necessária para executar esses módulos uma vez
instalado o binário Astra atualizado.
