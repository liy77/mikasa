# Result verificado

[English](../en/astra-result.md)

Uma função pode retornar `Result<int, int>`, `Result<bool, int>` ou as combinações correspondentes com `bool` no erro. Inteiros int/i64 preservam toda a faixa com sinal. Escreva `return Ok(valor)` ou `return Err(motivo)`. Em `valor = f(args)?;`, a chamada é avaliada uma vez. O sucesso associa o conteúdo à variável; a falha retorna o erro original da função atual. Os tipos de sucesso podem diferir, mas os tipos de erro precisam coincidir. Recursos Drop em escopos aninhados e proprietários de memória no heap seguem o fluxo normal de retorno.

Execute [o exemplo](../../examples/mikasa/result-propagation.mika) com `astra run --owned`, `astra native`, `astra jit` (com o recurso JIT) ou transpile para Rust. Este é o subconjunto verificado; a VM dinâmica não mudou.

Um Result pode ser associado a uma nova variável local imutável e examinado com um braço `Ok(nome)` e outro `Err(nome)`, sem guardas. Use `_` para ignorar um conteúdo. Use match como instrução ou no retorno da função. No inicializador de um local ou no conteúdo de um construtor retornado, `?` pode aparecer em expressões aritméticas, comparações e operações booleanas: `return Ok(base() + read(a)? * read(b)?)`. Os operandos são avaliados uma vez, da esquerda para a direita. O erro pula os operandos restantes e faz a limpeza normal do escopo. Em `&&` e `||`, um operando ignorado não faz chamada nem propaga erro. Veja [a execução passo a passo](../../examples/mikasa/result-operands.mika). Para argumentos de funções, associe os valores intermediários a variáveis explícitas.

Não há parâmetros Result, tipos Result aninhados, objetos arbitrários no heap nem conversão implícita de erros nesse subconjunto. Não renomeie nem oculte o tipo embutido ou seus construtores no código verificado.

## Registros e vetores

Os dois ramos aceitam registros, inclusive registros aninhados, como em `Result<Receipt,Rejection>`. O compilador preserva o tipo de cada campo. Use até 65 campos escalares por ramo e até 32 níveis de registros. Inteiros e booleanos funcionam em todos os modos verificados. Texto dinâmico requer um backend com suporte nativo a texto. Evite campos recursivos e vetores dentro dos registros.

Um vetor de inteiros pode ocupar diretamente qualquer ramo, inclusive os dois, como em `Result<Vec<int>,Vec<int>>`. O resultado possui o vetor ativo. Ao extrair o vetor com `match` ou `?`, você transfere a posse. Use um novo resultado para o próximo consumo.

Veja o [exemplo de reserva com Fx](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.record#effect-playground).
