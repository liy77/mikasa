# Medindo o desempenho do Mikasa

[English](../en/performance-mikasa.md)

Meça inicialização, compilação, escrita em disco e execução separadamente.
Tempo de execução ELF, tempo do núcleo de codegen sobre uma AST existente e
tempo de `astra check --native` não são a mesma coisa. No caminho Rust,
`mikasa build --backend rust` sem build explícito do Cargo mede a geração do projeto; a
primeira compilação das dependências Rust continua tendo custo próprio.

## Astra: resolução de imports da biblioteca empacotada

Para cada programa e alvo, o carregador analisa cada módulo empacotado uma
vez e move cada definição necessária para a AST final uma vez. Não há cache
em disco nem reutilização entre alvos ou processos. Um import nomeado
posterior ainda pode selecionar outra função, e um nome inexistente
continua sendo erro mesmo se o módulo já estiver em cache.

```sh
cargo run --release --locked -p astra-vm --example vm_imports_bench -- \
    /caminho/astra-anterior /caminho/astra-novo
```

O teste exige saída igual, executa os binários em ordem alternada e mede
entrada pela CLI incluindo a inicialização do processo. Ele compara um
import de `jq` a 500 imports idênticos, estes últimos sendo propositalmente
um teste de estresse. No Linux, as medianas foram ~2,6 ms com um único
import (sem ganho medido) e 287 → 6,9 ms com 500. Os artefatos `.ast` do
teste com 500 imports eram idênticos byte a byte.

## Verificações recomendadas

```sh
cargo test --locked --workspace --no-fail-fast
cargo test --locked -p astra-vm -p mikasa-syntax -p mikasa-lsp
```

Teste imports condicionais, caminhos locais, erros de tipos e capacidades,
artefatos sem fontes, aliases e precedência de módulos. Para interop Cargo,
compare a saída da VM com a do transpiler e confirme que o `.ast` ainda roda
sem Cargo no PATH depois de gerar o módulo. Para x86-64, compare bytes e
saída entre versões e mantenha testes nos limites de inteiros e nos traps.
Para edição, use também uma sessão LSP por JSON-RPC com mudanças de versão e
posições UTF-16, não só testes unitários de parsing.

## Resultados desta rodada (Linux, builds release)

| Operação | Caso medido | Mediana anterior → nova |
| --- | --- | --- |
| Build nativo completo, incluindo escrita do ELF | ~1.800 funções, ~129 KB | 49,6 → 22,0 ms |
| Build nativo completo | ~824 KB, funções com muitos locais | 456 → 214 ms |
| Codegen nativo com AST pronta | ~1.800 funções simples | 1,10 → 0,67 ms |
| Parser de programa, isolado | ~128 KB | 29,08 → 10,71 ms |
| Lexer, linha longa | fixture de estresse | 25,31 → 4,00 ms |
| Transpilador `mikasa check` | 1.800 funções, CLI completa | 645 → 159 ms |
| Transpilador `mikasa run` | programa pequeno, dependências já compiladas | 42,8 → 25,9 ms |
| LSP, diagnóstico de uma edição isolada | 900 funções, JSON-RPC por stdio | 21,59 → 9,07 ms |
| LSP, tokens semânticos sem edição | mesmo documento, cache já populado | 18,69 → 1,34 ms |
| LSP, rajada de 51 edições | mesmo documento, até diagnóstico final | 1.342 → 26,7 ms (51 → 1 publicação) |
| Wasm, chamada escalar repetida | instância já criada, sem o build Cargo | ~160 → 82 ns |
| Wasm, ida e volta de vetor de 64 inteiros | Rust/Wasm, sem instanciar novamente | ~1,60 → 0,84 µs |

São cargas específicas, não promessas de latência de todos os programas.
O tempo de uma rajada do LSP não representa o custo de analisar 51 versões:
o editor passa a publicar a análise da última versão, sem aplicar versões
intermediárias obsoletas. O benchmark Wasm mede a fronteira do runtime,
não tempo do compilador Cargo nem ganho de JIT. A variação para strings
não mostrou uma melhora consistente neste teste.

O transpilador agora faz uma contagem linear para o lint, limita a
paralelização de módulos independentes e usa um único `cargo run` no modo
normal, sem chamar `cargo build` antes. O resultado do check não mede o
tempo do Cargo. O ganho nem sempre aparece em um build de arquivo único;
vale medir também os pacotes a frio e a quente.
Na repetição integrada, o pacote a frio variou de 334 para 314 ms com
muita variação entre amostras, e editar um único dos 40 módulos ficou
praticamente igual. O Rust gerado e o texto dos diagnósticos usados no
comparativo ficaram idênticos byte a byte.

Novos benchmarks incluídos:
`node crates/mikasa-lsp/benches/stdio.cjs /caminho/mikasa-lsp 900 24`
`cargo run --release --locked -p mikasa-syntax --example syntax_bench`
e `cargo run --release --locked -p astra-vm --example wasm_bridge_bench -- crates/astra-vm/examples/fixtures/wasm_bridge_rich.rs 60000`.
Neste último, prepare o alvo Rust `wasm32-unknown-unknown` para compilar a
fixture fora da janela de medição.

## Astra VM: chamadas sem copiar a árvore da função

A VM passou a compartilhar definições imutáveis em vez de copiar o corpo a
cada chamada. Escopos, parâmetros e valores locais continuam separados por
chamada. O microbenchmark abaixo mede apenas a execução na VM: parsing e
carga são feitos antes do cronômetro.

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo run --locked -p astra-vm --example vm_calls_bench
```

Linux x86-64, AMD EPYC 9V74, preso a um núcleo, perfil Cargo dev sem
otimizações, 20.000 chamadas por amostra e 21 amostras aquecidas:

| Corpo da função | Antes (mediana) | Depois (mediana) | Queda |
| --- | ---: | ---: | ---: |
| Uma instrução | 99,86 ms | 85,23 ms | 14,7% |
| 24 instruções | 710,13 ms | 579,66 ms | 18,4% |

O p95 foi de 117,14 para 115,86 ms no primeiro caso, e de 801,42 para
630,93 ms no segundo. Não é uma medida do compilador nativo nem do tempo
total de inicialização ou compilação.

## LSP: documentação no hover sem percorrer o arquivo

O servidor lê os comentários adjacentes à declaração diretamente da estrutura
do documento, em vez de varrer novamente as linhas anteriores a cada hover.
As posições em UTF-16 e as edições incrementais continuam validadas nos
testes do protocolo.

```sh
cargo build --locked --release -p mikasa-lsp
node crates/mikasa-lsp/benches/stdio.cjs target/release/mikasa-lsp 2400 24
```

No benchmark local pelo protocolo real de stdio (build release), o hover
documentado no fim de um arquivo de 166 KB com 2.400 funções passou de
0,662 para 0,090 ms na mediana aquecida. O primeiro hover medido foi de
1,034 para 0,348 ms. Em 900 funções, a mediana aquecida foi de aproximadamente
0,338 para 0,125 ms. Os números se referem a esse hover, não à compilação
ou a todos os pedidos do servidor.

## Astra VM: formatação de coleções

Vetores, tuplas, structs e enums escrevem diretamente no destino de
formatação, em vez de criar uma string intermediária para cada item.
Referências cíclicas aparecem como `<cycle>`; compartilhar um valor sem
formar um ciclo não altera a saída.

```sh
cargo run --locked --release -p astra-vm --example vm_value_display_bench
```

No Linux x86-64, AMD EPYC 9V74, CPU lógica 8, comparando a mesma fixture
no commit `64074bb` e na versão otimizada (builds release, ordem
antes/depois/depois/antes, 21 amostras aquecidas por execução):

| Carga | Antes (faixa das medianas) | Depois (faixa das medianas) |
| --- | ---: | ---: |
| 128 formatações de um vetor de 4.096 inteiros | 27,30–27,71 ms | 10,31–10,33 ms |
| 128 formatações de um enum com 64 tuplas e vetores compartilhados | 28,65–28,75 ms | 10,49–10,70 ms |

Tamanho e checksum foram iguais. Isso mede a formatação de valores
já construídos, sem parsing, I/O ou execução de comandos.
