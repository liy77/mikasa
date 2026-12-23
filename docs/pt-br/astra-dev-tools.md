# Edição, testes e avaliação antecipada no Astra

[English](../en/astra-dev-tools.md)

## Checagem contínua

```sh
astra watch examples/mikasa/capabilities/main.mika
astra watch examples/mikasa/capabilities/main.mika --once --target linux-x86_64
```

`watch` faz checagem no subconjunto nativo. Mantém a sessão em memória e
reaproveita resultados de funções inalteradas quando as entradas relevantes
continuam iguais. Mudanças nas assinaturas ou na resolução de imports podem
invalidar mais funções. Não grava um executável e não persiste o cache entre
processos. O backend ainda pode revalidar ou regenerar código internamente;
não é link incremental. Use `--once` para uma checagem que termina com código
de status de sucesso/erro e `--interval-ms` para ajustar a frequência do
monitoramento.

## Builds reproduzíveis em CI

Para conferir a integridade dos fontes e reproduzir executáveis do AOT em CI,
use [`astra lock` e `astra native --locked`](astra-native-lock.md).

## Arquivos e relógio de teste

```sh
astra test examples/mikasa/dev-tools/services.mika --time-ms 1700000000000 --file input.txt=examples/mikasa/dev-tools/input.txt
```

O programa roda na VM com arquivos virtuais e um relógio por execução.
`--file` lê explicitamente a fixture local nomeada e a copia para o caminho
virtual. Um arquivo inexistente no ambiente virtual não cai no disco real;
alterações são descartadas ao final. `sleep_ms` avança o relógio virtual sem
pausar a execução do host. O modo não carrega Rust/Cargo/Wasm nem delega ao
MocidaUI. Isso não é uma sandbox geral: não use `astra test` como isolamento
para programas de origem desconhecida.

## Expressões computadas no build

```mika
func int answer() {
    return comptime(6 * 7)
}
```

O compilador avalia expressões escalares puras e limitadas, depois de
selecionar `#[config]` e antes de verificar `#[needs]`. É o mesmo
avaliador usado pela VM, emissão nativa e transpiler para Rust. Não
executa funções do usuário, não lê arquivos e não chama Cargo. Operações
inválidas ou que ultrapassem os limites produzem erro no build, não durante
a execução. É uma versão inicial, não metaprogramação cheia nem um
interpretador geral executado pelo compilador.

O subconjunto inclui `i64`, booleanos e strings UTF-8 simples, operações
aritméticas verificadas, comparações e condicionais. O limite é de 4 KiB,
128 tokens e 32 níveis de aninhamento por expressão. A substituição
preserva as quebras de linha e, quando o valor cabe no espaço disponível,
também os deslocamentos em bytes das partes seguintes do fonte.

## Testar uma propriedade inteira no executável nativo

Declare um predicado, por exemplo `func bool property(n: int)`, em um arquivo
independente. O Astra compila uma vez para a máquina atual e executa o predicado
para cada inteiro do intervalo, sem VM, linker ou ferramenta externa de testes.

```sh
astra property examples/mikasa/property/bounded.mika --radius 512
# Check a single input, or select a different predicate with --function NAME:
astra property examples/mikasa/property/bounded.mika --case -3
```

A ordem é 0, −1, +1, −2, +2, … . O primeiro resultado falso é um
contraexemplo de menor valor absoluto; no empate, sai o negativo. O raio
padrão é 128 e o máximo é 65535. Passar cobre **apenas esse intervalo**,
não todos os inteiros nem todos os estados. Use `--case` ou `--radius`,
não ambos; a reprodução usa o mesmo compilador e o mesmo arquivo.

Aceita funções escalares em fontes confiáveis, no Linux ou Windows x86-64,
sem `main`, imports ou instruções soltas. O predicado pode chamar funções
locais, mas precisa satisfazer `#[needs()]`. Saída 0: todos passaram; 1:
o predicado retornou falso; 2: sem veredito (por exemplo, erro de compilação,
falha nativa ou tempo esgotado). O processo nativo tem limite padrão de
5000 ms, ajustável com `--timeout-ms` (1–60000). Não é uma sandbox.

Os [testes de propriedades do Blood](https://blood-lang.org/)
procuram contraexemplos reproduzíveis. O Astra percorre um intervalo inteiro
limitado: não implementa geradores aleatórios nem redução de casos arbitrários.

Para testar uma relação entre dois inteiros, declare o predicado com dois
parâmetros `int`. Por exemplo, `func bool property(x: int, y: int) {
return x + y == y + x }` com `--radius 2` testa os 25 pares ordenados de
`[-2,2] × [-2,2]`. O teste começa na origem e percorre bordas de quadrados
cada vez maiores. A primeira falha minimiza `max(abs(x), abs(y))` entre os
pares testados. Reproduza com `--case=-2,1`; a primeira coordenada corresponde
ao primeiro parâmetro. A enumeração aceita raio até 180 (130.321 pares);
no replay, cada coordenada pode ir de −65.535 a 65.535.
