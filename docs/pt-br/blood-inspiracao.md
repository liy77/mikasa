# Contratos de capacidade no Mikasa

[English](../en/blood-inspiracao.md)

O [Blood da Anomaly](https://github.com/anomalyco/blood), a equipe do OpenCode,
apresenta capacidades tipadas para mostrar na assinatura o que uma função
pode usar. O [site oficial](https://blood-lang.org/) também descreve
refinamentos usados para provar checagens redundantes e reaproveitamento
incremental por definição. O código público do compilador do Blood ainda
não estava disponível na data desta implementação. O Mikasa usa sua
própria análise e sintaxe, não código do compilador Blood.

## Declarar o que uma função pode usar

A declaração é opcional. Em uma função anotada, `#[needs()]` não permite
efeitos reconhecidos. `#[needs(io)]` permite saída textual. A análise percorre
as chamadas diretas a funções Mikasa, inclusive através de inclusão textual
`import("arquivo.mika")`, e rejeita um efeito que exceda o contrato. Imports
nomeados de módulos arbitrários ainda são opacos para a verificação.

```mika
#[needs()]
func int next(n: int) { return n + 1 }

#[needs(io)]
func main() {
    println(next(41))
}
```

Esta forma é verificada no Astra (incluindo emissão nativa quando as
operações usadas existem no backend) e no transpiler. A verificação roda
após selecionar `#[config(...)]` e antes da execução/geração. O artefato
`.ast` registra o programa já selecionado e validado; não reavalia o
contrato ao abrir um artefato externo.

Capacidades conhecidas: `io`, `fs`, `net`, `process`, `time` e `env`.
Nem toda chamada que cabe em uma dessas categorias é automaticamente
reconhecida: o verificador precisa conhecer a função e sua vinculação.
Chamadas opacas (incluindo módulos Rust/Cargo), macros desconhecidas,
despacho dinâmico ou sintaxe não verificada são rejeitadas dentro de um
contrato. Uma função não anotada continua podendo chamar a ponte Rust;
isso não autoriza chamá-la de uma função restrita. O recurso não é uma
sandbox, não declara tipos de erro (`fails`), não implementa substituição
de serviços em teste, nem o armazenamento incremental do Blood.

## Testar

```sh
cargo test --locked -p mikasa-syntax -p astra-vm -p mikasa-lsp
cargo test --locked -p mikasa
```

A otimização do backend nativo emite operandos imediatos no x86-64 sempre
que é seguro e calcula operações entre literais durante a geração. Preserva
a armadilha de overflow/divisão inválida no ponto correto em tempo de
execução. Isso reduz instruções e acessos à pilha; não altera o backend
Wasm nem o código Rust emitido pelo transpiler.

Para medir o executável, gere o mesmo
`examples/mikasa/astra-native-immediates-bench.mika` com um Astra anterior e
um posterior, ambos no modo nativo, com saídas distintas. Depois, no Linux:

```sh
cargo run --release --locked -p astra-vm --example native_image_bench -- ./before.elf ./after.elf
```

A medição alterna a ordem de execução e exige a mesma saída nos dois
binários. Não mede a compilação. Num teste separado com cerca de 1.800
funções, a etapa completa de `check --native` não apresentou uma melhora
substancial de tempo; a melhora mais clara apareceu no tamanho e na
execução do código gerado.

## Conferir um intervalo antes de retornar (AOT nativo)

Uma condição comum pode provar o intervalo de um inteiro imutável:

```mikasa
func IntRange<1,12> month_or_january(n: int) {
    if 1 <= n && n <= 12 { return n } else { return 1 }
}
```

As comparações continuam rodando no programa. O compilador prova que o valor retornado está no intervalo, sem conversão nem segunda checagem. Se um `&&` é verdadeiro, as duas comparações valem. O ramo `else` de um `||` falso também pode provar as duas condições. É possível usar negação, limites negativos e escrever o literal à esquerda ou à direita. O conhecimento vale só dentro do ramo: uma variável mutável ou o teste `1 <= n || n <= 12` não garante o intervalo. Não é um solucionador geral nem a API `.check` do Blood.

Compile [o exemplo](../../examples/mikasa/astra-guarded-month.mika) com `astra build --native examples/mikasa/astra-guarded-month.mika -o month`. O executável imprime 1, 1, 7, 12 e 1, um por linha.
