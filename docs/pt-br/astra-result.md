# Result verificado

[English](../en/astra-result.md)

Uma função pode retornar `Result<int, int>`, `Result<bool, int>` ou as combinações correspondentes com `bool` no erro. Inteiros int/i64 preservam toda a faixa com sinal. Escreva `return Ok(valor)` ou `return Err(motivo)`. Em `valor = f(args)?;`, a chamada é avaliada uma vez. O sucesso associa o conteúdo à variável; a falha retorna o erro original da função atual. Os tipos de sucesso podem diferir, mas os tipos de erro precisam coincidir. Recursos Drop em escopos aninhados e proprietários de memória no heap seguem o fluxo normal de retorno.

Execute [o exemplo](../../examples/mikasa/result-propagation.mika) com `astra run --owned`, `astra native`, `astra jit` (com o recurso JIT) ou transpile para Rust. A VM dinâmica também aceita atribuições diretas como `v = f()?` em funções com retorno Result explícito.

Um Result pode ser associado a uma nova variável local imutável e examinado com um braço `Ok(nome)` e outro `Err(nome)`, sem guardas. Use `_` para ignorar um conteúdo. Use match como instrução ou no retorno da função. No inicializador de um local ou no conteúdo de um construtor retornado, `?` pode aparecer em expressões aritméticas, comparações e operações booleanas: `return Ok(base() + read(a)? * read(b)?)`. Os operandos são avaliados uma vez, da esquerda para a direita. O erro pula os operandos restantes e faz a limpeza normal do escopo. Em `&&` e `||`, um operando ignorado não faz chamada nem propaga erro. Veja [a execução passo a passo](../../examples/mikasa/result-operands.mika). Para argumentos de funções, associe os valores intermediários a variáveis explícitas.

No código verificado, conversões implícitas de erro continuam fora do subconjunto. Preserve os nomes do tipo embutido e dos construtores.

## Resultados aninhados

Os dois ramos aceitam outro Result. Cada nível tem sua própria etiqueta. Em `inner = order(n)?`, apenas o `Err` externo antecipa o retorno. Com `Ok(Err(-7))`, o valor de `inner` continua sendo `Err(-7)`. Use um `match` por camada. O erro também pode conter um resultado, como em `Result<int,Result<int,bool>>`. O analisador verificado permite até 16 níveis internos de sinais de menor e maior. Um vetor ativo mantém um único proprietário. Uma referência `FxObject` só vale enquanto o heap mantiver o objeto.

- [Diferencie duas camadas de Result](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.nested#effect-playground)
- [Retorne um objeto em Results aninhados](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.heap_result#effect-playground)

## Registros e vetores

Os dois ramos aceitam registros, inclusive registros aninhados, como em `Result<Receipt,Rejection>`. O compilador preserva o tipo de cada campo. Use até 65 campos escalares por ramo e até 32 níveis de registros. Inteiros e booleanos funcionam em todos os modos verificados. Texto dinâmico requer um backend com suporte nativo a texto. Evite campos recursivos e vetores dentro dos registros.

Um vetor de inteiros pode ocupar diretamente qualquer ramo, inclusive os dois, como em `Result<Vec<int>,Vec<int>>`. O resultado possui o vetor ativo. Ao extrair o vetor com `match` ou `?`, você transfere a posse. Use um novo resultado para o próximo consumo.

Veja o [exemplo de reserva com Fx](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.record#effect-playground).

## Parâmetros, testes e valores

Uma função comum pode receber um parâmetro Result quando nenhum ramo possui um vetor, como em `func str show(r: Result<int,str>)`. O argumento precisa ter exatamente esse tipo: outro Result, `Ok(value)` ou `Err(reason)`. `is_ok()` e `is_err()` testam um Result. Um `match` cujos ramos produzem o mesmo tipo escalar pode inicializar uma variável local ou servir de argumento. A [redução ampliada de valores](aot-stdlib-coverage.md#valores-e-métodos-embutidos) também aceita vetores dentro de um Result, texto de erro montado em execução e usos no lado direito de `&&` ou na condição de um `while`. Veja [data_values.mika](../../examples/mikasa/data_values.mika).
