# Novidades do Mikasa e do Astra

[English](../en/whats-new.md)

## Biblioteca nativa e threads reais

Sete modulos portateis agora executam em AOT direto: cmp, num, bits, collections, iter, convert e slice. O compilador nativo suporta diagnosticos dbg e derive Default restrito. Importe o banco atomico ou a API sync escalar para criar threads reais, aguardar join, usar locks e barreiras, trocar mensagens e controlar referencias fortes/fracas escalares. Os 44 imports sync funcionam em PE Windows e ELF Linux independentes; os tipos genericos, RAII e Send/Sync do Rust continuam separados. Veja [numeros e colecoes](stdlib-numeric.md), [sync nativo](concurrency.md), [derives](derives.md) e [diagnosticos](debugging-library.md).

## AOT nativo e JIT executam mais da linguagem

`astra native` e `astra jit` agora executam `defer`, `guard`, `auto`, contratos escalares de função e invariantes `int`/`bool`. `Option<int>` e `Option<bool>` podem ser parâmetros, inclusive com `guard let Some(...)`. Um contrato ou invariante falso interrompe o programa. Veja [segurança dos backends](astra-safety.md).

## Testes nomeados, `auto` e chamadas mais curtas

`astra test` e `mikasa test` executam blocos `test "nome"` com `assert`, inclusive um teste de propriedade com semente. `auto` infere uma ligação ou um retorno. Um local nomeado pode ser passado onde o parâmetro é referência, e uma fatia devolvida pode omitir o lifetime. `astra run` grava de volta um argumento `&mut` e avalia esses exemplos de fatia. Veja [testes](named-tests.md) e [código mais simples](simpler-code.md).

## Escreva menos anotações de empréstimo

Em chamadas compatíveis, o compilador empresta um valor local quando o parâmetro espera uma referência. Isso não copia o valor nem libera dois empréstimos mutáveis conflitantes. Também dá para omitir o lifetime ao devolver uma faixa de um vetor compartilhado de inteiros ou booleanos. Se uma condição escolhe entre fatias de dois vetores, ambos ficam emprestados até o último uso do resultado. Não há inferência geral para retorno de fatias mutáveis. [Lifetimes e exemplos executáveis](astra-lifetimes.md).

## Comprove um intervalo no código nativo

Uma função pode retornar um inteiro com limites verificados quando a condição do ramo garante os dois limites de uma entrada imutável. Uma conjunção verdadeira ou uma disjunção falsa podem estabelecer ambos; uma disjunção verdadeira não basta. O verificador AOT não é um provador geral. [Compile o exemplo dos meses](blood-inspiracao.md).

## Encontre e reproduza uma falha de teste

Use o testador nativo do Astra com um predicado confiável, em arquivo independente, sobre um ou dois inteiros. Ele percorre o domínio escolhido em vez de sortear entradas. Com raio 2, são cinco inteiros para um parâmetro ou 25 pares ordenados para dois. Repita a falha com o caso informado. Passar não diz nada sobre valores fora do domínio. [Testes de propriedades e limites](astra-dev-tools.md).

## Reduza o texto que o agente precisa ler

Peça o formato compacto do inspect ou verify, leia a versão e abra só o trecho indicado. Para conflitos de empréstimos escalares, `mikasa fix --explain` aponta a origem, o conflito e, quando identificado, o uso que mantém o empréstimo ativo. Ele não edita o arquivo. [Fluxo para agentes](agent-workflow.md) · [Diagnósticos de empréstimos](borrow-explain.md).

## Verifique uma prova separadamente do programa

O verificador inspirado no AnTT aceita termos de prova explícitos em arquivos `.mproof`. Uma obrigação em aberto ainda não é um teorema verificado. O comando verify analisa obrigações suportadas dentro de uma função Mikasa; aprovar o arquivo de prova não certifica essa função. [Sintaxe das provas e obrigações abertas](mikasa-proof.md).

```sh
astra property examples/mikasa/property/bounded.mika --case -3
mikasa inspect examples/mikasa/contracts-combined.mika --function credit --format compact
mikasa verify examples/mikasa/verify_damage.mika --function damage_at --format compact
mikasa fix --explain tests/fixtures/borrow-explain/live.mika
```

## Consulte um comando ou função

[Comandos e opções da CLI](cli-reference.md) · [Biblioteca padrão por módulo](stdlib-reference.md).
