# Result escalar verificado

[English](../en/astra-result.md)

Uma função pode retornar `Result<int, int>`, `Result<bool, int>` ou as combinações correspondentes com `bool` no erro. Inteiros int/i64 preservam toda a faixa com sinal. Escreva `return Ok(valor)` ou `return Err(motivo)`. Em `valor = f(args)?;`, a chamada é avaliada uma vez. O sucesso associa o conteúdo à variável; a falha retorna o erro original da função atual. Os tipos de sucesso podem diferir, mas os tipos de erro precisam coincidir. Recursos Drop em escopos aninhados e proprietários de memória no heap seguem o fluxo normal de retorno.

Execute [o exemplo](../../examples/mikasa/result-propagation.mika) com `astra run --owned`, `astra native`, `astra jit` (com o recurso JIT) ou transpile para Rust. Este é o subconjunto verificado; a VM dinâmica não mudou.

Um Result pode ser associado a uma nova variável local imutável e examinado com um braço `Ok(nome)` e outro `Err(nome)`, sem guardas. Use `_` para ignorar um conteúdo. Use match como instrução ou no retorno da função. No inicializador de um local ou no conteúdo de um construtor retornado, `?` pode aparecer em expressões aritméticas, comparações e operações booleanas: `return Ok(base() + read(a)? * read(b)?)`. Os operandos são avaliados uma vez, da esquerda para a direita. O erro pula os operandos restantes e faz a limpeza normal do escopo. Em `&&` e `||`, um operando ignorado não faz chamada nem propaga erro. Veja [a execução passo a passo](../../examples/mikasa/result-operands.mika). Para argumentos de funções, associe os valores intermediários a variáveis explícitas.

Não há parâmetros Result, resultados aninhados, conteúdo alocado no heap nem conversão implícita de erros nesse subconjunto. Não renomeie nem oculte o tipo embutido ou seus construtores no código verificado.
