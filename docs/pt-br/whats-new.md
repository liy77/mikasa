# Novidades do Mikasa e do Astra

[English](../en/whats-new.md)

## Bibliotecas embutidas no editor

O `mikasa-lsp` e o `mikasa check` descobrem as bibliotecas embutidas nos módulos hospedados `std/native_*.mika` e na tabela de serviços do Astra. Uma lib nova não exige outra lista manual no editor. Veja [comandos de projeto](project-cli.md).

## SQL vinculado e `cat!`

O `Db` aceita `$1`, `$2`, … no SQLite e no Postgres, confere a quantidade de valores e mantém os dados fora do texto SQL. A macro embutida `cat!` junta qualquer quantidade de textos. Veja [SQLite e Postgres](mikasa-db.md) e [macros declarativas](macros.md).

## SQLite e Postgres

A classe hospedada `Db` em `@db` abre arquivos SQLite e URLs Postgres, vincula parâmetros JSON e devolve as linhas da consulta em JSON. O `mikasa-lsp` destaca SQL dentro de textos e completa palavras-chave, tabelas e colunas. Veja [SQLite e Postgres](mikasa-db.md).

## Backend AOT gerenciado

`mikasa run`, `build` e `test` aceitam `--backend managed`, que compila classes, closures, coleções e `json` para código x86-64 com coletor de lixo. Veja [Backend AOT gerenciado](managed-aot.md).

## Uma única sintaxe Mikasa

O dialeto Precise (`syntax = "rust"` ou `"precise"` no `properties.kson`) e o comando `mikasa port-rust` foram removidos. Use `mikasa build --backend rust` para gerar Rust, ou `mikasa rust bind` para importar fontes Rust no Native AOT. Veja [Pacotes nativos](native-packages.md).

## Diagnósticos precisos no editor e ajuda para MUI

O `mikasa-lsp` reconhece parâmetros de closures, macros, padrões e nomes de tipos. O `mui-lsp` ganhou hover, autocompletar e ir para definição para views e mais widgets, e funciona com texto acentuado. Veja [suporte no editor do Mikasa](project-cli.md) e [suporte no editor do MUI](mui.md).

## Ajuda mais completa no editor

O `mikasa-lsp` mostra os membros das classes de bibliotecas no hover, completa variáveis locais e importações de outros módulos e leva até as definições dessas importações. Veja [suporte no editor](project-cli.md).

## Serviços nativos compartilhados

TCP/UDP IPv4/IPv6 e DNS, I/O, MQTT 3.1.1, QUIC, TLS, HTTP(S), criptografia, codecs e sistema compartilham o mesmo runtime nas rotas VM, JIT e AOT hospedada. A rota AOT emite código de máquina e usa o runtime acompanhante. [Guia e limites](native-services.md).

## Biblioteca nativa, tipos e threads reais

O backend PE Windows e ELF Linux independente agora oferece sete modulos numericos portateis, HashMap/HashSet/VecDeque e iteradores escalares tipados, relogios reais/sleep e Duration/Instant/SystemTime, escalares binary32/binary64 e matematica transcendental limitada, e nove derives para registros concretos. O AOT direto tambem preenche buffers, consulta o ambiente, executa um binario explicito e comunica por sockets cliente TCP/UDP IPv4 numericos. Sync nativo suporta ate 64 workers com pilhas sob demanda, guardas Mutex/RwLock RAII e valores Arc imutaveis verificados (int, bool, string, Vec<int> e Vec<bool>). Os guias detalham tipos, limites e diferencas entre backends; isso nao representa paridade geral de traits e ownership do Rust.

[Numeros e floats](stdlib-numeric.md) / [Colecoes nativas](native-collections.md) / [Tempo nativo](native-time.md) / [Sync nativo](concurrency.md) / [Derives](derives.md) / [Diagnosticos](debugging-library.md) / [I/O nativo](astra-native-streams.md)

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
