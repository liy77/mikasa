# Entenda um conflito de empréstimos

Use `mikasa fix --explain caminho/arquivo.mika` quando a mensagem de empréstimo não deixar claro o que mudar. O comando lê o código sem executar o programa nem aplicar sugestões. A saída padrão é JSON (`mikasa.fix.explain.v1`).

Esta primeira versão cobre diagnósticos escalares em arquivos independentes. Não resolve imports, não seleciona `#[config]` e não tenta adivinhar posições dentro de interpolação de texto.

| Código de saída | Estado | O que fazer |
|---|---|---|
| 0 | `clear` | Nenhum conflito foi apontado no escopo analisado. Continue com as verificações e testes normais. |
| 1 | `borrow_conflict` | Compare as posições do empréstimo, do conflito e do uso alcançável. |
| 2 | `unsupported` | A análise não chegou a uma conclusão, por exemplo por arquivo inválido ou ilegível. Não considere aprovado. |

Neste [exemplo que falha](../../tests/fixtures/borrow-explain/live.mika), `shown = &score` cria um empréstimo compartilhado; `score += 1` tenta alterar o valor original; e `println(*shown)` ainda usa a referência. São as posições `origin`, `conflict` e `live_use`. Quando não há um uso específico identificado, `live_use` pode ser nulo. O trecho de código é contexto, **não uma edição pronta**. Para mostrar o placar antigo, imprima antes de somar ou copie o valor inteiro explicitamente. Para mostrar o novo, crie a referência depois da soma. A escolha muda o comportamento do programa, então o comando não a faz sozinho.

Um empréstimo compartilhado também conflita com uma [referência mutável ainda em uso](../../tests/fixtures/borrow-explain/competing.mika). Já neste [exemplo com dois caminhos](../../examples/mikasa/borrow-last-use.mika), o programa lê a referência no `if` ou no `else` e só altera o placar depois. Não precisa anotar um lifetime.

**Para agentes:** leia primeiro o JSON e use as posições e as sugestões (no máximo duas) para abrir apenas as linhas necessárias. Após editar, repita o comando e rode os testes do backend escolhido. `clear` não prova a correção do programa, a paridade entre backends nem a segurança de memória para todos os tipos de Mikasa.

Para comparar o relatório com a leitura de um arquivo inteiro de regras de jogo, rode `node scripts/bench-borrow-explain.mjs /caminho/do/mikasa`. O script confere o estado e o diagnóstico antes de medir o arquivo original e a saída real, incluindo a quebra de linha. A comparação é de bytes UTF-8 para esse exemplo, não de tokens nem de tempo.

Nesse exemplo, medidos separadamente com o tokenizador `o200k_base`, o arquivo inteiro ocupou 650 tokens e o relatório ocupou 218. Isso mede o texto apresentado ao agente, não o custo de uma sessão completa, a taxa de acerto ou a latência.
