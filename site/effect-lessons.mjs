// Keyed by method mode or the public rt./fx. recipe identifier.
// Each locale contains a mechanism and a concrete use case.
const lessons={
  "0": {
    pt: ["Com status zero, o resultado guarda o valor informado. Com outro código, ele representa uma falha.","Ao adaptar uma função que devolve um código de status separado do valor."],
    en: ["Status zero keeps the supplied value. Any other code produces a failure.","Wrap a function that reports its status separately from its value."]
  },
  "1": {
    pt: ["Os dois resultados já existem. Se o primeiro falhou, ele prevalece. Se teve sucesso, vale o segundo.","Para combinar duas verificações prontas e preservar o primeiro erro."],
    en: ["Both results already exist. A first failure wins, otherwise the second result takes its place.","Combine two completed checks while keeping the earliest error."]
  },
  "2": {
    pt: ["Uma falha recuperável dá lugar ao segundo resultado. Sucessos e defeitos passam sem alteração.","Quando uma consulta pode falhar e você já tem uma resposta em cache."],
    en: ["A recoverable failure gives way to the second result. Successes and defects pass through unchanged.","Use a cached answer you already have if a lookup fails."]
  },
  "3": {
    pt: ["O exemplo registra duas liberações antes de tentar a recuperação. Se uma delas falhar, o erro de limpeza impede a substituição do resultado.","Para conferir se uma resposta alternativa esconderia um recurso mal liberado."],
    en: ["The example records two cleanups before recovery. A cleanup error blocks replacement of the original result.","Check whether a fallback could hide an unsuccessful release."]
  },
  "4": {
    pt: ["A cada liberação, o resultado conserva o primeiro erro de limpeza e o status da operação. Troque o primeiro código por zero para ver o segundo.","Ao fechar vários recursos e investigar qual fechamento falhou primeiro."],
    en: ["Each release preserves the original status and the first cleanup error. Set the first code to zero to see the second.","Close several resources and identify the earliest failed release."]
  },
  "5": {
    pt: ["O código identifica uma falha que um tratador pode recuperar. Se você informar zero, o exemplo usa −1 para evitar confusão com sucesso.","Para representar situações esperadas, como um item em falta."],
    en: ["The code identifies a failure a handler can recover from. Zero becomes −1 so it cannot be mistaken for success.","Represent an expected problem such as an item being out of stock."]
  },
  "6": {
    pt: ["O valor informado já está disponível com status zero. Outras operações podem transformá-lo sem executar uma tarefa externa.","Para começar uma sequência com uma constante ou testar o caminho de sucesso."],
    en: ["The supplied value is immediately available with status zero. Other operations can transform it without running an external task.","Start a chain with a constant or test the success path."]
  },
  "7": {
    pt: ["O resultado marca um defeito. A recuperação comum e as retentativas deixam esse defeito passar até um tratador explícito.","Para sinalizar que uma regra interna do programa foi violada."],
    en: ["The result carries a defect. Ordinary recovery and retries let it pass to an explicit defect handler.","Signal that the program violated an internal invariant."]
  },
  "8": {
    pt: ["Se o primeiro resultado teve sucesso, o segundo vira o resultado final sem criar outra camada. Aqui ambos já foram calculados.","Para combinar resultados prontos sem aninhar um resultado dentro do outro."],
    en: ["After a first success, the second result becomes the final result without another layer. Both are already computed here.","Combine completed outcomes without nesting one result inside another."]
  },
  "9": {
    pt: ["Se as duas etapas tiverem sucesso, fica o valor da primeira. Uma falha na segunda ainda pode interromper o fluxo.","Quando uma checagem extra precisa passar sem substituir o dado validado."],
    en: ["If both steps succeed, the first value survives. A failure in the second step can still stop the chain.","Require an additional check while keeping the validated data."]
  },
  "10": {
    pt: ["Qualquer falha comum escolhe o resultado alternativo, independentemente do código. Defeitos e falhas de limpeza continuam visíveis.","Quando todos os erros esperados podem receber a mesma resposta."],
    en: ["Any ordinary failure selects the alternate result regardless of its code. Defects and cleanup errors stay visible.","Handle all expected errors with the same response."]
  },
  "11": {
    pt: ["Um sucesso recebe o novo valor. Se a operação original falhou, a substituição é ignorada e o erro permanece.","Para devolver uma confirmação simples depois de uma operação bem-sucedida."],
    en: ["A success takes the new value. If the original operation failed, the replacement is ignored and the error survives.","Return a simple acknowledgment after a successful operation."]
  },
  "12": {
    pt: ["O operando é somado apenas ao valor de sucesso. A soma verifica se o resultado cabe no inteiro.","Ao acrescentar uma taxa fixa sem alterar um erro anterior."],
    en: ["Only a successful value receives the operand. The addition checks for integer overflow.","Add a fixed fee without changing a previous error."]
  },
  "13": {
    pt: ["O valor de sucesso é multiplicado pelo fator escolhido. Se o produto ultrapassar o limite do inteiro, a operação falha.","Para converter unidades ou calcular o custo de várias peças."],
    en: ["The selected factor multiplies a successful value. An out-of-range product fails.","Convert units or calculate the cost of several items."]
  },
  "14": {
    pt: ["O plano guarda a operação e os dois operandos. O cálculo só acontece quando o plano é executado.","Quando você precisa montar um cálculo agora e decidir depois se vai executá-lo."],
    en: ["The plan stores an operation and two operands. The calculation happens only when the plan runs.","Prepare a calculation now and decide later whether to run it."]
  },
  "15": {
    pt: ["Os dois planos puros rodam em ordem. Se o primeiro falhar, o segundo é pulado. O contador indica quantos valores ficaram prontos.","Para reunir cálculos locais que devem parar no primeiro erro."],
    en: ["Two pure plans run in order. A first failure skips the second plan. The count shows how many values completed.","Group local calculations that must stop at the first error."]
  },
  "16": {
    pt: ["O temporizador mantém o plano pendente pelo intervalo escolhido. A execução pode ser cancelada durante a espera.","Para inserir uma pausa entre duas etapas ou simular latência."],
    en: ["A timer keeps the plan pending for the selected interval. You can cancel execution during the wait.","Insert a pause between steps or simulate latency."]
  },
  "17": {
    pt: ["Ao resolver a promessa, o plano entrega o valor. Uma rejeição vira defeito. Se a promessa ficar pendente, o limite de espera encerra o exemplo.","Para integrar uma operação assíncrona cuja rejeição seria inesperada."],
    en: ["Resolving the promise yields its value. Rejection becomes a defect. A pending promise reaches the example’s timeout.","Wrap an asynchronous operation whose rejection would be unexpected."]
  },
  "18": {
    pt: ["As leituras podem rodar uma por vez, com um limite ou todas juntas. Mesmo que Londres termine antes do Rio, os valores saem na ordem de entrada.","Para reunir consultas independentes quando você precisa de todas as respostas. Limite a concorrência se o serviço aceitar poucas requisições por vez."],
    en: ["Readings can run one at a time, with a limit, or all at once. Even if London finishes before Rio, values keep their input order.","Combine independent lookups when you need every answer. Limit concurrency if the service accepts only a few requests at once."]
  },
  "19": {
    pt: ["O indicador distingue uma falha recuperável de um sucesso ou defeito. Alterne o tipo do primeiro resultado mantendo o mesmo código.","Para decidir se vale tentar uma alternativa para um erro esperado."],
    en: ["The flag distinguishes recoverable failure from success or a defect. Switch the result kind while keeping the same code.","Decide whether to try a fallback for an expected error."]
  },
  "20": {
    pt: ["O indicador examina a marca de defeito. Um código de erro comum, mesmo diferente de zero, não basta para ativá-lo.","Para encaminhar falhas internas ao diagnóstico apropriado."],
    en: ["The flag reads the defect marker. An ordinary nonzero error code alone does not set it.","Route internal failures to the appropriate diagnostics."]
  },
  "21": {
    pt: ["O temporizador do plano disputa com o limite de espera. Compare uma duração menor e outra maior que o prazo para observar a saída.","Para impor um tempo máximo a uma etapa específica."],
    en: ["The plan timer competes with a timeout. Compare durations below and above the limit to see which outcome wins.","Give an individual step a maximum waiting time."]
  },
  "22": {
    pt: ["Após uma falha recuperável, a política determina a próxima espera. O plano repete o cálculo até ter sucesso ou esgotar as tentativas.","Para operações seguras de repetir diante de erros transitórios. Repetir uma divisão por zero com os mesmos dados só esgota o limite."],
    en: ["After a recoverable failure the policy sets the next delay. The calculation repeats until success or exhaustion.","Retry safe operations after transient failures. Dividing by zero again with unchanged inputs only exhausts the limit."]
  },
  "23": {
    pt: ["Depois do cálculo, o plano de limpeza também roda. O resultado mantém separados o erro do cálculo e o erro da liberação.","Quando a tarefa precisa liberar um recurso mesmo se falhar."],
    en: ["After the calculation, the cleanup plan also runs. Calculation and cleanup errors remain separate.","Release a resource even when its task fails."]
  },
  "24": {
    pt: ["O plano guarda uma constante. Executá-lo produz um sucesso com esse valor, sem recalcular nada.","Para fornecer uma etapa padrão em uma sequência de planos adiados."],
    en: ["The plan holds a constant. Running it succeeds with that value without recomputing anything.","Supply a default step in a chain of deferred plans."]
  },
  "25": {
    pt: ["Criar o plano apenas registra o código. A falha recuperável aparece quando o plano roda e pode seguir para um tratador.","Para testar a recuperação sem provocar uma falha externa real."],
    en: ["Creating the plan records a code. Running it yields a recoverable failure that can reach a handler.","Test recovery without causing an actual external failure."]
  },
  "26": {
    pt: ["O defeito fica adiado até a execução. Um tratador de falhas comuns deixa essa saída passar.","Para testar se um fluxo preserva defeitos inesperados."],
    en: ["The defect is deferred until execution. An ordinary failure handler lets it through.","Test that a workflow preserves unexpected defects."]
  },
  "27": {
    pt: ["A operação escolhida transforma o valor de sucesso. Erros anteriores passam intactos e uma divisão por zero produz uma nova falha.","Quando a transformação é aritmética e depende de um único operando."],
    en: ["The selected operation transforms a successful value. Earlier errors pass through and division by zero produces a new failure.","Apply arithmetic with a single operand to a completed result."]
  },
  "28": {
    pt: ["O resultado alternativo só é escolhido quando o primeiro contém uma falha comum. Os dois valores já estão prontos neste exemplo.","Quando você já dispõe de uma segunda fonte para o mesmo dado."],
    en: ["An ordinary failure selects the alternate result. Both values are already available in this example.","Use a second source you already have for the same data."]
  },
  "29": {
    pt: ["O plano executa uma operação inteira verificada. Experimente dividir por zero e observe o código de falha recuperável.","Para validar cálculos com entradas que podem sair da faixa permitida."],
    en: ["The plan performs checked integer arithmetic. Divide by zero to inspect the recoverable error code.","Validate calculations whose inputs may fall outside the accepted range."]
  },
  "30": {
    pt: ["Uma rejeição da promessa vira falha recuperável. O fluxo pode tratar o erro e escolher outro resultado.","Quando a resposta assíncrona pode falhar de maneira prevista, como uma consulta indisponível."],
    en: ["A rejected promise becomes a recoverable failure. The chain can handle the error and select another result.","Use when an asynchronous request can fail in a predictable way, such as a temporarily unavailable lookup."]
  },
  "31": {
    pt: ["O par reserva uma posição para cada cálculo. Eles rodam em sequência e uma falha no primeiro impede o segundo.","Quando há exatamente duas operações e os valores têm papéis distintos."],
    en: ["The pair reserves a position for each calculation. They run in order and a first failure prevents the second.","Combine exactly two operations whose values have distinct roles."]
  },
  "32": {
    pt: ["O código de limpeza é anexado a um resultado existente. Um erro ao liberar o recurso permanece separado do status original.","Para relatar que uma operação funcionou, mas fechar seu recurso falhou."],
    en: ["A cleanup code attaches to an existing result. A release error remains separate from the original status.","Report an operation that succeeded but whose resource failed to close."]
  },
  "33": {
    pt: ["O indicador só confirma sucesso quando o status é zero e não há defeito nem erro de limpeza.","Para verificar o resultado completo antes de usar o valor."],
    en: ["The flag confirms success only with zero status and no defect or cleanup error.","Check the complete outcome before using its value."]
  },
  "34": {
    pt: ["O plano é avaliado apenas com os dados locais. Esta forma de execução aceita cálculos puros, sem temporizadores ou tarefas externas.","Para testar uma transformação determinística de inteiros."],
    en: ["The plan evaluates using local data alone. This runner accepts pure calculations without timers or external tasks.","Test a deterministic integer transformation."]
  },
  "35": {
    pt: ["A chamada inicia o plano e devolve seu resultado. Neste exemplo o cálculo é puro, então o navegador usa o executor puro equivalente.","Quando o programa nativo já montou o plano e chegou a hora de obter sua saída."],
    en: ["The call starts the plan and returns its result. This example is pure, so the browser uses the equivalent pure runner.","Run a prepared plan when the native program needs its output."]
  },
  "36": {
    pt: ["O indicador pertence ao par inteiro. Force um erro no segundo cálculo e compare o primeiro valor com o estado geral.","Quando só é seguro usar o par se ambos os cálculos terminarem bem."],
    en: ["The flag belongs to the entire pair. Make the second calculation fail and compare the first value with the overall state.","Use a pair only when both calculations complete successfully."]
  },
  "37": {
    pt: ["As tentativas e as pausas dividem um único prazo. Se a espera consumir o tempo restante, o plano termina antes de outra tentativa.","Para repetir uma consulta sem ultrapassar o tempo total disponível."],
    en: ["Attempts and pauses share one deadline. If a delay consumes the remaining time, the plan ends before another attempt.","Retry a lookup within a total time budget."]
  },
  "38": {
    pt: ["A política mantém o mesmo intervalo entre tentativas. A prévia mostra as esperas calculadas, sem repetir a tarefa.","Quando um serviço recomenda esperar sempre o mesmo tempo antes de tentar novamente."],
    en: ["The policy keeps a constant gap between attempts. The preview shows calculated delays without rerunning the task.","Use when a service recommends the same waiting period after each failure."]
  },
  "39": {
    pt: ["Todas as esperas são zero, mas o número de tentativas continua limitado. A tabela mostra as decisões da política.","Para repetir poucas vezes uma operação local barata que pode ter acabado de ficar disponível."],
    en: ["Every delay is zero, but the attempt count is still bounded. The table shows the policy decisions.","Retry a cheap local operation a few times when it may just have become available."]
  },
  "40": {
    pt: ["Uma lista nova recebe um identificador e começa vazia. O exemplo verifica a lista antes de liberar seus recursos.","Para preparar uma coleção de planos cujo tamanho ainda é desconhecido."],
    en: ["A new list gets a handle and starts empty. The example inspects it before releasing its resources.","Prepare a collection when you do not yet know how many plans it will hold."]
  },
  "41": {
    pt: ["O identificador é consultado antes e depois do fechamento. Encerrar a lista invalida o acesso por esse identificador.","Para verificar se uma lista ainda está disponível antes de reutilizá-la."],
    en: ["The handle is checked before and after closing. Closing the list invalidates access through that handle.","Check whether a list is still available before reusing it."]
  },
  "42": {
    pt: ["O contador cresce a cada inserção, mesmo sem executar os cálculos. Compare o tamanho inicial com o final.","Para conferir quantos planos estão prontos para um lote."],
    en: ["The count increases with each insertion even before the calculations run. Compare the initial and final sizes.","Check how many plans are ready for a batch."]
  },
  "43": {
    pt: ["Cada chamada acrescenta uma operação adiada ao fim da lista. Os operandos ficam guardados até a execução.","Para montar uma sequência de cálculos a partir de entradas que chegam aos poucos."],
    en: ["Each call appends a deferred operation. The operands remain stored until execution.","Build a calculation sequence from inputs arriving over time."]
  },
  "44": {
    pt: ["O índice zero seleciona o primeiro plano e o índice um seleciona o segundo. O exemplo executa somente o plano escolhido.","Para testar uma operação específica sem executar a coleção inteira."],
    en: ["Index zero selects the first plan and one selects the second. Only the chosen plan runs here.","Test one operation without executing the whole collection."]
  },
  "45": {
    pt: ["Fechar a lista libera seu armazenamento. A verificação seguinte mostra que o identificador perdeu a validade.","Quando os planos já foram usados e a lista pode ser descartada."],
    en: ["Closing frees the list storage. The following check shows that the handle is no longer valid.","Release the list once its plans are no longer needed."]
  },
  "46": {
    pt: ["O lote reúne os resultados das operações. Uma falha impede o sucesso geral mesmo que haja valores concluídos.","Antes de publicar um lote que precisa estar completo."],
    en: ["The batch groups operation results. A failure prevents overall success even if some values completed.","Check completeness before publishing an entire batch."]
  },
  "47": {
    pt: ["O índice lê um valor já calculado no lote. Mude o índice para comparar as saídas sem repetir cada operação manualmente.","Para consultar uma posição específica de um conjunto de resultados."],
    en: ["The index reads an already computed batch value. Change it to compare outputs without manually repeating each operation.","Look up a specific position in a set of results."]
  },
  "48": {
    pt: ["O fechamento descarta os valores armazenados no lote. Uma leitura posterior mostra como o acesso inválido é informado.","Depois de copiar os dados necessários para fora do lote."],
    en: ["Closing discards stored batch values. A later read shows how invalid access is reported.","Release the batch after copying out the data you need."]
  },
  "49": {
    pt: ["Duas tarefas começam juntas. Se a mais rápida falhar, a outra ainda pode vencer. Só há falha final se nenhuma tiver sucesso.","Para consultar duas réplicas quando basta a primeira resposta válida."],
    en: ["Two tasks start together. If the faster one fails, the other can still win. The race fails only if neither succeeds.","Query two replicas when the first valid answer is enough."]
  },
  "50": {
    pt: ["A política dobra a espera a cada falha até o teto configurado. A tabela mostra as decisões sem disparar novas operações.","Para planejar tentativas cada vez mais espaçadas durante uma indisponibilidade."],
    en: ["The policy doubles the wait after each failure up to the configured cap. The table previews decisions without starting more work.","Plan increasingly spaced retries during an outage."]
  },
  "51": {
    pt: ["A verificação avalia a combinação de limite de tentativas, espera inicial e espera máxima. Experimente uma espera inicial acima do teto.","Para detectar parâmetros incompatíveis antes de iniciar uma operação."],
    en: ["The check considers the attempt limit, initial delay and maximum delay together. Try an initial delay above the cap.","Catch incompatible settings before starting work."]
  },
  "52": {
    pt: ["A decisão combina o número da tentativa com o resultado. Sucesso, defeito, erro de limpeza ou limite esgotado impedem outra tentativa.","Para decidir se o seu laço deve repetir uma operação que acabou de falhar."],
    en: ["The decision considers both attempt number and outcome. Success, a defect, a cleanup error or an exhausted limit prevents another try.","Decide whether your loop should retry the operation that just failed."]
  },
  "53": {
    pt: ["O número da tentativa determina a pausa em milissegundos. A espera cresce até o teto e a consulta por si só não pausa o programa.","Para calcular quando agendar a próxima tentativa."],
    en: ["The attempt number determines the delay in milliseconds. It grows to a cap and reading it does not pause the program.","Calculate when to schedule the next attempt."]
  },
  "54": {
    pt: ["As quatro tarefas competem ao mesmo tempo. Cada falha deixa as demais na disputa. O primeiro sucesso encerra a corrida e o exemplo cancela as pendentes.","Para escolher a primeira resposta útil entre várias fontes equivalentes."],
    en: ["All four tasks compete at once. Each failure leaves the others in the race. The first success ends it and the example cancels pending tasks.","Choose the first useful answer from several equivalent sources."]
  },
  "55": {
    pt: ["O saldo, o crédito e o pagamento são verificados em ordem. Provoque uma falha no crédito e veja que a cobrança nem começa.","Quando uma etapa só pode ocorrer se todas as anteriores passarem."],
    en: ["Balance, credit and payment run in order. Trigger a credit failure and notice that the charge never starts.","Require every previous check to pass before starting the next step."]
  },
  "56": {
    pt: ["O alarme tenta de novo após cada falha recuperável. Compare a quantidade de falhas simuladas com o limite de tentativas para prever a saída.","Para repetir uma ação segura que costuma funcionar após uma falha passageira."],
    en: ["The alarm retries after each recoverable failure. Compare simulated misses with the attempt limit to predict the result.","Repeat a safe action that often succeeds after a temporary failure."]
  },
  "57": {
    pt: ["Se o disparo falhar por falta de munição, entra a resposta alternativa. Um acerto mantém o resultado e um defeito passa direto.","Quando existe outro caminho para um problema previsto e você quer preservar defeitos internos."],
    en: ["Running out of ammo triggers the fallback. A hit keeps its result, while a defect passes through.","Offer another path for an expected problem while preserving internal defects."]
  },
  "58": {
    pt: ["A entrega disputa com um temporizador. Se o prazo acabar antes da entrega, a tarefa pendente é interrompida e o resultado indica tempo esgotado.","Para limitar a espera quando o chamador precisa saber que o pedido atrasou."],
    en: ["Delivery races a timer. If the deadline comes first, pending work is interrupted and the result reports a timeout.","Bound the wait when callers need to know that delivery was late."]
  },
  "59": {
    pt: ["Cada temperatura recebe o mesmo ajuste. O primeiro valor transformado continua na primeira posição e assim por diante.","Para normalizar uma coleção mantendo a associação com os itens originais."],
    en: ["Each temperature receives the same adjustment. The first transformed value stays in the first position, and so on.","Normalize a collection while preserving the connection to each original item."]
  },
  "60": {
    pt: ["Ao iniciar, o relógio marca um instante e soma a duração escolhida. O tempo restante diminui até o prazo expirar.","Para criar um limite de tempo compartilhado por várias etapas."],
    en: ["Starting records a clock reading and adds the chosen duration. Remaining time counts down to expiry.","Create a time budget shared by several steps."]
  },
  "61": {
    pt: ["A validade indica se foi possível construir o prazo com a duração informada. Um prazo válido também pode já ter expirado.","Para separar configurações inválidas de operações que apenas demoraram demais."],
    en: ["Validity indicates whether the supplied duration formed a usable deadline. A valid deadline can still have expired.","Distinguish invalid settings from work that simply took too long."]
  },
  "62": {
    pt: ["A consulta calcula quantos milissegundos ainda restam no prazo original. Leituras sucessivas não reiniciam o relógio.","Para passar à próxima etapa apenas o tempo que sobrou."],
    en: ["The query computes milliseconds left on the original deadline. Repeated reads do not restart the clock.","Pass only the time still available to the next step."]
  },
  "63": {
    pt: ["O relógio é comparado ao instante limite. O indicador muda quando o prazo se esgota e cabe ao programa decidir o que interromper.","Para evitar começar outra etapa depois do limite."],
    en: ["The clock is compared with the deadline. The flag changes at expiry and the program decides what to interrupt.","Avoid starting another step after the limit."]
  },
  "64": {
    pt: ["Uma verificação bem-sucedida permite a próxima rodada. O intervalo separa as rodadas e o total configurado limita as execuções.","Para consultar periodicamente um estado por um número conhecido de vezes."],
    en: ["A successful check permits the next round. The interval spaces rounds and the configured count bounds execution.","Poll a status a known number of times."]
  },
  "65": {
    pt: ["Antes de iniciar outra rodada, o exemplo verifica o tempo disponível. A repetição termina ao esgotar o orçamento ou o número de rodadas.","Quando uma série de verificações deve caber em uma janela de tempo."],
    en: ["Before another round starts, the example checks the available time. Repetition stops when time or rounds run out.","Fit a series of checks into a time window."]
  },
  "66": {
    pt: ["Cada falha recuperável dá lugar a outra tentativa até surgir um sucesso. Neste laboratório há um limite para evitar repetição sem fim.","Para esperar uma condição transitória se resolver em uma operação segura de repetir."],
    en: ["Recoverable failures lead to another try until a success arrives. The lab caps attempts to avoid an endless loop.","Wait for a temporary condition to clear when repeating the operation is safe."]
  },
  "67": {
    pt: ["Cada entrada é avaliada mesmo após uma falha recuperável. Ao final, os sucessos e os erros ficam em grupos separados.","Para importar os registros válidos e listar os que precisam de correção."],
    en: ["Each input is evaluated even after a recoverable failure. Successes and errors end up in separate groups.","Import valid records while listing the ones that need correction."]
  },
  "68": {
    pt: ["Todas as regras da senha são avaliadas. Uma senha fraca pode revelar vários erros na mesma execução.","Para mostrar ao usuário todas as correções necessárias de uma vez."],
    en: ["Every password rule is evaluated. A weak password can reveal several problems in one run.","Show users all necessary corrections at once."]
  },
  "69": {
    pt: ["A ação de limpeza fica registrada até o fim do escopo. Finalizar o programa com erro também aciona essa ação.","Para registrar a liberação assim que um recurso ficar disponível."],
    en: ["The cleanup action stays registered until the scope ends. Ending the program with an error triggers it too.","Register cleanup as soon as a resource becomes available."]
  },
  "70": {
    pt: ["Cada aquisição bem-sucedida registra a liberação correspondente. Ao sair do escopo, o último recurso aberto é o primeiro a fechar.","Para gerenciar recursos dependentes, como uma conexão e seu cursor."],
    en: ["Each successful acquisition registers its release. At scope exit the last resource opened closes first.","Manage dependent resources such as a connection and its cursor."]
  },
  "71": {
    pt: ["O escopo reúne as ações de limpeza e as executa ao terminar. Alterne entre sucesso, falha e interrupção para comparar a saída.","Quando várias tarefas compartilham recursos com o mesmo tempo de vida."],
    en: ["The scope gathers cleanup actions and runs them on exit. Compare success, failure and interruption.","Group tasks that share resources with the same lifetime."]
  },
  "72": {
    pt: ["Cada nova falha aumenta a pausa antes da próxima tentativa. A linha do tempo permite comparar essa espera com a repetição fixa.","Para reduzir a pressão sobre um serviço que está se recuperando."],
    en: ["Each new failure increases the wait before the next try. Compare the timeline against fixed delays.","Ease pressure on a service that is recovering."]
  },
  "73": {
    pt: ["Com duas tarefas em andamento, a primeira a terminar define o resultado, inclusive se falhar. Selecione a falha da primeira para comparar com race.","Quando a resposta mais rápida é decisiva mesmo se trouxer um erro."],
    en: ["With two tasks running, the first completion determines the result, even on failure. Make the first fail to compare with race.","Use the fastest response even when it reports an error."]
  },
  "74": {
    pt: ["Entre várias tarefas, a primeira conclusão encerra a disputa. Uma falha rápida pode impedir que um sucesso mais lento seja aproveitado.","Quando qualquer sinal de conclusão deve encerrar a espera do grupo."],
    en: ["The first completion among several tasks ends the race. A fast failure can prevent a slower success from being used.","End a group wait on any completion signal."]
  },
  "75": {
    pt: ["O intervalo vem antes da operação. O plano só começa quando a espera termina, e o tempo de execução vem depois.","Para adiar o início de uma tarefa agendada."],
    en: ["The delay comes before the operation. The plan starts after the wait, with its execution time still ahead.","Postpone the start of scheduled work."]
  },
  "76": {
    pt: ["Se a entrega chegar a tempo, seu valor é preservado. Se o relógio vencer, outro plano fornece o resultado.","Para devolver dados locais quando uma resposta remota demora demais."],
    en: ["An on-time delivery keeps its value. If the timer wins, another plan supplies the result.","Serve local data when a remote response takes too long."]
  },
  "77": {
    pt: ["O plano principal recebe as tentativas previstas. A alternativa entra apenas depois que as tentativas recuperáveis se esgotam.","Para consultar uma fonte secundária após insistir na principal."],
    en: ["The primary plan gets its configured attempts. The fallback takes over only after recoverable retries run out.","Try a secondary source after exhausting retries on the primary one."]
  },
  "80": {
    pt: ["O plano roda primeiro. Em caso de sucesso, o operador escolhido combina o valor com o operando e verifica erros aritméticos.","Para ajustar um preço depois que a consulta retornar um valor válido."],
    en: ["The plan runs first. On success, the selected operator combines the value with its operand and checks arithmetic errors.","Adjust a price once a lookup returns a valid value."]
  },
  "81": {
    pt: ["Uma falha recuperável recebe um novo código. O valor de sucesso e os defeitos atravessam a transformação intactos.","Para traduzir erros de uma biblioteca para os códigos usados pelo aplicativo."],
    en: ["A recoverable failure receives a replacement code. Success values and defects pass through intact.","Translate a library error into the codes used by your application."]
  },
  "82": {
    pt: ["O mesmo plano trata duas saídas. No sucesso, aplica o cálculo escolhido. Na falha recuperável, substitui o código de erro.","Para adaptar os dados e os erros de um serviço em um único ponto."],
    en: ["One plan handles two outcomes. It applies arithmetic on success and replaces the code on recoverable failure.","Adapt data and errors from a service in one place."]
  },
  "83": {
    pt: ["O plano ainda é executado, mas o valor de sucesso é trocado por uma constante. Uma falha continua sendo uma falha.","Para confirmar a conclusão de uma gravação com um valor conhecido."],
    en: ["The plan still runs, but a constant replaces its successful value. A failure remains a failure.","Acknowledge a completed write with a known value."]
  },
  "84": {
    pt: ["O plano executa a tarefa e substitui o valor de sucesso por zero. O status e os possíveis erros continuam disponíveis.","Quando só importa saber se uma operação terminou bem."],
    en: ["The task runs and its successful value becomes zero. Status and errors remain available.","Use when only successful completion matters."]
  },
  "85": {
    pt: ["O segundo plano começa apenas se o primeiro tiver sucesso. Altere o primeiro para falha e observe que o segundo não roda.","Para gravar dados somente depois de passar pela validação."],
    en: ["The second plan starts only after the first succeeds. Make the first fail to see the second skipped.","Write data only after validation succeeds."]
  },
  "86": {
    pt: ["O segundo plano roda após um sucesso. Se também funcionar, o valor original permanece. Se falhar, seu erro passa adiante.","Para registrar uma ação obrigatória sem trocar o resultado principal."],
    en: ["The second plan runs after success. If it succeeds, the first value survives. If it fails, its error propagates.","Record a required action while retaining the main result."]
  },
  "87": {
    pt: ["Uma falha recuperável aciona o segundo plano. Se ele funcionar, a falha original continua visível. Se falhar, o novo erro prevalece.","Para registrar uma falha de negócio antes de encaminhá-la."],
    en: ["A recoverable failure starts the second plan. Success preserves the original failure, while a new error takes precedence.","Record a business failure before passing it on."]
  },
  "88": {
    pt: ["Apenas um defeito dispara o diagnóstico. Se o diagnóstico funcionar, o defeito original continua no resultado.","Para coletar contexto de uma falha interna sem transformá-la em sucesso."],
    en: ["Only a defect triggers diagnostics. Successful diagnostics preserve the original defect.","Collect context about an internal failure without converting it into success."]
  },
  "89": {
    pt: ["O observador roda tanto em falhas recuperáveis quanto em defeitos. Se o observador tiver sucesso, a causa original permanece.","Para registrar os dois tipos de erro no mesmo ponto do programa."],
    en: ["The observer runs for recoverable failures and defects alike. A successful observer leaves the original cause intact.","Report both kinds of errors at one boundary."]
  },
  "90": {
    pt: ["O código da falha vira um valor de sucesso. Um valor de sucesso vira código de erro, com zero convertido em −1. Defeitos permanecem.","Para testar qual falha uma operação deve produzir."],
    en: ["A failure code becomes a success value. A success value becomes an error code, with zero converted to −1. Defects remain.","Test which failure an operation is expected to produce."]
  },
  "91": {
    pt: ["Sucesso e falha recuperável viram sucesso com valor zero. Um defeito ou erro de limpeza ainda interrompe o fluxo.","Para uma tarefa opcional cuja falha comum não impede o trabalho principal."],
    en: ["Success and recoverable failure become success with value zero. A defect or cleanup error still stops the chain.","Run optional work whose ordinary failure can be tolerated."]
  },
  "92": {
    pt: ["O plano descarta até defeitos e devolve sucesso com zero. Erros de liberação continuam visíveis.","Somente para ações dispensáveis cujas falhas já foram observadas em outro lugar."],
    en: ["The plan discards even defects and returns success with zero. Cleanup errors remain visible.","Use only for disposable work whose failures have already been recorded elsewhere."]
  },
  "93": {
    pt: ["Um erro recuperável vira defeito com o mesmo código. Tratadores de falhas comuns deixam de alcançá-lo.","Quando a falha indica uma condição que deveria ser impossível naquele ponto."],
    en: ["A recoverable error becomes a defect with the same code. Ordinary handlers can no longer recover it.","Use when a failure indicates a condition that should be impossible at this point."]
  },
  "94": {
    pt: ["Uma falha comum é substituída por um sucesso com valor fixo. Sucessos anteriores e defeitos são preservados.","Quando existe um padrão seguro, como zero para uma contagem opcional."],
    en: ["A fixed successful value replaces an ordinary failure. Existing successes and defects are preserved.","Supply a safe default such as zero for an optional count."]
  },
  "95": {
    pt: ["O código da falha é comparado ao código escolhido. Somente uma falha recuperável correspondente inicia o plano alternativo.","Para recuperar um item ausente sem ocultar um erro de permissão."],
    en: ["The failure code is compared with the selected code. Only a matching recoverable failure starts the fallback plan.","Recover a missing item while leaving permission errors visible."]
  },
  "96": {
    pt: ["O segundo plano roda apenas quando o primeiro sinaliza um defeito. Uma falha recuperável segue sem alteração.","Para isolar uma falha interna conhecida em uma fronteira de execução."],
    en: ["The second plan runs only if the first signals a defect. Recoverable failures pass through unchanged.","Isolate a known internal defect at an execution boundary."]
  },
  "97": {
    pt: ["Falha comum e defeito podem iniciar a mesma recuperação. Um erro de liberação continua impedindo a troca do resultado.","Quando uma operação isolada tem uma alternativa segura para ambas as causas."],
    en: ["An ordinary failure or a defect can start the same recovery. A cleanup error still prevents replacement.","Provide a safe fallback for either cause in an isolated operation."]
  },
  "98": {
    pt: ["O primeiro plano escolhe um de dois caminhos. Uma falha recuperável inicia o tratador de erro e um sucesso inicia o outro plano. Defeitos passam direto.","Quando tanto o sucesso quanto a falha exigem outra ação."],
    en: ["The first plan selects one of two paths. Recoverable failure runs the error handler and success runs the other plan. Defects pass through.","Handle success and failure with different follow-up actions."]
  },
  "99": {
    pt: ["O caminho de erro também recebe defeitos. O caminho de sucesso roda só quando o plano termina bem. Uma falha de limpeza é preservada.","Para definir uma resposta final para cada tipo de saída de uma tarefa isolada."],
    en: ["The error path also handles defects. The success path runs only after a clean result. Cleanup failures survive.","Choose a final response for each outcome of an isolated task."]
  },
  "100": {
    pt: ["Depois de um sucesso, o valor é comparado ao mínimo. Abaixo dele, o plano devolve o código de falha escolhido.","Para rejeitar uma quantidade insuficiente antes de reservar estoque."],
    en: ["After success the value is checked against a minimum. A lower value produces the selected failure code.","Reject an insufficient quantity before reserving stock."]
  },
  "101": {
    pt: ["Quando o valor de sucesso fica abaixo do mínimo, entra o plano alternativo. Uma falha anterior continua sendo propagada.","Para buscar outra fonte se a primeira leitura não tiver qualidade suficiente."],
    en: ["A successful value below the minimum starts the fallback plan. An earlier failure still propagates.","Try a second source when the first reading falls short of a quality threshold."]
  },
  "102": {
    pt: ["Dois planos precisam ter sucesso. O operador aritmético combina os dois valores e pode sinalizar um erro de cálculo.","Para somar preço e frete quando cada um vem de uma consulta diferente."],
    en: ["Two plans must succeed. An arithmetic operator combines their values and can report a calculation error.","Add price and shipping when they come from separate lookups."]
  },
  "103": {
    pt: ["O plano converte sucesso em 1 e falha recuperável em 0. Defeitos continuam visíveis em vez de virar um indicador comum.","Quando basta saber se uma verificação passou."],
    en: ["The plan turns success into 1 and recoverable failure into 0. Defects remain visible rather than becoming an ordinary flag.","Check whether a validation passed when its actual value is unnecessary."]
  },
  "104": {
    pt: ["O indicador vale 1 para uma falha recuperável e 0 para sucesso. Um defeito continua sendo propagado.","Para contar rejeições esperadas sem confundi-las com erros internos."],
    en: ["The flag is 1 for recoverable failure and 0 for success. A defect still propagates.","Count expected rejections separately from internal errors."]
  },
  "105": {
    pt: ["Uma falha ou defeito aciona o plano de limpeza. Se essa limpeza também falhar, o código fica separado da causa original.","Para desfazer uma reserva somente quando o trabalho principal falhar."],
    en: ["A failure or defect starts cleanup. A cleanup failure gets a separate code alongside the original cause.","Undo a reservation only if the main operation fails."]
  },
  "106": {
    pt: ["O finalizador roda apenas para a falha recuperável com o código indicado. Os demais resultados passam sem executar a limpeza extra.","Para remover dados temporários de um erro específico."],
    en: ["The finalizer runs only for a recoverable failure with the specified code. Other outcomes skip the extra cleanup.","Remove temporary data associated with a particular error."]
  },
  "107": {
    pt: ["O segundo plano é executado ao sair, qualquer que seja a conclusão. O status da limpeza pode ser inspecionado separadamente.","Para encerrar uma medição tanto em sucesso quanto em erro."],
    en: ["The second plan runs on every exit. Its cleanup status can be inspected separately.","Finish a measurement on both successful and failed exits."]
  },
  "108": {
    pt: ["O status final é comparado ao código informado, inclusive zero. O finalizador só roda se os dois coincidirem.","Para confirmar uma ação pendente somente após a saída esperada."],
    en: ["The final status is compared with the supplied code, including zero. Only a match runs the finalizer.","Confirm pending work only after the expected exit."]
  },
  "109": {
    pt: ["O código de cancelamento −10 ativa a limpeza. Com outro código, o plano retorna a saída original sem essa etapa.","Para remover uma tarefa da fila quando o usuário cancela a operação."],
    en: ["Cancellation code −10 activates cleanup. Other codes return the original outcome without this step.","Remove a queued job when the user cancels the operation."]
  },
  "110": {
    pt: ["O plano de limpeza roda uma vez ao final, mesmo após um defeito. Uma falha nessa etapa é registrada junto com a saída original.","Para garantir a liberação de um recurso já adquirido."],
    en: ["Cleanup runs once at the end, even after a defect. A failure there is recorded alongside the original outcome.","Ensure that an already acquired resource is released."]
  },
  "111": {
    pt: ["A aquisição vem primeiro. Se falhar, nem o uso nem a liberação começam. Se funcionar, a liberação roda mesmo que o uso falhe.","Para abrir, usar e fechar um recurso em uma única operação."],
    en: ["Acquisition comes first. Failure skips both use and release. After acquisition, release runs even if use fails.","Open, use and close a resource in one operation."]
  },
  "112": {
    pt: ["Condição zero pula o plano e produz sucesso com zero. Qualquer outro valor permite a execução normal.","Para executar uma etapa opcional apenas quando uma opção está ativa."],
    en: ["A zero condition skips the plan and succeeds with zero. Any other value runs it normally.","Run an optional step only when its setting is enabled."]
  },
  "113": {
    pt: ["Um indicador separado informa se o dado existe. Com presença, até o valor zero é válido. Sem ela, o plano usa o código de ausência.","Quando zero é um valor legítimo e precisa ser distinguido de um dado ausente."],
    en: ["A separate flag records presence. Even zero is valid when present. Absence produces the configured missing-value code.","Distinguish a legitimate zero from a missing value."]
  },
  "114": {
    pt: ["O código e o valor são convertidos em um resultado de efeito. Zero indica sucesso e qualquer outro código preserva a falha.","Para incorporar uma resposta já calculada a um fluxo de efeitos."],
    en: ["The code and value become an effect result. Zero signals success and any other code preserves failure.","Bring an already computed response into an effect workflow."]
  },
  "115": {
    pt: ["O mesmo plano roda de zero a 64 vezes. A primeira falha encerra a sequência. Se tudo funcionar, o valor final indica quantas execuções terminaram.","Para repetir uma tarefa fixa sem acumular os resultados individuais."],
    en: ["The same plan runs zero to 64 times. A first failure ends the sequence. On success the value counts completed runs.","Repeat a fixed task without collecting individual results."]
  },
  "116": {
    pt: ["O valor inicial vem do plano. Cada rodada aplica o operador ao resultado anterior e ao operando, com até 64 atualizações.","Para simular um saldo que recebe o mesmo ajuste a cada período."],
    en: ["The plan supplies a starting value. Each round applies the operator to the previous result and the operand, for up to 64 updates.","Model a balance that receives the same adjustment each period."]
  },
  "117": {
    pt: ["A execução síncrona exige um plano puro. Se o plano exigir uma tarefa assíncrona, esse executor sinaliza um defeito.","Quando o resultado local precisa estar disponível antes da próxima instrução."],
    en: ["Synchronous execution requires a pure plan. Work requiring an asynchronous task produces a defect in this runner.","Obtain a local result before the next instruction."]
  },
  "118": {
    pt: ["Os planos são tentados um por vez, até três neste exemplo. Só uma falha recuperável permite seguir para a próxima alternativa.","Quando há uma ordem de preferência entre fontes e você quer evitar consultas desnecessárias."],
    en: ["Plans are tried one at a time, up to three here. Only a recoverable failure permits the next alternative.","Respect source priority while avoiding unnecessary requests."]
  },
  "119": {
    pt: ["O valor inicial é combinado primeiro com a entrada esquerda e depois com a direita. Use subtração para observar a ordem.","Para acumular vários ajustes sobre um total inicial."],
    en: ["The starting value combines first with the left input and then with the right one. Use subtraction to see the order.","Apply several adjustments to a running total."]
  },
  "120": {
    pt: ["A primeira leitura que alcança o mínimo é devolvida. A segunda só é considerada se necessário. Se nenhuma passar, o resultado é uma falha.","Para escolher a primeira opção aceitável em uma lista ordenada."],
    en: ["The first reading reaching the minimum wins. The second is considered only if needed. If neither qualifies, the result fails.","Choose the first acceptable item from an ordered list."]
  },
  "121": {
    pt: ["O mínimo é verificado antes da transformação. Um valor insuficiente produz −1 e um valor válido segue para o cálculo.","Para aplicar uma conversão somente a leituras válidas."],
    en: ["The threshold is checked before transformation. A low value produces −1 and an accepted value enters the calculation.","Convert only readings that meet a minimum."]
  },
  "122": {
    pt: ["Um valor abaixo do limite aciona o plano alternativo. Os demais valores seguem para a transformação aritmética.","Para substituir leituras fracas por uma consulta de reserva."],
    en: ["A below-threshold value triggers a fallback plan. Other values proceed to the arithmetic transformation.","Replace weak readings with a backup lookup."]
  },
  "123": {
    pt: ["O plano transforma o valor se ele atingir o mínimo. Caso contrário, retorna o código de ausência escolhido para essa verificação.","Quando o chamador precisa distinguir dados insuficientes de uma falha de cálculo."],
    en: ["The plan transforms values meeting the threshold. Otherwise it returns the chosen missing-value code.","Distinguish insufficient data from a calculation error."]
  },
  "124": {
    pt: ["O tratador compara o status da falha ou defeito com o código selecionado. As demais causas permanecem visíveis.","Para recuperar uma causa conhecida sem capturar indiscriminadamente outros erros."],
    en: ["The handler compares a failure or defect status with the selected code. Other causes remain visible.","Recover a known cause without catching unrelated errors."]
  },
  "125": {
    pt: ["A operação produz a falha −10 que representa interrupção no Mikasa. Isso permite observar o caminho de cancelamento sem iniciar uma tarefa externa.","Para testar como um fluxo reage a uma interrupção."],
    en: ["This operation produces failure −10, the Mikasa interruption status. It exposes the cancellation path without starting an external task.","Test how a workflow responds to interruption."]
  },
  "126": {
    pt: ["A etiqueta numérica escolhe qual falha observar. Se o diagnóstico tiver sucesso, a falha original continua no fluxo.","Para registrar um tipo específico de erro sem recuperá-lo."],
    en: ["A numeric tag selects which failure to observe. A successful diagnostic leaves the original failure in the chain.","Report one type of error without recovering it."]
  },
  "127": {
    pt: ["A etiqueta representa o código da falha recuperável. Apenas a correspondência exata substitui essa falha pelo resultado do tratador.","Para tratar uma rejeição conhecida, como estoque insuficiente."],
    en: ["The tag represents a recoverable failure code. Only an exact match replaces that failure with the handler result.","Handle a specific rejection such as insufficient stock."]
  },
  "128": {
    pt: ["Duas etiquetas direcionam erros para planos diferentes. Um código fora dessas opções continua no fluxo original.","Para dar respostas distintas a dados ausentes e dados inválidos."],
    en: ["Two tags route failures to different plans. An unmatched code stays in the original flow.","Handle missing data differently from invalid data."]
  },
  "129": {
    pt: ["O plano alternativo só começa depois de uma falha recuperável. Com sucesso na primeira tentativa, o custo da alternativa é evitado.","Para consultar uma fonte mais cara somente quando a principal falhar."],
    en: ["The fallback plan starts only after a recoverable failure. A first success avoids the cost of the alternative.","Query a more expensive source only if the primary one fails."]
  },
  "130": {
    pt: ["A execução expõe o resultado completo, incluindo valor, status, defeito e erro de limpeza. Você pode inspecionar esses campos juntos.","Para diagnosticar por que uma operação terminou sem perder o contexto da liberação."],
    en: ["Execution exposes the full outcome including value, status, defect and cleanup error. You can inspect these fields together.","Diagnose why work ended while retaining cleanup context."]
  },
  "131": {
    pt: ["Um defeito sem erro de limpeza passa a ser uma falha recuperável com o código do defeito. O tratador comum pode então examiná-lo.","Para isolar uma operação e decidir explicitamente como tratar um defeito conhecido."],
    en: ["A defect without a cleanup error becomes a recoverable failure carrying the defect code. Ordinary handlers can then inspect it.","Isolate an operation and explicitly decide how to handle a known defect."]
  },
  "rt.values": {
    pt: ["A primeira opção está vazia. A segunda contém zero e o teste de presença devolve 1. Por isso o valor padrão n não entra em cena.","Para distinguir um saldo zerado de um saldo que ainda não foi consultado."],
    en: ["The first option is empty. The second contains zero and the presence check returns 1, so the default n stays unused.","Distinguish a zero balance from a balance that has not been fetched."]
  },
  "rt.suspend": {
    pt: ["O plano prepara a duplicação e a gravação de n. A primeira leitura encontra a referência vazia. Depois de executar, com n igual a 4 ela contém 8.","Para montar uma alteração de estado antes de decidir quando aplicá-la."],
    en: ["The plan prepares to double and store n. The first read finds an empty reference. After execution, n equal to 4 leaves 8 stored.","Prepare a state change before deciding when to apply it."]
  },
  "rt.nullable": {
    pt: ["A ausência gera uma falha específica. O tratador fornece n e o exemplo acompanha esse valor até a leitura final da opção.","Quando apenas a ausência de um campo deve acionar um padrão."],
    en: ["Absence produces a specific failure. The handler supplies n and the example follows it through the final option read.","Use a default only when a field is missing."]
  },
  "rt.callbacks": {
    pt: ["A resposta entra como dado do plano de retorno. Com n igual a 4, a operação recebe 4 e a função de retorno produz 5.","Para adaptar uma interface de callbacks a uma sequência de efeitos."],
    en: ["The reply becomes input to the callback plan. With n equal to 4, the operation receives 4 and its callback produces 5.","Adapt a callback interface to an effect sequence."]
  },
  "rt.compose": {
    pt: ["O primeiro plano fornece n e o segundo triplica a entrada. Com 4, a composição produz 12 e aplicar o segundo plano novamente produz 36.","Para encadear transformações que dependem da saída anterior."],
    en: ["The first plan supplies n and the second triples its input. With 4 the composition yields 12 and applying the second plan again yields 36.","Chain transformations that depend on previous outputs."]
  },
  "rt.eager": {
    pt: ["Cada transformação atua imediatamente sobre o resultado atual. O exemplo dobra n, soma um e depois mostra como traduzir e recuperar um erro.","Para transformar dados que já chegaram sem construir outro plano."],
    en: ["Each transformation acts immediately on the current result. The example doubles n, adds one, then translates and recovers an error.","Transform data already in hand without building another plan."]
  },
  "rt.bindings": {
    pt: ["Os valores intermediários recebem chaves distintas. A consulta da chave 2 recupera n mais 10 mesmo depois de gravar a chave 3.","Quando uma etapa posterior precisa de um cálculo anterior pelo nome ou identificador."],
    en: ["Intermediate values receive distinct keys. Reading key 2 recovers n plus 10 even after writing key 3.","Retrieve an earlier calculation by identifier later in a workflow."]
  },
  "rt.types": {
    pt: ["A primeira conversão expõe o código −7 como dado. A segunda representa um sucesso como opção e permite verificar a presença do valor.","Para escolher entre examinar o erro exato e verificar apenas a existência de um dado."],
    en: ["The first conversion exposes code −7 as data. The second represents success as an option and checks for presence.","Choose between inspecting an exact error and checking only for presence."]
  },
  "rt.zip": {
    pt: ["Dois planos fornecem n e 42. O exemplo consulta o índice 1 antes do 0 para mostrar que cada valor conserva sua posição.","Para juntar dados relacionados e consultá-los depois em qualquer ordem."],
    en: ["Two plans supply n and 42. The example reads index 1 before 0 to show that each value keeps its position.","Pair related data for access in either order."]
  },
  "rt.flatten": {
    pt: ["O sucesso contém o identificador de outro plano. A operação usa esse identificador para executar o plano interno e obter n mais um.","Para consumir diretamente a saída de uma etapa que escolhe outro plano."],
    en: ["The successful value identifies another plan. Flatten runs that inner plan and returns n plus one.","Consume the final output of a step that selects another plan."]
  },
  "rt.fn": {
    pt: ["As versões com e sem rastreamento aplicam o mesmo incremento a n. A chamada imediata usa o resultado atual e soma mais um.","Para comparar a instrumentação de uma função sem mudar seu cálculo."],
    en: ["Traced and untraced calls apply the same increment to n. The eager call uses the current result and adds one again.","Compare instrumentation choices while keeping a function’s calculation fixed."]
  },
  "rt.errors": {
    pt: ["O primeiro filtro aceita a falha −7 dentro da faixa escolhida. O segundo também examina um defeito −5 pelo filtro de causa.","Quando só determinados códigos devem entrar no tratamento local."],
    en: ["The first filter accepts failure −7 in its selected range. The cause filter also examines defect −5.","Handle only selected codes locally."]
  },
  "rt.reasons": {
    pt: ["Duas falhas têm o mesmo código externo e motivos diferentes. O tratador compara o motivo para escolher qual delas recuperar.","Quando um mesmo erro público pode ter várias causas internas."],
    en: ["Two failures share an outer code but have different reasons. A handler checks the reason to decide which to recover.","Distinguish internal causes behind a single public error."]
  },
  "rt.unwrap": {
    pt: ["A etiqueta externa identifica o erro −7. Ao extraí-lo, a causa interna −12 fica disponível para o próximo tratador.","Para investigar uma falha encapsulada antes de decidir a recuperação."],
    en: ["The outer tag identifies error −7. Unwrapping it exposes inner cause −12 to the next handler.","Inspect a wrapped failure before choosing recovery."]
  },
  "rt.match": {
    pt: ["A primeira escolha trata uma falha comum. A segunda leva em conta a causa e por isso também responde ao defeito de mesmo código.","Para produzir uma resposta imediata conforme a forma de encerramento."],
    en: ["The first choice handles an ordinary failure. The second inspects the cause and can also handle a defect with the same code.","Produce an immediate response based on how an operation ended."]
  },
  "rt.handlers": {
    pt: ["Os dois caminhos são planos executáveis. A falha seleciona um deles e a variante que examina a causa também consegue tratar defeitos.","Quando reagir ao erro exige executar outra tarefa."],
    en: ["Both branches are executable plans. Failure selects one of them and the cause-aware variant also handles defects.","Use when responding to an error requires running another task."]
  },
  "rt.tap": {
    pt: ["O código −6 satisfaz tanto a comparação direta quanto o filtro por faixa. Os dois registros são gravados e a falha original continua no fluxo.","Para auditar uma causa antes de entregá-la ao tratador responsável."],
    en: ["Code −6 matches both a direct comparison and a range filter. Both records are written and the original failure continues.","Audit a cause before passing it to the responsible handler."]
  },
  "rt.recover": {
    pt: ["A inversão torna o código −7 um valor legível. Depois, um plano separado falha e usa n como valor de recuperação ao rodar.","Para comparar a inspeção do erro com a recuperação durante a execução."],
    en: ["Flipping turns code −7 into a readable value. A separate failing plan then recovers with n when run.","Compare inspecting an error with recovering at execution time."]
  },
  "rt.conditions": {
    pt: ["O limite 3 decide se o plano de duplicação recebe n. Teste 2 e 4 para comparar a alternativa zero com o valor transformado.","Para processar somente entradas que atingem um mínimo."],
    en: ["Threshold 3 decides whether n reaches the doubling plan. Try 2 and 4 to compare the zero fallback with the transformed value.","Process only inputs that meet a minimum."]
  },
  "rt.filters": {
    pt: ["O erro −8 pertence às duas faixas configuradas. Os observadores de erro e saída registram eventos sem apagar a falha.","Para acompanhar grupos de erros sem registrar todas as operações."],
    en: ["Error −8 falls in both configured ranges. Error and exit observers record events without erasing the failure.","Monitor groups of errors without logging every operation."]
  },
  "rt.partition": {
    pt: ["O fluxo começa em n e contém seis leituras. Com n igual a 4, o filtro mantém 5 a 9 e a soma resulta em 35.","Para calcular totais ignorando leituras abaixo de um limite."],
    en: ["The stream starts at n and contains six readings. With n equal to 4 the filter keeps 5 through 9, totaling 35.","Calculate totals while excluding readings below a threshold."]
  },
  "rt.selection": {
    pt: ["O primeiro acesso lê a cabeça do fluxo. A busca seguinte procura a primeira leitura que atinge 5, que pode estar em outra posição.","Para localizar o primeiro dado aceitável sem confundi-lo com o primeiro recebido."],
    en: ["The first read takes the stream head. The search then finds the first reading reaching 5, which may be elsewhere.","Locate the first acceptable reading rather than simply taking the first arrival."]
  },
  "rt.schema": {
    pt: ["O esquema aceita inteiros de 1 a 10. Compare n igual a 4 e 11 para ver a diferença entre converter um valor válido e tratar uma rejeição.","Para verificar dados de entrada e saída com a mesma regra."],
    en: ["The schema accepts integers from 1 to 10. Try n equal to 4 and 11 to compare valid conversion with rejection handling.","Apply the same validation rule to incoming and outgoing data."]
  },
  "rt.cause": {
    pt: ["O plano fornece −7 durante a execução. Esse valor alimenta primeiro uma falha simples e depois uma causa tratada pela variante mais ampla.","Quando o motivo do erro depende de um cálculo adiado."],
    en: ["The plan supplies −7 at execution time. It feeds an ordinary failure first and then a cause handled by the broader variant.","Use when the reason for failure depends on deferred work."]
  },
  "rt.race": {
    pt: ["O exemplo compara n com o limite 10. O resultado opcional indica se o valor chegou a tempo e fornece zero na ausência.","Quando um atraso pode ser tratado como dado ausente."],
    en: ["The example compares n against a limit of 10. An option reports whether the value arrived in time and supplies zero if absent.","Treat a late result as missing data."]
  },
  "rt.retry": {
    pt: ["O primeiro plano falha com −7. A estratégia passa ao segundo plano, que fornece n em vez de repetir a mesma operação.","Para trocar de estratégia após a falha da primeira fonte."],
    en: ["The first plan fails with −7. The strategy switches to a second plan supplying n instead of repeating the same operation.","Switch strategies after the first source fails."]
  },
  "rt.loops": {
    pt: ["O plano acrescenta uma entrada ao registro por execução. As três repetições podem ser conferidas pelo contador de eventos.","Para executar a mesma ação um número conhecido de vezes e conferir seus efeitos."],
    en: ["The plan adds one log entry per run. The event count confirms all three repetitions.","Run an action a known number of times and verify its effects."]
  },
  "rt.repeat": {
    pt: ["O plano falha com −8 durante a repetição. O tratador fornece n para encerrar o fluxo com um valor utilizável.","Para preservar um valor conhecido se uma atualização periódica falhar."],
    en: ["The repeating plan fails with −8. Its handler supplies n so the workflow ends with a usable value.","Keep a known value when a periodic refresh fails."]
  },
  "rt.schedule": {
    pt: ["O agendamento define o início e o intervalo. O plano soma n a cada rodada e o relógio lógico permite conferir o tempo acumulado.","Para testar uma rotina periódica sem esperar pelo relógio real."],
    en: ["The schedule sets the start and spacing. The plan adds n each round and the logical clock shows elapsed time.","Test periodic work without waiting for wall time."]
  },
  "rt.ttl": {
    pt: ["Com n igual a 4, a referência muda para 5, mas a segunda leitura ainda devolve 4. Após avançar o relógio em 10, o cache busca 5.","Para reutilizar uma resposta durante um período de validade conhecido."],
    en: ["With n equal to 4 the reference changes to 5, but the second read still yields 4. Advancing the clock by 10 refreshes the cache to 5.","Reuse an answer during a known validity period."]
  },
  "rt.cache": {
    pt: ["A segunda chamada encontra o valor da primeira. A invalidação remove a entrada e o contador conserva o histórico de acertos.","Para descartar um cálculo salvo assim que um dado de origem mudar."],
    en: ["The second call finds the first value. Invalidation removes the entry while the hit counter retains its history.","Discard a saved calculation as soon as its source changes."]
  },
  "rt.clock": {
    pt: ["A execução mede o tempo lógico e cede a vez a outras tarefas. A pausa adicional de duas unidades aparece na leitura final.","Para conferir a ordem e duração de tarefas em testes determinísticos."],
    en: ["Execution measures logical time and yields to other tasks. The final reading includes the additional two time units.","Check task order and duration in deterministic tests."]
  },
  "rt.budget": {
    pt: ["O laço registra uma entrada por rodada. Depois de três, o limite interrompe a execução com −11 e o contador confirma o trabalho realizado.","Para testar uma rotina contínua sob um limite de segurança."],
    en: ["The loop records one entry per round. After three, the budget stops execution with −11 and the counter confirms completed work.","Test a continuous routine under a safety limit."]
  },
  "rt.pending": {
    pt: ["Avançar o relógio não resolve uma tarefa criada com never. A primeira consulta mostra pendência e a segunda mostra cancelamento após a interrupção.","Para testar separadamente os caminhos de espera e cancelamento."],
    en: ["Advancing the clock cannot resolve a never-ending task. The first check reports pending work and the second reports cancellation after interruption.","Test waiting and cancellation paths separately."]
  },
  "rt.clockWith": {
    pt: ["O relógio avança n unidades e sua leitura alimenta o plano. O incremento de uma unidade produz 5 quando n vale 4.","Quando o cálculo depende do horário e você precisa controlar o relógio nos testes."],
    en: ["The clock advances n units and its reading feeds the plan. A one-unit increment produces 5 for n equal to 4.","Control the clock when testing time-dependent calculations."]
  },
  "rt.fork": {
    pt: ["O exemplo inicia uma tarefa filha e outra independente. A espera pelos filhos cobre a primeira. A segunda é consultada pelo próprio identificador.","Quando parte do trabalho precisa terminar com o pai e outra parte tem vida independente."],
    en: ["One child and one detached task start. Waiting for children covers the first. The second is joined by its own identifier.","Separate parent-bound work from independently managed tasks."]
  },
  "rt.cancel": {
    pt: ["O filho agenda uma gravação. A interrupção chega antes dela, o sinal de cancelamento é ativado e a espera devolve −10.","Para interromper trabalho obsoleto antes de alterar o estado."],
    en: ["The child schedules a write. Interruption arrives first, sets the abort signal and makes the join return −10.","Stop obsolete work before it changes state."]
  },
  "rt.masks": {
    pt: ["O filho nasce protegido contra interrupções. Restaurar a política do pai preserva a proteção do filho, que termina e entrega n.","Para proteger uma etapa crítica contra cancelamentos no meio da operação."],
    en: ["The child starts protected against interruption. Restoring the parent policy preserves the child’s protection, allowing it to return n.","Protect a critical step from cancellation midway through the operation."]
  },
  "rt.interrupt": {
    pt: ["Uma janela temporária permite interromper o filho. Mesmo após restaurar a proteção do pai, o filho aceita o cancelamento e devolve −10.","Para permitir que uma espera demorada seja cancelada dentro de uma região protegida."],
    en: ["A temporary window makes the child interruptible. Even after the parent restores protection, the child accepts cancellation and returns −10.","Allow a long wait to be cancelled inside a protected region."]
  },
  "rt.state": {
    pt: ["A transação grava 42 em uma cópia privada. A leitura externa ainda vê n até a confirmação, quando passa a ver 42.","Para tornar uma atualização visível apenas quando ela estiver completa."],
    en: ["The transaction writes 42 to a private copy. An outside read still sees n until commit, then sees 42.","Expose an update only when it is complete."]
  },
  "rt.conflict": {
    pt: ["Outra gravação muda a referência antes da confirmação. O conflito −12 força uma nova leitura e a reversão preserva a alteração concorrente.","Para evitar sobrescrever uma atualização feita por outra tarefa."],
    en: ["Another write changes the reference before commit. Conflict −12 prompts a fresh read and rollback preserves the concurrent update.","Avoid overwriting another task’s update."]
  },
  "rt.compare": {
    pt: ["A troca para 42 só ocorre se a referência ainda contiver o valor esperado. O indicador informa se a troca aconteceu.","Para atualizar um valor compartilhado sem perder uma mudança concorrente."],
    en: ["The swap to 42 occurs only if the reference still contains the expected value. The flag reports whether it happened.","Update a shared value without losing a concurrent change."]
  },
  "rt.stream": {
    pt: ["O fluxo produz três números consecutivos e dobra cada um antes de preencher a fila. Com 4, as retiradas devolvem 8, 10 e 12.","Para entregar dados transformados a um consumidor na ordem de produção."],
    en: ["The stream doubles three consecutive numbers before filling a queue. Starting at 4, the reads yield 8, 10 and 12.","Deliver transformed data to a consumer in production order."]
  },
  "rt.slice": {
    pt: ["A primeira leitura é descartada. O corte seguinte conserva duas e o índice passa a contar a partir desse novo começo.","Para pular um cabeçalho e trabalhar com uma janela de dados."],
    en: ["The first reading is dropped. The next slice keeps two and indexing starts at the new beginning.","Skip a header and work with a window of data."]
  },
  "rt.capacity": {
    pt: ["A fila tem uma vaga. A segunda inserção falha com −11 enquanto a primeira aguarda consumo. O exemplo retira o dado e encerra a fila.","Para limitar o trabalho pendente quando a produção supera o consumo."],
    en: ["The queue has one slot. A second offer fails with −11 while the first item waits. The example takes it and closes the queue.","Bound pending work when producers outpace consumers."]
  },
  "rt.deferred": {
    pt: ["A primeira espera encontra uma resposta pendente. Resolver com n fixa a resposta e uma rejeição posterior é recusada. A leitura final mantém n.","Quando muitos consumidores aguardam uma decisão que só pode acontecer uma vez."],
    en: ["The first wait finds a pending response. Resolving with n fixes the answer and a later rejection is refused. The final read keeps n.","Let many consumers await a decision that can happen only once."]
  },
  "rt.semaphore": {
    pt: ["A primeira aquisição ocupa as duas permissões. Outro pedido precisa esperar até a devolução, quando uma nova aquisição se torna possível.","Para limitar quantas operações acessam um recurso ao mesmo tempo."],
    en: ["The first acquisition holds both permits. Another request must wait until release makes a new acquisition possible.","Limit how many operations access a resource at once."]
  },
  "rt.pubsub": {
    pt: ["Os dois assinantes recebem a mesma publicação. O primeiro lê o dado e sai, enquanto a mensagem do segundo continua disponível.","Para distribuir uma atualização a consumidores independentes."],
    en: ["Both subscribers receive the same publication. The first reads it and unsubscribes while the second still has its message.","Broadcast an update to independent consumers."]
  },
  "rt.atomic": {
    pt: ["A gravação acontece dentro de uma transação. Quando o plano falha com −7, a alteração é desfeita e a referência volta a mostrar n.","Para agrupar alterações que devem ser confirmadas ou desfeitas em conjunto."],
    en: ["The write happens inside a transaction. Failure −7 rolls it back and the reference still reads n.","Group changes that must commit or roll back together."]
  },
  "rt.release": {
    pt: ["O escopo registra duas limpezas. Ao fechar, o registro mostra 42 antes de n, a ordem inversa à do cadastro.","Para liberar primeiro um recurso que depende de outro ainda aberto."],
    en: ["The scope registers two cleanups. Closing logs 42 before n, reversing registration order.","Release a dependent resource while its prerequisite is still available."]
  },
  "rt.disposable": {
    pt: ["Ao obter o recurso, o escopo também recebe sua ação de descarte. O fechamento executa a ação e o contador confirma uma liberação.","Quando o próprio recurso já vem acompanhado de uma rotina de descarte."],
    en: ["Acquiring the resource also registers its disposal action with the scope. Closing runs it and the counter confirms one release.","Manage a resource that already supplies its disposal routine."]
  },
  "rt.finalizers": {
    pt: ["A aquisição e a liberação são planos separados. O escopo liga os dois e executa uma única liberação ao fechar.","Para vincular um recurso adquirido a um encerramento previsível."],
    en: ["Acquisition and release are separate plans. The scope links them and runs one release on close.","Tie an acquired resource to a predictable shutdown."]
  },
  "rt.scope": {
    pt: ["As tarefas ficam associadas ao escopo. Fechá-lo interrompe o trabalho pendente e a consulta ao filho mostra o cancelamento.","Para encerrar tarefas auxiliares junto com a operação que as criou."],
    en: ["Tasks belong to the scope. Closing interrupts pending work and joining the child reports cancellation.","Stop helper tasks when their owning operation ends."]
  },
  "rt.local": {
    pt: ["Dentro do escopo, o valor do serviço aumenta em dois. Ao sair, o serviço volta a fornecer o valor original n.","Para testar uma configuração temporária sem afetar o restante do programa."],
    en: ["Inside the scope, the service value increases by two. Exiting restores the original n.","Test a temporary configuration without affecting the rest of the program."]
  },
  "rt.services": {
    pt: ["Uma camada transforma a entrada em um serviço. Com n igual a 4, a camada calcula 8 e esse é o valor que a consulta recebe.","Para separar a construção de uma dependência das operações que a usam."],
    en: ["A layer turns input into a service. For n equal to 4 it computes 8, which the service lookup receives.","Separate dependency construction from operations that use it."]
  },
  "rt.context": {
    pt: ["O exemplo salva o ambiente, altera o serviço e reinstala o ambiente salvo. A leitura final recupera n.","Para restaurar dependências após uma execução isolada."],
    en: ["The example saves the environment, updates a service and reinstalls the snapshot. The final read returns n.","Restore dependencies after an isolated run."]
  },
  "rt.merge": {
    pt: ["Uma cópia do contexto recebe uma atualização e depois é fornecida ao plano. A consulta opcional revela o valor disponível no ambiente combinado.","Para acrescentar uma configuração local a um conjunto de serviços existente."],
    en: ["A context copy receives an update and is then provided to the plan. An optional lookup reveals the value in the combined environment.","Add local configuration to an existing set of services."]
  },
  "rt.plan": {
    pt: ["O primeiro plano produz o serviço de forma adiada. O segundo o consulta dentro do escopo e devolve o valor fornecido.","Quando inicializar uma dependência também exige executar um efeito."],
    en: ["The first plan produces the service lazily. A second plan looks it up within the scope and returns its value.","Initialize a dependency that itself requires running an effect."]
  },
  "rt.inject": {
    pt: ["O serviço fornece n como entrada ao plano. A transformação soma uma unidade e devolve 5 quando n vale 4.","Para trocar a origem de uma configuração sem alterar a lógica que a consome."],
    en: ["The service supplies n to the plan. Its transformation adds one and yields 5 for n equal to 4.","Change the source of configuration without modifying the logic that uses it."]
  },
  "rt.resolver": {
    pt: ["As duas primeiras consultas compartilham chave e plano, então reutilizam o resultado. A chamada direta volta a executar o trabalho e o registro termina com duas entradas.","Para evitar consultas duplicadas durante a mesma operação."],
    en: ["The first two requests share a key and plan, so they reuse the result. The direct call runs the work again and the log ends with two entries.","Avoid duplicate lookups during the same operation."]
  },
  "rt.exit": {
    pt: ["O plano de encerramento recebe o status −7 como entrada e o registra. A falha que motivou a limpeza continua no resultado.","Para registrar o motivo de encerramento de uma tarefa."],
    en: ["The exit plan receives status −7 as input and records it. The failure that prompted cleanup remains in the result.","Record why a task ended."]
  },
  "rt.sync": {
    pt: ["A execução síncrona permite consultar o valor ou o status de saída. As variantes com serviço fornecem a dependência ao plano durante a chamada.","Para escolher entre consumir o dado calculado e verificar se a execução terminou bem."],
    en: ["Synchronous execution can report a value or an exit status. Service-aware variants supply the dependency during the call.","Choose between consuming a computed value and checking successful completion."]
  },
  "rt.promises": {
    pt: ["As variantes agendadas devolvem o status ou o valor do plano. Compare a execução com serviço, que recebe n, com a execução sem essa entrada.","Para verificar o resultado de trabalho agendado com dependências explícitas."],
    en: ["Scheduled variants return either status or plan value. Compare the service-aware run receiving n with the run without that input.","Inspect scheduled work with explicit dependencies."]
  },
  "rt.runners": {
    pt: ["As duas execuções devolvem identificadores de fibras. Uma consulta posterior recupera a saída de cada tarefa, inclusive a que recebeu o serviço.","Para iniciar trabalhos separados e acompanhar seus resultados individualmente."],
    en: ["Both runs return fiber identifiers. A later lookup retrieves each result, including the one supplied with a service.","Start separate jobs and monitor each result individually."]
  },
  "rt.handler": {
    pt: ["O primeiro plano devolve n. O segundo recebe esse dado como entrada e o duplica, produzindo 8 quando n vale 4.","Para encadear uma ação que só pode começar depois da resposta."],
    en: ["The first plan returns n. The callback plan doubles that input, producing 8 for n equal to 4.","Chain an action that needs the previous response before it can start."]
  },
  "rt.serviceCallback": {
    pt: ["O serviço fornece a entrada para o plano de retorno. A execução mostra o valor recebido sem precisar consultá-lo fora do ambiente.","Para executar uma função de retorno que depende da configuração atual."],
    en: ["A service supplies the callback input. The run shows the received value without an external lookup.","Run a callback that depends on the current configuration."]
  },
  "rt.supervise": {
    pt: ["O supervisor acompanha dois filhos. A primeira consulta conta os que já terminaram. Após esperar por ambos, o total chega a dois.","Para acompanhar o progresso de um grupo sem consultar cada tarefa."],
    en: ["A supervisor observes two children. The first check counts completed tasks. After waiting for both, the count reaches two.","Monitor group progress without polling every task."]
  },
  "rt.logs": {
    pt: ["O filtro de nível decide quais mensagens entram no registro. Das seis chamadas, quatro ficam disponíveis com a anotação associada.","Para reduzir o volume de mensagens sem perder o contexto dos eventos importantes."],
    en: ["A level filter decides which messages enter the log. Four of six calls remain available with their attached annotation.","Reduce log volume while retaining context for important events."]
  },
  "rt.logscope": {
    pt: ["O escopo associa metadados às mensagens geradas dentro dele. Mesmo após o fechamento, o evento gravado preserva nível, trecho e horário.","Para investigar as mensagens de uma operação específica."],
    en: ["The scope attaches metadata to messages produced within it. After closure, the recorded event retains its level, span and time.","Investigate messages from a particular operation."]
  },
  "rt.tracing": {
    pt: ["O exemplo cria dois trechos de rastreamento, consulta o pai do trecho atual e registra uma anotação e um vínculo entre eles.","Para seguir uma requisição que atravessa várias operações relacionadas."],
    en: ["Two trace spans are created. The example reads the current parent and records an annotation and a link between the spans.","Follow a request across related operations."]
  },
  "rt.spans": {
    pt: ["O trecho começa junto com o escopo. Avançar o relógio em n e fechar o escopo encerra a medição com duração n.","Para medir uma etapa inteira sem encerrar o cronômetro em cada caminho de saída."],
    en: ["The span starts with the scope. Advancing the clock by n and closing the scope ends the measurement with duration n.","Measure a whole step without manually stopping the timer on every exit path."]
  },
  "rt.parent": {
    pt: ["O trecho criado primeiro fornece o pai para as execuções seguintes. A variante com escopo conserva o vínculo até o encerramento.","Para agrupar tarefas auxiliares sob a mesma requisição no rastreamento."],
    en: ["The first span provides a parent for later runs. The scoped variant keeps that relation until closure.","Group helper tasks under one request in a trace."]
  },
  "rt.metrics": {
    pt: ["O exemplo registra um sucesso, uma falha e um defeito em contadores separados. A contagem de erros reúne as duas saídas malsucedidas.","Para acompanhar a frequência de problemas e distinguir sua origem."],
    en: ["Separate counters record one success, one failure and one defect. The error count includes both unsuccessful outcomes.","Track problem frequency while distinguishing its sources."]
  },
  "rt.duration": {
    pt: ["O relógio avança entre a abertura e o fechamento do trecho. A duração medida é somada à métrica, que pode ser lida em seguida.","Para acumular o tempo gasto em operações repetidas."],
    en: ["The clock advances between opening and closing a span. Its measured duration is added to a metric for later reading.","Accumulate time spent across repeated operations."]
  },
  "rt.annotations": {
    pt: ["A anotação é configurada antes de criar o trecho. O novo trecho herda o valor n e permite consultar quantas anotações recebeu.","Para associar o mesmo contexto a vários trechos de uma execução."],
    en: ["An annotation is configured before the span starts. The new span inherits n and reports how many annotations it received.","Attach shared context to multiple spans in one run."]
  },
  "fx.map": {
    pt: ["A função captura a taxa 3 e soma ao preço de entrada. O próximo passo dobra o total. Com n igual a 4, os valores são 4, 7 e 14.","Para transformar o sucesso de um plano mantendo seu ambiente e o tipo de erro."],
    en: ["The function captures a fee of 3 and adds it to the input price. The next step doubles the total. With n equal to 4 the values are 4, 7 and 14.","Transform a plan’s success while retaining its environment and error type."]
  },
  "fx.bool": {
    pt: ["O plano começa com um inteiro e a comparação produz um booleano. Teste 9 e 10 para observar a mudança no limite.","Quando a próxima etapa precisa de uma decisão em vez do dado numérico."],
    en: ["The plan starts with an integer and the comparison produces a Boolean. Try 9 and 10 to see the boundary.","Give the next step a decision instead of a numeric input."]
  },
  "fx.apply": {
    pt: ["A função local calcula o quadrado de n e soma a taxa 3 capturada do escopo. Para 4, a chamada devolve 19.","Para passar uma regra de cálculo como argumento sem perder suas variáveis locais."],
    en: ["The local function squares n and adds a captured fee of 3. The call returns 19 for 4.","Pass a calculation rule as an argument while retaining its local variables."]
  },
  "fx.catch": {
    pt: ["O plano compara o pedido com o estoque de 12. Uma quantidade maior entra na recuperação, enquanto um pedido válido conserva o total calculado.","Para transformar uma rejeição de negócio em uma resposta utilizável."],
    en: ["The plan compares the order with stock of 12. A larger request triggers recovery while a valid one keeps its computed total.","Turn a business rejection into a usable response."]
  },
  "fx.flat_map": {
    pt: ["O primeiro plano calcula n mais um. Sua saída alimenta um segundo cálculo com tarifa 5. Com n igual a 4, a quantidade 5 gera o total 25.","Para encadear planos quando o segundo depende do primeiro valor."],
    en: ["The first plan adds one to n. Its output feeds another calculation with rate 5. Input 4 gives quantity 5 and total 25.","Chain plans when the second depends on the first value."]
  },
  "fx.zip_with": {
    pt: ["Um plano calcula o custo e o outro fornece o frete. A função de dois argumentos soma os sucessos. Com 4, o custo 12 passa a 17.","Para combinar dois cálculos independentes em um único valor."],
    en: ["One plan computes cost and the other supplies shipping. A two-argument function adds the successes. For 4 the cost of 12 becomes 17.","Combine two independent calculations into one value."]
  },
  "fx.filter": {
    pt: ["O pedido é comparado ao mínimo de oito unidades. Abaixo do mínimo, o ramo de erro mostra a diferença negativa. Com 4, faltam quatro unidades.","Para validar uma quantidade e informar quanto falta."],
    en: ["The order is checked against a minimum of eight. Below it, the error branch shows the negative difference. Input 4 is four units short.","Validate a quantity and explain the shortfall."]
  },
  "fx.provide": {
    pt: ["O plano de preço multiplica sua entrada por cinco. O adaptador altera a entrada antes do cálculo. Com 4, o valor passa de 20 para 30.","Para reutilizar uma regra de negócio com outra fonte de configuração."],
    en: ["The price plan multiplies its input by five. The adapter changes that input before calculation. With 4 the result changes from 20 to 30.","Reuse a business rule with a different configuration source."]
  },
  "fx.recover": {
    pt: ["O erro inteiro −7 é convertido em uma indicação booleana. A recuperação usa o novo tipo de erro para devolver um valor de sucesso.","Para separar a tradução do erro da seleção de uma alternativa."],
    en: ["Integer error −7 becomes a Boolean condition. Recovery uses the new error type to return a successful value.","Separate error translation from fallback selection."]
  },
  "fx.combine": {
    pt: ["A função recebe n e uma condição booleana. A partir de dez, soma o bônus de três. Compare 9 e 10 para ver a regra entrar em ação.","Para combinar entradas de tipos diferentes em uma decisão."],
    en: ["The function receives n and a Boolean condition. From ten onward it adds a bonus of three. Compare 9 and 10 to see the rule take effect.","Combine inputs of different types in one decision."]
  },
  "fx.closure": {
    pt: ["A função devolvida guarda o incremento n mesmo após a função criadora terminar. Com 4, duas chamadas produzem 8 e 14.","Para criar funções configuradas que serão usadas fora do escopo de origem."],
    en: ["The returned function retains increment n after its creator exits. With 4, two calls yield 8 and 14.","Build configured functions for use outside their original scope."]
  },
  "fx.dispatch": {
    pt: ["Duas funções capturam o mesmo 3. Uma soma e outra multiplica. A função que as recebe chama ambas com a mesma entrada.","Para trocar a estratégia de cálculo sem mudar quem a executa."],
    en: ["Two functions capture the same 3. One adds and the other multiplies. The receiving function calls both with the same input.","Swap calculation strategies without changing the caller."]
  },
  "fx.plan": {
    pt: ["Cada plano retornado mantém sua tarifa e sua taxa. Com quatro unidades, os dois planos produzem 13 e 18 depois que a função criadora termina.","Para guardar regras de preço independentes e aplicá-las à mesma entrada."],
    en: ["Each returned plan retains its rate and fee. With four units they yield 13 and 18 after the creator returns.","Store independent pricing rules and apply them to the same input."]
  },
  "fx.record": {
    pt: ["O sucesso contém um recibo com um valor em centavos. Acima do estoque de oito, a rejeição informa as unidades em falta. Compare 8 e 11.","Para conservar campos estruturados tanto no sucesso quanto no erro."],
    en: ["Success contains a receipt with a nested amount in cents. Above stock of eight, the rejection reports missing units. Compare 8 and 11.","Preserve structured fields on both success and failure."]
  },
  "fx.rejection": {
    pt: ["A rejeição guarda a quantidade em falta. O tratador subtrai essa quantidade do pedido para descobrir quantas unidades podem ser atendidas.","Para oferecer atendimento parcial quando não há estoque suficiente."],
    en: ["The rejection stores the shortfall. The handler subtracts it from the order to determine how many units can be supplied.","Offer partial fulfillment when stock is insufficient."]
  },
  "fx.recursive": {
    pt: ["A função chama a si mesma reduzindo o contador até zero. Cada chamada reutiliza o passo 3 capturado. Com 4, a soma é 12.","Quando uma função recursiva precisa manter a mesma configuração entre chamadas."],
    en: ["The function calls itself with a decreasing counter until zero. Each call reuses the captured step of 3. Input 4 yields 12.","Retain a shared configuration across recursive calls."]
  },
  "fx.nested": {
    pt: ["O resultado externo indica se o pedido pôde ser processado. O interno traz o total ou a rejeição. Compare 4 para sucesso, 12 para erro interno e 20 para erro externo.","Para distinguir uma falha do processamento de uma decisão de negócio."],
    en: ["The outer result indicates whether processing ran. The inner result holds a total or rejection. Try 4 for success, 12 for an inner error and 20 for an outer error.","Separate a processing failure from a business decision."]
  },
  "fx.heap": {
    pt: ["O objeto armazena campos e uma sequência de bytes. Com n igual a 4, a leitura recupera 20 no campo numérico e 36 no primeiro byte.","Para manter dados estruturados e binários no mesmo objeto."],
    en: ["The object holds fields and a byte sequence. For n equal to 4 the numeric field reads 20 and the first byte reads 36.","Keep structured and binary data in one object."]
  },
  "fx.cycle": {
    pt: ["A raiz aponta para o filho e o filho aponta de volta. Seguir as duas referências recupera o mesmo valor lido no início.","Para representar relações bidirecionais, como dois nós vizinhos de um grafo."],
    en: ["The root points to a child that points back. Following both links retrieves the initial value again.","Represent bidirectional relationships such as neighboring graph nodes."]
  },
  "fx.collect": {
    pt: ["A coleta parte da raiz e mantém os objetos alcançáveis. Com 8, um ciclo isolado é liberado. Com 9, uma ligação da raiz o mantém vivo.","Para investigar por que um objeto continua na memória após perder uma referência."],
    en: ["Collection starts at the root and keeps reachable objects. With 8 an isolated cycle is freed. With 9 a root link keeps it alive.","Investigate why an object remains in memory after one reference disappears."]
  },
  "fx.heap_result": {
    pt: ["O plano devolve duas camadas de resultado. O campo do objeto só é lido depois que ambas confirmam sucesso. Experimente 6, 9 e 17.","Para acessar um objeto somente depois de validar a operação e a consulta."],
    en: ["The plan returns two result layers. Its object field is read only after both succeed. Try 6, 9 and 17.","Access an object only after validating the operation and the lookup."]
  },
  "fx.boxed": {
    pt: ["A caixa guarda um jogador com posição e estado ativo. A retirada recupera o registro completo. Compare 4 e 12 para ver o campo ativo mudar.","Para transferir um registro personalizado sem separar seus campos."],
    en: ["The box stores a player with a position and active flag. Taking it retrieves the entire record. Compare 4 and 12 to see the flag change.","Transfer a custom record without splitting its fields."]
  },
  "fx.boxed_vector": {
    pt: ["A caixa guarda um vetor com n, o dobro e o triplo. A retirada transfere a posse para a variável local, que libera o vetor ao sair do escopo.","Para entregar uma coleção inteira a uma etapa que passará a ser sua dona."],
    en: ["The box holds a vector with n, twice n and three times n. Taking it transfers ownership to a local that releases it on scope exit.","Hand an entire collection to the next owner."]
  },
  "fx.boxed_result": {
    pt: ["A caixa preserva a distinção entre sucesso e erro. Após a retirada, 4 produz o preço 20 e 12 segue pelo caminho de recuperação com zero.","Para guardar um cálculo e decidir depois como tratar uma falha."],
    en: ["The box preserves the success or error branch. After taking it, 4 produces price 20 and 12 takes the recovery path to zero.","Store a calculation result and decide how to handle failure later."]
  },
  "fx.scoped": {
    pt: ["O objeto existe dentro da função, mas seu identificador perde a validade quando o escopo libera o heap. Isso vale até para ciclos.","Para criar objetos temporários que devem desaparecer juntos ao terminar a operação."],
    en: ["The object exists inside the function, but its handle becomes invalid when scope exit releases the heap. This includes cycles.","Create temporary objects that should disappear together when work ends."]
  },
  "fx.region": {
    pt: ["A saída da região remove temporários sem ligação com as raízes anteriores. Compare 4 e 12 para ver como uma referência pode manter o ciclo vivo.","Para descartar intermediários sem perder dados que o programa ainda usa."],
    en: ["Leaving the region removes temporaries unreachable from earlier roots. Compare 4 and 12 to see how a reference can retain the cycle.","Discard intermediate objects while retaining data still in use."]
  },
  "fx.region_loop": {
    pt: ["Cada rodada cria dois objetos ligados entre si. Ao fechar a região, o ciclo deixa de ocupar espaço. Com quatro rodadas são oito criações e zero objetos vivos ao final.","Para limitar a memória temporária de um processamento em lotes."],
    en: ["Each round creates two linked objects. Closing the region releases the cycle. Four rounds create eight objects with zero left alive at the end.","Bound temporary memory during batch processing."]
  },
  "fx.boxed_closure": {
    pt: ["A caixa armazena uma função com o passo n capturado. Depois da retirada, duas chamadas ainda usam o mesmo passo, mesmo fora da função criadora.","Para guardar uma função configurada e transferi-la para outro consumidor."],
    en: ["The box stores a function capturing step n. After taking it, both calls still use that step outside its creator.","Store a configured function and transfer it to another consumer."]
  },
};

export function lessonsFor(pt){
  return Object.fromEntries(Object.entries(lessons).map(([key,copy])=>[key,pt?copy.pt:copy.en]));
}
