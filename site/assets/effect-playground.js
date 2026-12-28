/* Effect lab — UI for the exact std/native_effect.rs WebAssembly adapter.
   No network requests, user-code execution, synthetic task or retry runner. */
const initial=Object.freeze({
  outcome:{mode:6,planKind:0,otherStatus:0,otherValue:9,operand:5,code:7,missing:-4,times:3,status:7,value:10,nextStatus:0,nextValue:42,sourceKind:0,mapOperation:0,operation:0,left:21,right:2,operation2:2,left2:6,right2:7,duration:350,timeout:1000,cleanup:0,attempts:3,initial:20,maximum:100,index:0,rio:27,berlin:12,tokyo:21,london:16,failAt:-1,pending:false,concurrency:1,parallel:2,raceCase:0,paymentFail:2,tries:4,misses:2,spacing:400,backoff:0,catchCase:0,delivery:1400,limitMs:1000,adjust:2,validCase:0,scopeCase:0,rounds:3,interval:300,budget:1100},
  cleanup:{status:7,value:10,cleanup:-5,cleanupAgain:-6,nextValue:42,mode:3},
  retry:{mode:50,attempts:5,initial:100,maximum:250,status:7,cleanup:0,sourceKind:0,attempt:1},
  deadline:{mode:60,duration:1500},
});
const labels={
  outcome:{description:['Combine already evaluated outcomes, or recover from a failed operation. A zero status is success.','Combine resultados já avaliados ou recupere uma operação que falhou. Status zero representa sucesso.'],note:['and_then and recover consume values here, not delayed computations. The laboratory does not run a callback.','and_then e recover recebem valores, não computações adiadas. O laboratório não executa callbacks.']},
  cleanup:{description:['Record explicit cleanup failures without hiding the operation status. Try changing the first cleanup status to zero.','Registre falhas explícitas na liberação sem esconder o status da operação. Tente definir o primeiro status de liberação como zero.'],note:['with_cleanup records the first nonzero cleanup error. A real program must call close/release itself.','with_cleanup registra o primeiro erro de liberação não zero. O programa real precisa chamar close/release por conta própria.']},
  retry:{description:['Inspect a bounded exponential backoff policy for an already completed attempt. Every row is evaluated by the WASM engine.','Veja uma política de backoff exponencial limitada para uma tentativa já concluída. Cada linha é avaliada pelo motor WASM.'],note:['A retry decision is not another attempt. Your code must retry only safe operations, and handle sleeping or cancellation separately.','A decisão de repetir não executa outra tentativa. O código deve repetir apenas operações seguras e cuidar da espera ou do cancelamento separadamente.']},
  deadline:{description:['Start a real deadline using the browser monotonic clock. The remaining time is evaluated by the shared Effect deadline logic.','Inicie um prazo real com o relógio monotônico do navegador. O tempo restante é calculado pela lógica compartilhada de Deadline.'],note:['A deadline reports time remaining; it does not cancel work. The browser clock replaces the native monotonic clock only at this boundary.','Um prazo informa o tempo restante; não cancela trabalho. O relógio monotônico do navegador substitui o nativo apenas nessa fronteira.']},
};
// Parameter names are shared by the controls and the copyable Mikasa call.
const operators={
  80:['map',['plan','op','value'],"Apply checked arithmetic to a success.","Transforme o sucesso com aritmética verificada."],
  81:['map_error',['plan','value'],"Replace a recoverable error code.","Substitua o código de uma falha recuperável."],
  82:['map_both',['plan','op','value','code'],"Transform errors and successes on separate paths.","Transforme o erro e o sucesso por caminhos diferentes."],
  83:['as_value',['plan','value'],"Replace a successful value.","Substitua o valor de sucesso."],
  84:['as_void',['plan'],"Discard the value and keep the status.","Descarte o valor e mantenha o status."],
  85:['and_then',['plan','next'],"Start the next plan only after success.","Execute o segundo plano apenas após sucesso."],
  86:['tap',['plan','next'],"Run a second plan but preserve the original value on success.","Execute o segundo plano e preserve o valor original se ambos funcionarem."],
  87:['tap_error',['plan','next'],"Inspect recoverable errors with a second plan.","Execute outro plano ao observar um erro recuperável."],
  88:['tap_defect',['plan','next'],"Run a diagnostic plan on a defect.","Execute um diagnóstico se houver defeito."],
  89:['tap_cause',['plan','next'],"Inspect failures and defects.","Inspecione falhas e defeitos."],
  90:['flip',['plan'],"Swap success and recoverable failure. Zero errors normalize to −1.","Inverta sucesso e falha recuperável. Erros com código zero viram −1."],
  91:['ignore',['plan'],"Discard ordinary outcomes but preserve defects.","Descarte resultados comuns e preserve defeitos."],
  92:['ignore_cause',['plan'],"Explicitly discard failures and defects.","Descarte explicitamente falhas e defeitos."],
  93:['or_die',['plan'],"Promote a recoverable error to a defect.","Converta uma falha recuperável em defeito."],
  94:['or_else_succeed',['plan','value'],"Use a constant fallback only for ordinary errors.","Use um valor alternativo apenas para erros comuns."],
  95:['catch_if',['plan','code','next'],"Recover only the matching error code.","Recupere apenas o código indicado."],
  96:['catch_defect',['plan','next'],"Handle a defect explicitly, leaving ordinary errors unchanged.","Trate defeitos explicitamente e preserve erros comuns."],
  97:['catch_cause',['plan','next'],"Handle a recoverable failure or a defect.","Trate uma falha recuperável ou um defeito."],
  98:['match_effect',['plan','next','other'],"Select an error or success handler. Defects pass through.","Selecione um plano para erro e outro para sucesso. Defeitos são preservados."],
  99:['match_cause_effect',['plan','next','other'],"Choose the failure branch even for defects.","Escolha o ramo de erro também para defeitos."],
  100:['filter_or_fail',['plan','value','code'],"Fail if the successful value is below the minimum.","Falhe quando o valor ficar abaixo do mínimo."],
  101:['filter_or_else',['plan','value','next'],"Run a fallback below a threshold.","Execute a alternativa se o valor estiver abaixo do limite."],
  102:['zip_with',['plan','next','op'],"Combine two successful values with a checked operation.","Combine dois sucessos com uma operação verificada."],
  103:['is_success',['plan'],"Return 1 on success and 0 on a recoverable failure.","Retorne 1 para sucesso e 0 para falha recuperável."],
  104:['is_failure',['plan'],"Return 1 on a recoverable failure and 0 on success.","Retorne 1 para falha recuperável e 0 para sucesso."],
  105:['on_error',['plan','next'],"Finalize on failure or defect. Keep both statuses.","Finalize em falha ou defeito. Preserve os dois status."],
  106:['on_error_if',['plan','code','next'],"Finalize only the matching error.","Finalize apenas no erro indicado."],
  107:['on_exit',['plan','next'],"Run cleanup on every exit.","Faça a limpeza em qualquer saída."],
  108:['on_exit_if',['plan','code','next'],"Finalize on the selected exit status.","Finalize no status de saída escolhido."],
  109:['on_interrupt',['plan','next'],"Finalize on Mikasa cancellation status −10.","Finalize no cancelamento do Mikasa com status −10."],
  110:['ensuring',['plan','next'],"Run cleanup once, even for defects.","Faça a limpeza uma vez, mesmo em caso de defeito."],
  111:['acquire_use_release',['plan','next','other'],"Release after use, but only if acquisition succeeded.","Libere o recurso após o uso somente se a aquisição funcionar."],
  112:['when',['plan','code'],"Run the plan only for a nonzero condition.","Execute o plano apenas para uma condição diferente de zero."],
  113:['from_option',['code','value','missing'],"Decode an explicit presence flag, preserving zero.","Leia o indicador de presença sem perder o valor zero."],
  114:['from_result',['code','value'],"Convert a status and value into an outcome.","Converta status e valor em um resultado."],
  115:['replicate_effect',['plan','times'],"Run a plan up to 64 times and return the completed count.","Execute o plano até 64 vezes e retorne o total de execuções concluídas."],
  116:['while_loop',['plan','times','op','value'],"Apply an update a bounded number of times.","Aplique uma atualização por uma quantidade limitada de iterações."],
  117:['run_sync',['plan'],"Execute only pure computations. Asynchronous plans become defects.","Execute apenas cálculos puros. Planos assíncronos geram defeito."],
  118:['first_success_of',['plan','next','other'],"Try up to three alternatives in order until one succeeds.","Tente até três alternativas em ordem até obter sucesso."],
  119:['reduce',['plan','left','right','op'],"Fold two inputs into an initial outcome from the left.","Acumule dois valores a partir de um resultado inicial, da esquerda para a direita."],
  120:['find_first',['left','right','value'],"Find the first of two readings that meets a minimum.","Encontre a primeira de duas leituras que alcance o mínimo."],
  121:['filter_map',['plan','value','op','code'],"Check a minimum before applying a transform.","Confira o mínimo antes de transformar o valor."],
  122:['filter_map_or_else',['plan','value','op','code','next'],"Select a fallback for values below the minimum.","Execute a alternativa para valores abaixo do mínimo."],
  123:['filter_map_or_fail',['plan','value','op','code','missing'],"Choose the error when a reading is too low.","Escolha o erro para uma leitura insuficiente."],
  124:['catch_cause_if',['plan','code','next'],"Handle the selected failure or defect code.","Trate o código selecionado de erro ou defeito."],
  125:['interrupt',[],"Produce the cancellation status used by Mikasa tasks.","Produza o status de cancelamento das tarefas do Mikasa."],
  126:['tap_error_tag',['plan','code','next'],"Run a diagnostic for the specified numeric error tag.","Execute um diagnóstico para a etiqueta numérica do erro."],
  127:['catch_tag',['plan','code','next'],"Select an ordinary error by its numeric tag.","Escolha um erro comum pela etiqueta numérica."],
  128:['catch_tags',['plan','code','left','next','other'],"Route two numeric tags to separate handlers.","Encaminhe duas etiquetas numéricas a tratadores diferentes."],
  129:['or_else',['plan','next'],"Use a deferred alternative on ordinary failure.","Use uma alternativa adiada em caso de erro comum."],
  130:['exit',['plan'],"Observe status, value, defect and cleanup in one result.","Observe status, valor, defeito e limpeza no mesmo resultado."],
  131:['sandbox',['plan'],"Expose a defect code as a recoverable failure.","Exponha o código de defeito como falha recuperável."],
};
const operatorFields={
  plan:['planKind','value','status'],next:['nextStatus','nextValue'],other:['otherStatus','otherValue'],
  op:['mapOperation'],value:['operand'],code:['code'],missing:['missing'],times:['times'],left:['left'],right:['right']
};
function operatorCode(s){
  const [name,args]=operators[s.mode];
  const lines=[];
  const plan=(status,value)=>status?'Effect::fail_plan('+status+')':'Effect::succeed_plan('+value+')';
  if(args.includes('plan'))lines.push('plan = '+(s.planKind===2?'Effect::die_plan('+s.status+')':plan(s.planKind===1?s.status||-1:0,s.value)));
  if(args.includes('next'))lines.push('next = '+plan(s.nextStatus,s.nextValue));
  if(args.includes('other'))lines.push('other = '+plan(s.otherStatus,s.otherValue));
  const values=args.map(key=>['plan','next','other'].includes(key)?key:s[operatorFields[key][0]]);
  lines.push('result = Effect::'+name+'('+values.join(', ')+')','println(result.status)','println(result.value)','println(result.defect)','println(result.cleanup_status)');
  return 'import { Effect } from @effect\n\nfunc main() {\n'+lines.map(line=>'    '+line).join('\n')+'\n}';
}
function composed(engine,s){
  const status=s.planKind?s.status||-1:0;
  const args=[status,s.value,s.planKind===2?1:0,s.nextStatus,s.nextValue,s.otherStatus,s.otherValue,
    s.mapOperation,s.operand,s.code,s.missing,s.times,s.left,s.right].map(bi);
  return decodeResult(field=>engine.compose(s.mode,...args,field));
}
const outcomeChoices=[
  [0,'Effect::from_status','create'],[5,'Effect::fail','create'],[6,'Effect::succeed','create'],[7,'Effect::die','create'],
  [1,'and_then','compose'],[2,'recover','compose'],[8,'flat_map','compose'],[9,'tap','compose'],[10,'catch_all','compose'],[28,'or_else','compose'],
  [11,'as_value','transform'],[12,'map_add','transform'],[13,'map_multiply','transform'],[27,'map','transform'],[19,'is_failure','transform'],[20,'is_defect','transform'],[33,'EffectResult.ok','transform'],[32,'with_cleanup','transform'],
  [14,'Effect::sync','pure'],[29,'Effect::try_sync','pure'],[24,'Effect::succeed_plan','pure'],[25,'Effect::fail_plan','pure'],[26,'Effect::die_plan','pure'],[15,'Effect::all_pure','pure'],[31,'Effect::all2','pure'],[34,'plan.run_pure','pure'],[35,'plan.run','pure'],[36,'EffectPair.ok','pure'],
  [18,'Effect::all','browser'],[49,'Effect::race','browser'],[54,'Effect::race_all','browser'],
  [55,'Effect::all (short circuit)','browser'],[56,'Effect::retry','browser'],
  [57,'Effect::catch','browser'],
  [58,'Effect::timeout','browser'],
  [59,'Effect::for_each','browser'],
  [64,'Effect::repeat','browser'],
  [65,'Effect::repeat_while','browser'],
  [66,'Effect::eventually','browser'],
  [67,'Effect::partition','browser'],
  [68,'Effect::validate','browser'],
  [69,'Effect::add_finalizer','browser'],
  [70,'Effect::acquire_release','browser'],
  [71,'Effect::scoped','browser'],
  [73,'Effect::race_first','browser'],[74,'Effect::race_all_first','browser'],
  [75,'Effect::delay','browser'],[76,'Effect::timeout_or_else','browser'],[77,'Effect::retry_or_else','browser'],
  [72,'Effect::retry (exponential)','browser'],
  [16,'Effect::sleep','browser'],[17,'Effect::promise','browser'],[30,'Effect::try_promise','browser'],[21,'plan.timeout','browser'],[22,'plan.retry','browser'],[23,'plan.ensuring','policy'],
  [37,'plan.retry_within','browser'],[38,'RetryPolicy::fixed','policy'],[39,'RetryPolicy::immediate','policy'],
  ...Object.entries(operators).map(([id,[name]])=>[Number(id),'Effect::'+name,'operators']),
  [40,'EffectList::create','resource'],[41,'list.valid','resource'],[42,'list.count','resource'],[43,'list.push','resource'],[44,'list.at','resource'],[45,'list.close','resource'],[46,'EffectBatch.ok','resource'],[47,'batch.value_at','resource'],[48,'batch.close','resource'],
];
const operationNotes={
  73:['Take the first completion, even if it fails.','Aceite a primeira conclusão, mesmo em caso de falha.'],
  74:['Stop the race on the first completion, success or failure.','Encerre a corrida assim que uma tarefa terminar, com sucesso ou falha.'],
  75:['Wait before starting a plan.','Espere antes de iniciar o plano.'],
  76:['Use a fallback when delivery times out.','Escolha uma alternativa se a entrega passar do prazo.'],
  77:['Use a fallback when retries run out.','Execute uma alternativa quando as tentativas acabarem.'],
  ...Object.fromEntries(Object.entries(operators).map(([id,[,,en,br]])=>[id,[en,br]])),
  57:["Run a fallback only after a recoverable error.","Execute a alternativa apenas se ocorrer uma falha recuperável."],
  58:["Limit delivery time. The pending order is interrupted when the clock runs out.","Limite o tempo da entrega. O pedido pendente é interrompido quando o prazo acaba."],
  59:["Apply the same temperature adjustment to each reading, in order.","Aplique o mesmo ajuste de temperatura a cada leitura, na ordem de entrada."],
  64:["Check the phone again after each successful check.","Consulte o celular novamente após cada verificação bem-sucedida."],
  65:["Repeat while there is time to start another round.","Repita enquanto houver tempo para iniciar outra rodada."],
  66:["Keep trying until the first success or the attempt limit.","Tente até o primeiro sucesso ou até o limite de tentativas."],
  67:["Separate the successes from recoverable errors without stopping.","Separe os acertos dos erros recuperáveis sem parar na primeira falha."],
  68:["Run every check and report all validation errors.","Faça todas as verificações e reúna os erros de validação."],
  69:["Register a cleanup action before running the program.","Registre uma ação de limpeza antes de executar o programa."],
  70:["Open resources and release them in reverse order when the scope ends.","Abra os recursos e libere-os na ordem inversa ao encerrar o escopo."],
  71:["Run every registered finalizer, even if the program fails.","Execute todas as ações de limpeza, mesmo se o programa falhar."],
  72:["Try parking again with a longer delay after each failure.","Tente estacionar de novo com uma espera maior após cada falha."],
  6:['Create a successful value without executing a delayed computation.','Crie um valor de sucesso sem executar uma computação adiada.'],
  5:['Create an ordinary recoverable failure. A zero error code becomes −1.','Crie uma falha ordinária recuperável. Um código de erro zero torna-se −1.'],
  7:['Create an unrecoverable defect. Recovery and retry do not consume this error.','Crie um defeito irrecuperável. Recuperação e retentativas não consomem esse erro.'],
  2:['Recover only ordinary failures. Select Defect as the first outcome to see why recovery stops.','Recupere somente falhas ordinárias. Selecione Defeito no primeiro resultado para ver por que a recuperação para.'],
  10:['Catch ordinary failures, without swallowing cleanup errors or defects.','Capture falhas ordinárias, sem ocultar erros de liberação ou defeitos.'],
  28:['Use the fallback only for an ordinary failure.','Use a alternativa apenas para uma falha ordinária.'],
  9:['Keep the original successful value if the next outcome also succeeds.','Mantenha o valor original de sucesso se o próximo resultado também tiver sucesso.'],
  14:['Build a deferred, bounded integer calculation and run it through the shared WASM engine.','Crie um cálculo inteiro adiado e limitado e execute-o com o motor WASM compartilhado.'],
  29:['Run a checked calculation; divide by zero to inspect a recoverable failure.','Execute um cálculo verificado; divida por zero para observar uma falha recuperável.'],
  15:['Execute two pure plans in order. A failed first plan prevents running the second; count reports completed values.','Execute dois planos puros em ordem. Uma falha no primeiro impede o segundo; count indica os valores concluídos.'],
  16:['Wait on an actual browser timer. The copyable native program uses a host timer instead.','Espere um temporizador real do navegador. O programa nativo copiável utiliza o relógio do host.'],
  17:['Resolve the Promise, reject it as a defect or leave it pending until timeout.','Resolva a Promise, rejeite com um defeito ou deixe pendente até o tempo esgotar.'],
  30:['A rejection becomes a recoverable failure.','Uma rejeição vira uma falha recuperável.'],
  18:['Run four readings and collect results in input order.','Execute quatro leituras e reúna os resultados na ordem de entrada.'],
  49:['Race two tasks. The first success wins.','Dispute entre duas tarefas. O primeiro sucesso vence.'],
  54:['Race four tasks and interrupt the others on the first success.','O primeiro sucesso vence e interrompe as outras tarefas.'],
  55:['Stop the payment flow on the first error.','Interrompa o pagamento no primeiro erro.'],
  56:['Retry the alarm until it succeeds or runs out of attempts.','Repita o alarme até acordar ou esgotar as tentativas.'],
  31:['Run the two pure plans in order through the shared all_pure implementation. The native code uses all2.','Execute os dois planos puros em ordem com a implementação compartilhada all_pure. O código nativo utiliza all2.'],
  21:['Race the real browser timer against a second real timeout. This is different from inspecting a deadline.','Dispute o temporizador real do navegador com um segundo limite de tempo real. É diferente de apenas inspecionar um prazo.'],
  22:['Repeat failed calculations with exponential backoff.','Repita cálculos que falharam com esperas exponenciais.'],
  23:['Execute a cleanup plan after the original plan; its error remains separate.','Execute um plano de liberação após o plano original; seu erro permanece separado.'],
  32:['Record a cleanup code on an existing outcome without losing its original status or defect.','Registre um código de liberação num resultado sem perder o status ou defeito original.'],
  33:['Inspect ok directly; a successful status, no cleanup error and no defect are required.','Inspecione ok diretamente; exige status de sucesso, sem erro de liberação ou defeito.'],
  34:['Execute a bounded deferred integer plan via run_pure, without host tasks.','Execute um plano inteiro adiado e limitado via run_pure, sem tarefas do host.'],
  35:['For this pure calculation, the browser runs the exact run_pure subset. The native program calls the full run method.','Neste cálculo puro, o navegador executa o subconjunto exato run_pure. O programa nativo chama o método run completo.'],
  36:['Inspect the actual ok flag of an ordered pair of pure plans.','Inspecione o sinal ok real de um par ordenado de planos puros.'],
  37:['Share one deadline across attempts and delays.','Use um prazo único para todas as tentativas e esperas.'],
  38:['Keep the same delay between attempts.','Use o mesmo intervalo entre tentativas.'],
  39:['Retry without waiting between attempts.','Repita sem esperar entre as tentativas.'],
  40:['Open an empty list, check it and close it.','Crie uma lista vazia, verifique e feche.'],
  41:['Compare validity before and after close.','Compare a validade antes e depois de fechar a lista.'],
  42:['Count plans before and after two insertions.','Conte os planos antes e depois de duas inserções.'],
  43:['Store two calculations without running them.','Guarde dois cálculos sem executá-los.'],
  44:['Run the plan at the selected zero-based index.','Execute o plano no índice escolhido, começando em zero.'],
  45:['Close the list and check whether it is still valid.','Feche a lista e confira se ainda é válida.'],
  46:['Check whether both calculations succeeded.','Verifique se os dois cálculos tiveram sucesso.'],
  47:['Read a completed value by its zero-based index.','Leia um valor concluído pelo índice, começando em zero.'],
  48:['Close the batch and inspect the next read.','Feche o lote e veja o status da próxima leitura.'],
};
const browserAsync=new Set(outcomeChoices.filter(choice=>choice[2]==='browser').map(choice=>choice[0]));
const binaryChoices=[[0,['Add (+)','Somar (+)']],[1,['Subtract (−)','Subtrair (−)']],[2,['Multiply (×)','Multiplicar (×)']],[3,['Divide (÷)','Dividir (÷)']],[4,['Inclusive sum (Σ)','Soma inclusiva (Σ)']]];
const sourceChoices=[[0,['Status','Status']],[1,['Defect / die','Defeito / die']]];
const inputs={
  rio:{label:['Rio (°C)','Rio (°C)']},berlin:{label:['Berlin (°C)','Berlim (°C)']},
  tokyo:{label:['Tokyo (°C)','Tóquio (°C)']},london:{label:['London (°C)','Londres (°C)']},
  modeOutcome:{label:['Operation','Operação'],choices:outcomeChoices},
  modeCleanup:{label:['After cleanup','Após liberar'],choices:[[3,'recover'],[4,'with_cleanup']]},
  modeRetry:{label:['Retry method','Método de retentativa'],choices:[[50,'RetryPolicy::exponential'],[51,'policy.valid'],[52,'policy.should_retry'],[53,'policy.delay_ms']]},
  modeDeadline:{label:['Deadline method','Método de prazo'],choices:[[60,'Deadline::after'],[61,'deadline.valid'],[62,'deadline.remaining_ms'],[63,'deadline.expired']]},
  sourceKind:{label:['First outcome kind','Tipo do primeiro resultado'],options:sourceChoices},
  mapOperation:{label:['Checked transform','Transformação verificada'],options:binaryChoices.slice(0,4)},
  operation:{label:['First calculation','Primeiro cálculo'],options:binaryChoices},
  operation2:{label:['Second calculation','Segundo cálculo'],options:binaryChoices},
  left:{label:['First operand','Primeiro operando']},
  right:{label:['Second operand','Segundo operando']},
  left2:{label:['Third operand','Terceiro operando']},
  right2:{label:['Fourth operand','Quarto operando']},
  timeout:{label:['Timeout (ms)','Limite de tempo (ms)'],min:-1,max:60001},
  status:{label:['Operation status (0 = OK)','Status da operação (0 = OK)']},
  value:{label:['Success value','Valor de sucesso']},
  planKind:{label:['Plan outcome','Saída do plano'],options:[[0,['Success','Sucesso']],[1,['Failure','Falha']],[2,['Defect','Defeito']]]},
  otherStatus:{label:['Third status (0 = OK)','Terceiro status (0 = OK)']},
  otherValue:{label:['Third value','Terceiro valor']},
  code:{label:['Condition / code','Condição / código']},
  operand:{label:['Parameter','Parâmetro']},
  times:{label:['Iterations','Iterações'],min:0,max:64},
  missing:{label:['Error code','Código de erro']},
  nextStatus:{label:['Next status (0 = OK)','Próximo status (0 = OK)']},
  nextValue:{label:['Next / fallback value','Próximo valor / recuperação']},
  cleanup:{label:['Cleanup status','Status da liberação']},
  cleanupAgain:{label:['Second cleanup status','Status da segunda liberação']},
  index:{label:['Zero-based index','Índice a partir de zero'],min:-1,max:65},
  attempt:{label:['One-based attempt','Tentativa a partir de um'],min:0,max:65},
  attempts:{label:['Maximum attempts','Máximo de tentativas'],min:0,max:65},
  initial:{label:['Initial delay (ms)','Atraso inicial (ms)'],min:-1,max:60001},
  maximum:{label:['Maximum delay (ms)','Atraso máximo (ms)'],min:-1,max:60001},
  duration:{label:['Duration (ms)','Duração (ms)'],min:-1,max:60001},
};
const fields={
  outcome:['modeOutcome','rio','berlin','tokyo','london','sourceKind','status','value','nextStatus','nextValue','mapOperation','operation','left','right','operation2','left2','right2','duration','timeout','cleanup','attempts','initial','maximum','index','planKind','otherStatus','otherValue','operand','code','times','missing'],
  cleanup:['modeCleanup','status','value','cleanup','cleanupAgain','nextValue'],
  retry:['modeRetry','attempts','initial','maximum','sourceKind','status','cleanup','attempt'],
  deadline:['modeDeadline','duration'],
};
// Operation glyphs use the same 24px monochrome stroke language as the Image lab.
const operationIcons={
  6:"<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"m8 12 3 3 5-6\"/>",
  7:"<path d=\"M13 2 4 14h7l-1 8 10-13h-7z\"/>",
  8:"<path d=\"M3 7h7v6h11m-4-4 4 4-4 4M3 7v8h4\"/>",
  9:"<circle cx=\"12\" cy=\"12\" r=\"8\"/><path d=\"M12 3v3m0 12v3M3 12h3m12 0h3\"/><circle cx=\"12\" cy=\"12\" r=\"2\"/>",
  10:"<path d=\"m3 8 5 5 3-3m10-2-5 5-3-3M8 13v5h8v-5\"/>",
  11:"<rect x=\"3\" y=\"5\" width=\"18\" height=\"14\" rx=\"3\"/><path d=\"M7 12h10m-4-4 4 4-4 4\"/>",
  12:"<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M7 12h10m-5-5v10\"/>",
  13:"<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"m8 8 8 8m0-8-8 8\"/>",
  14:"<path d=\"m13 3-8 10h6l-1 8 9-12h-6z\"/>",
  15:"<rect x=\"3\" y=\"4\" width=\"7\" height=\"7\" rx=\"2\"/><rect x=\"14\" y=\"4\" width=\"7\" height=\"7\" rx=\"2\"/><path d=\"M6 11v5h12v-5m-6 5v5\"/>",
  16:"<path d=\"M12 4a8 8 0 1 0 8 11A7 7 0 0 1 12 4Z\"/><path d=\"M17 4h4l-4 4h4\"/>",
  17:"<circle cx=\"12\" cy=\"12\" r=\"8\"/><path d=\"M12 7v5l3 2M5 4 3 6m16-2 2 2\"/>",
  18:"<path d=\"M4 4h16v16H4zM7 8h10M7 12h10M7 16h10\"/>",
  19:"<circle cx=\"12\" cy=\"12\" r=\"9\"/><path d=\"M12 7v5m0 4h.01\"/>",
  20:"<path d=\"m12 3 9 17H3zM12 9v4m0 3h.01\"/>",
  21:"<circle cx=\"12\" cy=\"12\" r=\"8\"/><path d=\"M12 7v5l3 2m3-9 2-2\"/>",
  22:"<path d=\"M20 8a8 8 0 1 0 0 8M20 3v5h-5\"/>",
  23:"<path d=\"m12 3-8 4v5c0 5 3 8 8 10 5-2 8-5 8-10V7zM8 12l3 3 5-6\"/>",

  0:'<rect x="4" y="5" width="16" height="14" rx="3"/><path d="m8 12 3 3 5-6"/>',
  5:'<circle cx="12" cy="12" r="9"/><path d="m8 8 8 8m0-8-8 8"/>',
  1:'<rect x="3" y="7" width="6" height="10" rx="2"/><path d="M9 12h11m-4-4 4 4-4 4"/>',
  2:'<path d="M20 8a8 8 0 1 0 0 8M20 3v5h-5"/><path d="m9 12 2 2 4-4"/>',
  3:'<path d="M20 8a8 8 0 1 0 0 8M20 3v5h-5"/><path d="m9 12 2 2 4-4"/>',
  4:'<path d="m12 3-8 4v5c0 5 3 8 8 10 5-2 8-5 8-10V7zM8 12l3 3 5-6"/>',
};
// Drawn vector icons, with a distinct skull for defects (not an implied
// recoverable error) and recognizable arithmetic icons for secondary selects.
const skull='<path d="M12 3a8 8 0 0 0-5 14v3a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1v-3a8 8 0 0 0-5-14Z"/><circle cx="9" cy="11" r="1.5"/><circle cx="15" cy="11" r="1.5"/><path d="m12 14-1 2h2m-3 3v2m4-2v2"/>';
operationIcons[7]=skull;operationIcons[20]=skull;
operationIcons[32]=operationIcons[4];operationIcons[33]=operationIcons[6];operationIcons[34]=operationIcons[14];operationIcons[35]=operationIcons[14];operationIcons[36]=operationIcons[15];
for(const id of [40,41,42,43,44,45,46,47,48])operationIcons[id]=operationIcons[18];
operationIcons[40]='<rect x="3" y="4" width="18" height="16" rx="3"/><path d="M12 8v8m-4-4h8"/>';
operationIcons[41]=operationIcons[6];operationIcons[42]='<path d="M4 6h16M4 12h16M4 18h16M7 4v4m6 2v4m4 2v4"/>';
operationIcons[43]=operationIcons[12];operationIcons[44]='<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M7 8h10M7 12h10M7 16h5"/><circle cx="17" cy="16" r="1.5"/>';
operationIcons[45]=operationIcons[5];operationIcons[46]=operationIcons[6];operationIcons[47]=operationIcons[44];operationIcons[48]=operationIcons[5];
for(const id of [37,38,39])operationIcons[id]=operationIcons[22];
operationIcons[73]=operationIcons[74]=operationIcons[49]=operationIcons[54]='<path d="M4 5h5l6 7h5m-4-4 4 4-4 4M4 19h5l3-4"/>';
for(const id of [56,64,65,66,72])operationIcons[id]=operationIcons[22];
for(const id of [69,70,71])operationIcons[id]=operationIcons[23];
operationIcons[75]=operationIcons[76]=operationIcons[21];operationIcons[77]=operationIcons[22];
operationIcons[57]=operationIcons[10];operationIcons[58]=operationIcons[21];
operationIcons[59]=operationIcons[18];operationIcons[67]=operationIcons[15];operationIcons[68]=operationIcons[6];
operationIcons[55]=operationIcons[18];operationIcons[56]=operationIcons[22];
operationIcons[50]=operationIcons[22];operationIcons[51]=operationIcons[6];operationIcons[52]=operationIcons[22];operationIcons[53]=operationIcons[21];
operationIcons[60]=operationIcons[21];operationIcons[61]=operationIcons[6];operationIcons[62]=operationIcons[17];operationIcons[63]=operationIcons[19];
const sourceIcons={0:operationIcons[5],1:skull};
const mathIcons={0:'<path d="M5 12h14m-7-7v14"/>',1:'<path d="M5 12h14"/>',2:'<path d="m6 6 12 12m0-12L6 18"/>',3:'<path d="M5 12h14"/><circle cx="12" cy="6" r="1"/><circle cx="12" cy="18" r="1"/>',4:'<path d="M19 4H5l8 8-8 8h14"/>'};
operationIcons[24]=operationIcons[6];operationIcons[25]=operationIcons[5];operationIcons[26]=operationIcons[7];operationIcons[27]=operationIcons[12];operationIcons[28]=operationIcons[10];operationIcons[29]=operationIcons[14];operationIcons[30]=operationIcons[17];operationIcons[31]=operationIcons[15];
const glyph=path=>'<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">'+path+'</svg>';
const bi=n=>BigInt(n);
const numeric=n=>Number(n);

const resultGlyphs={
  success:'<path class="effect-check-stroke" stroke-width="3.1" d="m4.5 12.5 5 5 10-11"/>',
  failure:skull,
  fatal:skull,
  timeout:'<circle cx="12" cy="13" r="8"/><path d="M10 2h4M12 2v3m6 2 2-2M12 9v4l3 2"/>',
  cleanup:'<path d="M12 3 4 7v5c0 4 3 7 8 9 5-2 8-5 8-9V7zM12 8v5m0 3h.01"/>',
  cancelled:'<path stroke-width="2" d="M8 2h8l6 6v8l-6 6H8l-6-6V8ZM12 7v6m0 4v.1"/>',
  running:'<path stroke-width="2" d="M5 3h14M5 21h14M7 3v4c0 3 4 4 5 5-1 1-5 2-5 5v4m10-18v4c0 3-4 4-5 5 1 1 5 2 5 5v4"/><path fill="currentColor" stroke="none" d="M8 6h8l-4 5ZM8 20l4-4 4 4Z"/>',
  expired:'<path stroke="none" fill="currentColor" fill-rule="evenodd" d="M5 1.5h14a1.5 1.5 0 0 1 0 3h-.5V7c0 2.1-1.7 3.6-3.6 5 1.9 1.4 3.6 2.9 3.6 5v2.5h.5a1.5 1.5 0 0 1 0 3H5a1.5 1.5 0 0 1 0-3h.5V17c0-2.1 1.7-3.6 3.6-5C7.2 10.6 5.5 9.1 5.5 7V4.5H5a1.5 1.5 0 0 1 0-3Zm3 3V7c0 1 1.6 2.2 4 3.9 2.4-1.7 4-2.9 4-3.9V4.5Zm0 13.8 4-2.7 4 2.7V17c0-1-1.6-2.2-4-3.9C9.6 14.8 8 16 8 17Z"/>',
};
export function resultKind(result,reason='settled'){
  // A user-created fail(-8) is not an observed timeout. Only the real browser
  // race supplies the timeout reason; a WASM defect always has priority.
  if(result.defect!==0)return 'fatal';
  if(result.ok)return 'success';
  if(reason==='timeout')return 'timeout';
  if(result.cleanup_status!==0)return 'cleanup';
  return 'failure';
}
export const cueFor=kind=>kind==='fatal'?'fatal':kind==='success'?'success':'failure';
export const cueAssetName=(kind,fallback=false)=>'./effect-'+(fallback?'':'ui-')+kind+'.wav';
function decodeResult(get){
  const result=[0,1,2,3,4,5,6].map(field=>numeric(get(field)));
  return {status:result[0],value:result[1],cleanup_status:result[2],ok:result[3]===1,defect:result[4],is_failure:result[5]===1,is_defect:result[6]===1};
}
export function readOutcome(engine,state,cleanup=false){
  const singleCleanup=state.mode===32,mode=singleCleanup?4:state.mode===33?19:state.mode;
  const args=[mode,bi(state.status),bi(state.value),bi(cleanup||singleCleanup?0:state.nextStatus),
    bi(state.nextValue),bi(cleanup||singleCleanup?state.cleanup:0),bi(cleanup?state.cleanupAgain:0),bi(cleanup?0:state.sourceKind??0),bi(state.mapOperation??0)];
  return decodeResult(field=>engine.outcome(...args,field));
}
export function readPurePlan(engine,state){
  return decodeResult(field=>engine.plan(bi(state.operation),bi(state.left),bi(state.right),bi(state.mode===29?1:0),field));
}
export function readPurePair(engine,state){
  const args=[state.operation,state.left,state.right,state.operation2,state.left2,state.right2].map(bi);
  const [status,defect,cleanup_status,first,second,count,ok]=[0,1,2,3,4,5,6].map(field=>numeric(engine.pair(...args,field)));
  return {status,defect,cleanup_status,first,second,count,ok:ok===1};
}
// The browser owns only the scheduling boundary. All terminal outcome
// construction below calls the same compiled Effect constructors as native.
const boundedMs=ms=>Number.isInteger(ms)&&ms>=0&&ms<=60000;
const abortError=()=>new DOMException('Browser example cancelled','AbortError');
function checkedDelay(ms,signal){
  return new Promise((resolve,reject)=>{
    if(signal.aborted){reject(abortError());return;}
    const target=performance.now()+ms;
    let timer=null;
    const cleanup=()=>{if(timer!==null)clearTimeout(timer);signal.removeEventListener('abort',cancel);};
    const cancel=()=>{cleanup();reject(abortError());};
    const wake=()=>{
      const remaining=target-performance.now();
      if(remaining>0){timer=setTimeout(wake,Math.ceil(remaining));return;}
      cleanup();resolve();
    };
    signal.addEventListener('abort',cancel,{once:true});
    timer=setTimeout(wake,ms);
  });
}
async function raceBrowserTimeout(work,timeout,signal){
  const local=new AbortController();
  const cancel=()=>local.abort();
  if(signal.aborted)local.abort();else signal.addEventListener('abort',cancel,{once:true});
  try{
    if(local.signal.aborted)throw abortError();
    return await Promise.race([
      work(local.signal),
      checkedDelay(timeout,local.signal).then(()=>({kind:'failure',code:-8,reason:'timeout'})),
    ]);
  }finally{
    signal.removeEventListener('abort',cancel);local.abort();
  }
}
function fromBrowserEvent(engine,event){
  const mode=event.kind==='success'?6:event.kind==='defect'?7:5;
  return readOutcome(engine,{mode,status:event.code??0,value:event.value??0,nextStatus:0,nextValue:0});
}
const cities=['rio','berlin','tokyo','london'];
export function readCollection(engine,state){
  const {mode,operation,left,right,operation2,left2,right2,index,failAt}=state;
  const args=mode===18?[0,state.rio,state.berlin,0,state.tokyo,state.london,0]:
    [operation,left,right,operation2,left2,right2,index];
  engine.collection(mode,...args.map(bi),failAt);
  const get=i=>numeric(engine.output_field(i));
  const result=decodeResult(get);
  if(mode===18||mode>=46){
    const count=get(8);
    const values=mode===48?[]:Array.from({length:count},(_,i)=>get(9+i));
    const info=mode===48?{close:get(13),'value_at(0).status':get(9)}:
      mode===47?{index,value:result.value,status:result.status}:
      {ok:!!get(7),count,status:result.status,values:'['+values.join(', ')+']'};
    return {...result,values,info};
  }
  const info={
    40:{valid:!!get(7),count:get(8),close:get(14)},
    41:{valid:!!get(7),close:get(14),'valid() →':!!get(15)},
    42:{'count()':get(8),'push(1)':get(9),'push(2)':get(10),'count() →':get(11)},
    43:{'push(0)':get(9),'push(1)':get(10),count:get(11)},
    44:{index,value:result.value,status:result.status,defect:result.defect},
    45:{close:get(14),valid:!!get(15)}
  }[mode];
  return {...result,info};
}

export function readExample(engine,state){
  const m=state.mode;
  if(operators[m])return composed(engine,state);
  if(m===18||(m>=40&&m<=48))return readCollection(engine,state);
  if(m===23)return decodeResult(field=>engine.ensuring(bi(state.operation),bi(state.left),bi(state.right),bi(state.cleanup),field));
  if(m===38||m===39){
    const field=(attempt,key)=>Number(engine.policy(m,bi(state.attempts),bi(state.initial),bi(attempt),key));
    const valid=!!field(1,0);
    return {ok:valid,defect:0,cleanup_status:0,status:valid?0:-3,value:field(1,1),
      info:{valid,'delay_ms(1)':field(1,1)},delays:Array.from({length:valid?state.attempts:1},(_,i)=>field(i+1,1))};
  }
  if([14,29,34,35].includes(m))return readPurePlan(engine,state);
  if([15,31,36].includes(m))return readPurePair(engine,state);
  return readOutcome(engine,state);
}

async function runRetry(engine,state,signal,notify,start){
  const bounded=state.mode===37;
  const remaining=()=>readDeadline(engine,Math.floor(start),state.timeout,Math.floor(performance.now())).remaining;
  const history=[];
  const finish=(result,reason='settled')=>({result:{...result,history},reason,elapsedMs:Math.floor(performance.now()-start)});
  const failure=code=>finish(fromBrowserEvent(engine,{kind:'failure',code}),code===-8?'timeout':'invalid');
  const policy={...state,status:0,cleanup:0,sourceKind:0};
  if(!readRetry(engine,policy).valid||(bounded&&!boundedMs(state.timeout)))return failure(-3);
  for(let attempt=1;attempt<=state.attempts;attempt++){
    if(signal.aborted)throw abortError();
    const budget=bounded?remaining():60000;
    if(budget<=0)return failure(-8);
    const before=Math.floor(performance.now());
    const result=readPurePlan(engine,state);
    if(result.ok&&Math.floor(performance.now())-before>budget)return failure(-8);
    const decision=readRetryAt(engine,{...policy,status:result.status,sourceKind:Number(result.is_defect),cleanup:result.cleanup_status},attempt);
    history.push({attempt,status:result.status,delay:0});
    if(!decision.retry)return finish(result);
    if(bounded&&decision.delay>=remaining())return failure(-8);
    history.at(-1).delay=decision.delay;
    notify(attempt,decision.delay);
    await checkedDelay(decision.delay,signal);
  }
  throw Error('Retry policy exceeded attempt limit');
}

const visualModes=new Set([18,49,54,55,56,57,58,59,64,65,66,67,68,69,70,71,72,73,74,75,76,77]);
const animals=['cat','dog','mouse','rabbit'];
const faces=['🐱','🐶','🐭','🐰'];
for(const id of Object.keys(operators))operationIcons[id]=operationIcons[id<90?12:id<100?2:id<112?23:id<122?22:1];
const pairRace=m=>m===49||m===73;
const firstExit=m=>m===73||m===74;
const isRace=m=>pairRace(m)||m===54||m===74;
function jobsFor(s){
  if(isRace(s.mode)){
    const count=pairRace(s.mode)?2:4;
    return (count===2?['tortoise','achilles']:animals).map((name,i)=>({
      name,ms:[940,630,1260,410][i],value:i+1,
      error:s.raceCase===2||s.raceCase===1&&i===count-1?-7:0,
    }));
  }
  if(s.mode===55)return ['balance','credit','payment'].map((name,i)=>({
    name,ms:[480,620,760][i],value:[58,1,58][i],error:i===s.paymentFail?-502:0,
  }));
  return cities.map((name,i)=>({name,ms:[710,410,980,540][i],value:s[name],error:s.failAt===i?-7:0}));
}

// Real Web timers model local work. Only a free slot may start a new job.
// Closing the group aborts every outstanding timer before exposing its result.
export async function runGroup(engine,s,signal,emit=()=>{}){
  if(signal.aborted)throw abortError();
  const start=performance.now(),jobs=jobsFor(s),race=isRace(s.mode);
  const limit=race?jobs.length:s.mode===55?1:s.concurrency===0?jobs.length:s.concurrency;
  if(!Number.isInteger(limit)||limit<1||limit>jobs.length)throw RangeError('Invalid concurrency');
  const active=new AbortController(),abort=()=>active.abort();
  signal.addEventListener('abort',abort,{once:true});
  const states=jobs.map(()=>'waiting'),values=[],completed=[];
  let cursor=0,terminal=null,winner=-1,lastFailure=null;
  const update=(i,phase,result)=>{
    states[i]=phase;
    emit({i,phase,result,elapsed:Math.floor(performance.now()-start)});
  };
  async function worker(){
    while(!terminal&&cursor<jobs.length){
      const i=cursor++,job=jobs[i];
      update(i,'running');
      try{await checkedDelay(job.ms,active.signal);}
      catch(e){if(terminal&&e.name==='AbortError')return;throw e;}
      if(signal.aborted)throw abortError();
      if(terminal)return;
      const result=fromBrowserEvent(engine,job.error?{kind:'failure',code:job.error}:{kind:'success',value:job.value});
      completed.push(i);
      if(result.ok)values[i]=result.value;else lastFailure=result;
      update(i,result.ok?'success':'failure',result);
      if(race?result.ok||firstExit(s.mode):!result.ok){
        terminal=result;
        if(race)winner=i;
        active.abort();
        states.forEach((phase,j)=>{
          if(phase==='running'||phase==='waiting')update(j,phase==='running'?'interrupted':'skipped');
        });
      }
    }
  }
  try{
    await Promise.all(Array.from({length:limit},worker));
    if(signal.aborted)throw abortError();
    let result;
    if(race){
      result=terminal??lastFailure;
    }else if(s.mode===18&&!terminal){
      // Collect the completed readings in input order with the actual WASM EffectList.
      result=readCollection(engine,{...s,...Object.fromEntries(cities.map((c,i)=>[c,values[i]]))});
    }else{
      result=terminal??fromBrowserEvent(engine,{kind:'success',value:values.length});
    }
    const elapsedMs=Math.floor(performance.now()-start);
    const info=race?{winner:winner<0?'—':jobs[winner].name,status:result.status}:
      {ok:result.ok,count:values.filter(v=>v!==undefined).length,status:result.status};
    return {result:{...result,info,states,values,completed,winner},elapsedMs,reason:'settled'};
  }finally{signal.removeEventListener('abort',abort);active.abort();}
}

// Scenario data drives the displayed tasks, the runner and the copyable programs.
const scopeMode=m=>m>=69&&m<=71;
const repeatMode=m=>m===64||m===65;
const scheduleMode=m=>[56,64,65,66,72,77].includes(m);
function stepsFor(s){
  const m=s.mode;
  const step=(name,br,icon,value=1,error=0,msg=null)=>({name,br,icon,value,error,msg});
  if(m===57)return [
    step('shoot','atirar','🎯',1,s.catchCase===1?0:-7,['Out of Ammo!','Sem munição!']),
    step('question','perguntar','💬',42)
  ];
  if(m===75)return [step('delay','espera','⏱️',42)];
  if(m===58||m===76){
    const pizza=step('pizza','pizza','🍕',0,0,['Timeout!','Tempo esgotado!']);
    return m===58?[pizza]:[pizza,step('snack','lanche','🥪',42)];
  }
  if(m===59)return [step('rio','rio','',s.rio),step('london','londres','',s.london),step('tokyo','tóquio','',s.tokyo)];
  if(m===67)return [
    step('iceCream','sorvete','🍦',1),step('battery','pilha','🔋',2,-2,['Ouch!','Ai!']),
    step('popsicle','picolé','🍧',3),step('toad','sapo','🐸',4,-4,['Yuck!','Eca!']),step('lollipop','pirulito','🍭',5)
  ];
  if(m===68)return [
    step('length','tamanho','✓',1,s.validCase?0:-1,['Too short!','Muito curta!']),
    step('complexity','força','✓',2),step('vibes','estilo','✓',3,s.validCase?0:-3,['Too common!','Muito comum!'])
  ];
  if(scopeMode(m)){
    const program=step('program','programa','✓',42,[0,-7,-12,-10][s.scopeCase],['Failed!','Falhou!']);
    return m===70?[step('database','banco','🗄️'),step('cache','cache','📦'),step('logger','log','📝'),program]:[program];
  }
  if(scheduleMode(m))return [{77:step('wakeUp','acordar','☀️'),56:step('wakeUp','acordar','☀️'),72:step('park','estacionar','🚙'),
    64:step('phone','celular','📱'),65:step('hotdog','lanche','🌭'),66:step('card','cartão','💳')}[m]];
  return null;
}
async function runSteps(engine,s,signal,emit){
  const start=performance.now(),jobs=stepsFor(s),m=s.mode,values=[],errors=[],released=[];
  const elapsed=()=>Math.floor(performance.now()-start);
  const send=(i,phase,result)=>emit({i,phase,result,elapsed:elapsed()});
  const ok=value=>fromBrowserEvent(engine,{kind:'success',value});
  const fail=(code,defect=false)=>fromBrowserEvent(engine,{kind:defect?'defect':'failure',code});
  const finish=(r,reason='settled')=>({result:{...r,values,errors,released,info:{status:r.status,value:r.value,errors:errors.join(', '),released:released.join(', ')}},elapsedMs:elapsed(),reason});
  if(m===75){
    send(0,'running');
    await checkedDelay(s.delivery,signal);
    const result=ok(42);
    send(0,'success',result);
    return finish(result);
  }
  if(m===58||m===76){
    send(0,'running');
    const event=await raceBrowserTimeout(local=>checkedDelay(s.delivery,local).then(()=>({kind:'success',value:0})),s.limitMs,signal);
    if(signal.aborted)throw abortError();
    const result=fromBrowserEvent(engine,event);
    send(0,result.ok?'success':'timeout',result);
    if(m===76){
      if(result.status===-8){
        errors.push(-8);
        send(1,'running');
        await checkedDelay(300,signal);
        const fallback=ok(42);
        send(1,'success',fallback);
        return finish(fallback);
      }
      send(1,'skipped');
    }
    return finish(result,event.reason);
  }
  const stack=m===69?['cleanup']:m===71?['database','cache']:[];
  let result=ok(0);
  try{
    for(const [i,job] of jobs.entries()){
      if(m===57&&i===1&&(!result.is_failure||result.cleanup_status!==0)){send(i,'skipped');break;}
      send(i,'running');
      await checkedDelay(jobs.length>2?320:520,signal);
      const defect=m===57&&s.catchCase===2||scopeMode(m)&&s.scopeCase===2&&job.error!==0;
      if(m===59)result=readPurePlan(engine,{operation:0,left:job.value,right:s.adjust});
      else if(m===57&&i===1)result=readOutcome(engine,{mode:10,status:result.status,value:result.value,nextStatus:0,nextValue:job.value});
      else result=job.error?fail(job.error,defect):ok(job.value);
      if(result.ok)values.push(result.value);else errors.push(result.status);
      if(m===70&&i<3&&result.ok)stack.push(job.name);
      send(i,result.ok?'success':defect?'fatal':scopeMode(m)&&s.scopeCase===3?'interrupted':'failure',result);
    }
  }finally{
    while(stack.length){
      const name=stack.pop();
      released.push(name);
      emit({phase:'released',name,elapsed:elapsed()});
      if(!signal.aborted)await checkedDelay(210,signal).catch(error=>{if(error.name!=='AbortError')throw error;});
    }
  }
  if(signal.aborted)throw abortError();
  if(m===67||m===59||m===68)result=m===68&&errors.length?fail(errors[0]):ok(values.length);
  return finish(result);
}
async function repeatSteps(engine,s,signal,emit){
  const start=performance.now(),history=[],elapsed=()=>Math.floor(performance.now()-start);
  let result;
  for(let attempt=1;attempt<=s.rounds;attempt++){
    if(attempt>1){
      if(s.mode===65&&elapsed()+s.interval>=s.budget)break;
      await checkedDelay(s.interval,signal);
      if(s.mode===65&&elapsed()>=s.budget)break;
    }
    emit({i:0,phase:'running',attempt,elapsed:elapsed()});
    await checkedDelay(260,signal);
    result=fromBrowserEvent(engine,{kind:'success',value:0});
    history.push({attempt,status:0});
    emit({i:0,phase:'success',attempt,result,elapsed:elapsed()});
  }
  return {result:{...result,history,info:{runs:history.length,status:0}},elapsedMs:elapsed(),reason:'settled'};
}

// A transient failure example. Unlike a deterministic divide-by-zero, this
// operation can recover, so the schedule is visible even with default inputs.
export async function runWakeUp(engine,s,signal,emit=()=>{}){
  const start=performance.now(),history=[];
  const policy={attempts:s.tries,initial:s.spacing,maximum:s.backoff?2400:s.spacing,status:-8,cleanup:0};
  const elapsed=()=>Math.floor(performance.now()-start);
  for(let attempt=1;attempt<=s.tries;attempt++){
    emit({i:0,phase:'running',attempt,elapsed:elapsed()});
    await checkedDelay(360,signal);
    const result=fromBrowserEvent(engine,attempt<=s.misses?{kind:'failure',code:-8}:{kind:'success',value:1});
    const step=readRetryAt(engine,{...policy,status:result.status},attempt);
    const delay=step.retry?step.delay:0;
    history.push({attempt,status:result.status,delay});
    emit({i:0,phase:result.ok?'success':'failure',attempt,delay,elapsed:elapsed(),result});
    if(!step.retry){
      const last=s.mode===77&&!result.ok?fromBrowserEvent(engine,{kind:'success',value:42}):result;
      return {result:{...last,history,info:{attempts:attempt,status:last.status,value:last.value}},elapsedMs:elapsed(),reason:'settled'};
    }
    await checkedDelay(delay,signal);
  }
  throw RangeError('No attempts');
}

export async function runBrowserPlan(engine,state,signal=new AbortController().signal,notify=()=>{}){
  const start=performance.now(),mode=state.mode;
  if(signal.aborted)throw abortError();
  if(repeatMode(mode))return repeatSteps(engine,state,signal,notify);
  if(scheduleMode(mode))return runWakeUp(engine,{...state,backoff:mode===72?1:state.backoff,spacing:mode===66?0:state.spacing},signal,notify);
  if(visualModes.has(mode)&&stepsFor(state))return runSteps(engine,state,signal,notify);
  if(visualModes.has(mode))return runGroup(engine,state,signal,notify);
  if(mode===22||mode===37)return runRetry(engine,state,signal,notify,start);
  let event;
  if(mode===16||mode===21){
    const duration=state.duration,timeout=mode===21?state.timeout:60000;
    if(!boundedMs(duration)||!boundedMs(timeout))event={kind:'failure',code:-3};
    else event=await raceBrowserTimeout(
      local=>checkedDelay(duration,local).then(()=>({kind:'success',value:0})),timeout,signal);
  }else if(mode===17||mode===30){
    if(!boundedMs(state.timeout))event={kind:'failure',code:-3};
    else if(state.pending){
      // No producer settles this Promise. Only the deadline or cancellation can end the wait.
      event=await raceBrowserTimeout(local=>new Promise((_,reject)=>{
        local.addEventListener('abort',()=>reject(abortError()),{once:true});
      }),state.timeout,signal);
    }else{
      // The native example settles its Promise before waiting. This real
      // Web Promise settles on a microtask and is then raced with the timeout.
      event=await raceBrowserTimeout(()=>new Promise((resolve,reject)=>{
        queueMicrotask(()=>state.status<0?reject(state.status):resolve(state.value));
      }).then(value=>({kind:'success',value}),code=>({kind:mode===17?'defect':'failure',code})),state.timeout,signal);
    }
  }else throw Error('Unsupported browser scheduling operation');
  if(signal.aborted)throw abortError();
  return {result:fromBrowserEvent(engine,event),elapsedMs:Math.floor(performance.now()-start),reason:event.reason??'settled'};
}

export function readRetryAt(engine,state,attempt){
  const args=[state.attempts,state.initial,state.maximum,state.status,state.cleanup,state.sourceKind??0].map(bi);
  return {attempt,retry:engine.retry(...args,bi(attempt),1)===1n,delay:numeric(engine.retry(...args,bi(attempt),2))};
}
export function readRetry(engine,state){
  const args=[state.attempts,state.initial,state.maximum,state.status,state.cleanup,state.sourceKind??0].map(bi);
  const valid=engine.retry(...args,1n,0)===1n;
  const rows=[];
  // Invalid policies still show one evaluated row, never an invented schedule.
  const count=valid?state.attempts:1;
  for(let i=1;i<=count;i++){
    rows.push({attempt:i,retry:engine.retry(...args,bi(i),1)===1n,delay:numeric(engine.retry(...args,bi(i),2))});
  }
  return {valid,rows};
}
export function readDeadline(engine,start,duration,now){
  const input=[start,duration,now].map(bi);
  return {valid:engine.deadline(...input,0)===1n,remaining:numeric(engine.deadline(...input,1)),expired:engine.deadline(...input,2)===1n};
}

function visualCode(s){
  const m=s.mode,body=[];
  let imports='import { Effect, EffectList } from @effect';
  if(isRace(m)){
    imports='import { Effect } from @effect\nimport { Task, Promise } from @async';
    const jobs=jobsFor(s);
    for(const job of jobs){
      if(job.error)body.push(job.name+'_source = Promise::pending()',job.name+'_source.reject('+job.error+')',job.name+' = '+job.name+'_source.task()');
      else body.push(job.name+' = Task::sleep('+job.ms+', '+job.value+')');
    }
    const args=jobs.map(j=>j.name+'.id()').join(', ');
    body.push('','winner = Effect::'+(pairRace(m)?'race':'race_all')+(firstExit(m)?'_first':'')+'('+(pairRace(m)?'tortoise, achilles':'['+args+']')+', 3000)',
      'println(winner.status)','println(winner.value)','');
    for(const {name} of jobs)body.push(name+'.cancel()','println('+name+'.close())');
  }else if(scheduleMode(m)){
    imports='import { Effect, RetryPolicy } from @effect';
    if(repeatMode(m)){
      const call=m===64?'repeat(phone, '+s.rounds+', '+s.interval+')':'repeat_while(hotdog, '+s.rounds+', '+s.interval+', '+s.budget+')';
      body.push((m===64?'phone':'hotdog')+' = Effect::sleep(260)','result = Effect::'+call);
    }else{
      // Repeated timed waits observe one real task. It completes during
      // the chosen attempt, or only after the schedule has run out.
      imports+='\nimport { Task } from @async';
      const gap=i=>m===66?0:Math.min(2400,s.spacing*(m===72?2**i:1));
      let ready=180;
      for(let i=0;i<Math.min(s.tries,s.misses);i++)ready+=360+gap(i);
      if(m!==66)body.push('policy = RetryPolicy::'+(m===72?'exponential('+s.tries+', '+s.spacing+', 2400)':'fixed('+s.tries+', '+s.spacing+')'));
      body.push('task = Task::sleep('+ready+', 1)','attempt = Effect::try_promise(task, 360)',
        'result = Effect::'+(m===66?'eventually(attempt, '+s.tries+')':m===77?'retry_or_else(attempt, policy, Effect::succeed_plan(42))':'retry(attempt, policy)'),
        'task.cancel()','println(task.close())');
    }
    body.push('println(result.status)','println(result.value)');
  }else if(m===57){
    imports='import { Effect } from @effect';
    body.push('shoot = Effect::'+['fail_plan(-7)','succeed_plan(1)','die_plan(-7)'][s.catchCase],
      'question = Effect::succeed_plan(42)','','result = Effect::catch(shoot, question)','println(result.status)','println(result.value)','println(result.defect)');
  }else if(m===75){
    imports='import { Effect } from @effect';
    body.push('plan = Effect::succeed_plan(42)','result = Effect::delay(plan, '+s.delivery+')','println(result.value)');
  }else if(m===58||m===76){
    imports='import { Effect } from @effect';
    body.push('pizza = Effect::sleep('+s.delivery+')',m===76?
      'result = Effect::timeout_or_else(pizza, '+s.limitMs+', Effect::succeed_plan(42))':
      'result = Effect::timeout(pizza, '+s.limitMs+')','println(result.status)','println(result.value)');
  }else if(m===59){
    imports='import { Effect } from @effect';
    body.push('readings = ['+[s.rio,s.london,s.tokyo].join(', ')+']','result = Effect::for_each(readings, 0, '+s.adjust+')',
      'for i in 0..result.count {','    item = result.value_at(i)','    println(item.value)','}','println(result.close())');
  }else if(m===67||m===68){
    body.push('plans = EffectList::create()','errors = EffectList::create()');
    for(const job of stepsFor(s))body.push('plans.push(Effect::'+(job.error?'fail_plan('+job.error+')':'succeed_plan('+job.value+')')+')');
    if(m===67)body.push('passed = EffectList::create()','result = Effect::partition(plans, passed, errors)','println(passed.count())','println(passed.close())');
    else body.push('result = Effect::validate(plans, errors)');
    body.push('println(result.status)','for i in 0..errors.count() {','    issue = errors.at(i)','    code = issue.run()','    println(code.value)','}','println(errors.close())','println(plans.close())');
  }else if(scopeMode(m)){
    body.push('scope = EffectList::create()');
    if(m===70){
      for(const [i,name] of ['database','cache','logger'].entries()){
        body.push(name+' = Effect::acquire_release(scope, Effect::succeed_plan('+(i+1)+'), Effect::sleep(210))',
          'if !'+name+'.ok() {','    rollback = Effect::scoped(scope, Effect::fail_plan('+name+'.status))','    println(rollback.status)','    return','}');
      }
    }else{
      body.push('Effect::add_finalizer(scope, Effect::sleep(210))');
      if(m===71)body.push('Effect::add_finalizer(scope, Effect::sleep(210))');
    }
    body.push('program = Effect::'+['succeed_plan(42)','fail_plan(-7)','die_plan(-12)','fail_plan(-10)'][s.scopeCase],
      'result = Effect::scoped(scope, program)','println(result.status)','println(result.cleanup_status)');
  }else{
    const jobs=jobsFor(s);
    const concurrent=m===18&&s.concurrency!==1;
    if(concurrent)imports+='\nimport { Task, Promise } from @async';
    const open=[];let clock=0;
    for(const j of jobs){
      if(!concurrent){
        body.push(j.name+' = Effect::'+(j.error?'fail_plan('+j.error+')':'succeed_plan('+j.value+')'));
      }else{
        // The example has four fixed jobs. Wait for the next free slot before starting another.
        if(s.concurrency&&open.length>=s.concurrency){
          open.sort((a,b)=>a.end-b.end);
          const first=open.shift();clock=first.end;
          body.push('done_'+first.name+' = '+first.name+'_task.wait(3000)');
        }
        if(j.error)body.push(j.name+'_source = Promise::pending()',j.name+'_source.reject('+j.error+')',j.name+'_task = '+j.name+'_source.task()');
        else body.push(j.name+'_task = Task::sleep('+j.ms+', '+j.value+')');
        body.push(j.name+' = Effect::try_promise('+j.name+'_task, 3000)');
        open.push({...j,end:clock+(j.error?0:j.ms)});
      }
    }
    body.push('','list = EffectList::create()',...jobs.map(j=>'list.push('+j.name+')'),
      'result = Effect::all(list)','println(result.status)','println(result.count)',
      'for i in 0..result.count {','    reading = result.value_at(i)','    println(reading.value)','}',
      'println(result.close())','println(list.close())');
    if(concurrent)for(const {name} of jobs)body.push(name+'_task.cancel()', 'println('+name+'_task.close())');
  }
  return imports+'\n\nfunc main() {\n'+body.map(line=>line?'    '+line:'').join('\n')+'\n}';
}

export function exampleCode(tab,s){
  if(tab==='outcome'&&operators[s.mode])return operatorCode({...initial.outcome,...s});
  if(tab==='outcome'&&visualModes.has(s.mode))return visualCode({...initial.outcome,...s});
  let imports="Effect", body=[];
  if(tab==='outcome'){
    const m=s.mode,first=s.sourceKind===1?'Effect::die('+s.status+')':'Effect::from_status('+s.status+', '+s.value+')';
    const plan=(op,a,b)=>'Effect::sync('+op+', '+a+', '+b+')';
    const outputs=['println(result.ok())','println(result.status)','println(result.value)','println(result.cleanup_status)','println(result.defect)'];
    if(m===0)body=['result = Effect::from_status('+s.status+', '+s.value+')'];
    else if(m===5||m===7)body=['result = Effect::'+(m===5?'fail':'die')+'('+s.status+')'];
    else if(m===6)body=['result = Effect::succeed('+s.value+')'];
    else if([1,2,8,9,10,28].includes(m)){
      const methods={1:'and_then',2:'recover',8:'flat_map',9:'tap',10:'catch_all',28:'or_else'};
      body=['first = '+first,'next = Effect::from_status('+s.nextStatus+', '+s.nextValue+')','result = first.'+methods[m]+'(next)'];
    }else if([11,12,13].includes(m)){
      const methods={11:'as_value',12:'map_add',13:'map_multiply'};
      body=['first = '+first,'result = first.'+methods[m]+'('+s.nextValue+')'];
    }else if(m===27){
      body=['first = '+first,'result = first.map('+s.mapOperation+', '+s.nextValue+')'];
    }else if(m===19||m===20||m===33){
      body=['result = '+first];if(m!==33)body.push('println(result.'+(m===19?'is_failure':'is_defect')+'())');
    }else if(m===32){
      body=['first = '+first,'result = first.with_cleanup('+s.cleanup+')'];
    }else if([14,29,34,35].includes(m)){
      body=['plan = '+(m===29?'Effect::try_sync('+s.operation+', '+s.left+', '+s.right+')':plan(s.operation,s.left,s.right)),'result = plan.'+(m===35?'run':'run_pure')+'()'];
    }else if([24,25,26].includes(m)){
      const modes={24:'succeed_plan',25:'fail_plan',26:'die_plan'};
      body=['plan = Effect::'+modes[m]+'('+(m===24?s.value:s.status)+')','result = plan.run_pure()'];
    }else if(m===15||m===36){
      body=['first = '+plan(s.operation,s.left,s.right),'second = '+plan(s.operation2,s.left2,s.right2),'result = Effect::all_pure(first, second)','println(result.ok())','println(result.count)','println(result.first)','println(result.second)','println(result.status)','println(result.defect)','println(result.cleanup_status)'];
    }else if(m===16){
      body=['plan = Effect::sleep('+s.duration+')','result = plan.run()'];
    }else if(m===17||m===30){
      body=['promise = Promise::pending()',...s.pending?[]:[s.status<0?'println(promise.reject('+s.status+'))':'println(promise.resolve('+s.value+'))'],'plan = Effect::'+(m===30?'try_promise':'promise')+'(promise.task(), '+s.timeout+')','result = plan.run()',...outputs,'println(promise.close())'];
      return 'import { Effect } from @effect\nimport { Promise } from @async\n\nfunc main() {\n'+body.map(line=>'    '+line).join('\n')+'\n}';
    }else if(m===31){
      body=['first = '+plan(s.operation,s.left,s.right),'second = '+plan(s.operation2,s.left2,s.right2),'result = Effect::all2(first, second)','println(result.ok())','println(result.status)','println(result.defect)','println(result.cleanup_status)','println(result.count)','println(result.first)','println(result.second)'];
    }else if(m===21){
      body=['plan = Effect::sleep('+s.duration+')','result = plan.timeout('+s.timeout+')'];
    }else if(m===22){
      imports='Effect, RetryPolicy';
      body=['policy = RetryPolicy::exponential('+s.attempts+', '+s.initial+', '+s.maximum+')','plan = '+plan(s.operation,s.left,s.right),'result = plan.retry(policy)'];
    }else if(m===37){
      imports='Effect, RetryPolicy';
      body=['policy = RetryPolicy::exponential('+s.attempts+', '+s.initial+', '+s.maximum+')','plan = '+plan(s.operation,s.left,s.right),'result = plan.retry_within(policy, '+s.timeout+')'];
    }else if(m===38||m===39){
      imports='RetryPolicy';
      body=['policy = '+(m===38?'RetryPolicy::fixed('+s.attempts+', '+s.initial+')':'RetryPolicy::immediate('+s.attempts+')'),'println(policy.valid())','println(policy.delay_ms(1))'];
    }else if(m===23){
      body=['plan = '+plan(s.operation,s.left,s.right),'cleanup = '+(s.cleanup===0?'Effect::succeed_plan(0)':'Effect::fail_plan('+s.cleanup+')'),'result = plan.ensuring(cleanup)'];
    }else if(m>=40&&m<=48){
      imports='Effect, EffectList';
      body=['list = EffectList::create()'];
      const firstPlan=plan(s.operation,s.left,s.right),secondPlan=plan(s.operation2,s.left2,s.right2);
      if(m===40){body.push('println(list.valid())','println(list.count())','println(list.close())');}
      else if(m===41){body.push('println(list.valid())','closed = list.close()','println(closed)','println(list.valid())');}
      else if(m===42){body.push('println(list.count())','println(list.push(Effect::succeed_plan(1)))','println(list.push(Effect::succeed_plan(2)))','println(list.count())','println(list.close())');}
      else if(m===43){body.push('println(list.push('+firstPlan+'))','println(list.push('+secondPlan+'))','println(list.count())','println(list.close())');}
      else if(m===44){body.push('println(list.push('+firstPlan+'))','println(list.push('+secondPlan+'))','selected = list.at('+s.index+')','result = selected.run_pure()',...outputs,'println(list.close())');}
      else if(m===45){body.push('closed = list.close()','println(closed)','println(list.valid())');}
      else{
        body.push('println(list.push('+firstPlan+'))','println(list.push('+secondPlan+'))','batch = Effect::all(list)');
        if(m===46)body.push('println(batch.ok())','println(batch.status)','println(batch.count)','println(batch.close())');
        else if(m===47)body.push('result = batch.value_at('+s.index+')',...outputs,'println(batch.close())');
        else body.push('closed = batch.close()','println(closed)','result = batch.value_at(0)','println(result.status)');
        body.push('println(list.close())');
      }
    }
    if(![15,18,31,36,38,39].includes(m)&&!(m>=40&&m<=48))body.push(...outputs);
  }else if(tab==='cleanup'){
    body=[`first = Effect::from_status(${s.status}, ${s.value})`,`closed = first.with_cleanup(${s.cleanup})`,`cleaned = closed.with_cleanup(${s.cleanupAgain})`];
    body.push(s.mode===3?`result = cleaned.recover(Effect::succeed(${s.nextValue}))`:"result = cleaned","println(result.status)","println(result.cleanup_status)","println(result.ok())");
  }else if(tab==='retry'){
    imports='Effect, RetryPolicy';
    body=['policy = RetryPolicy::exponential('+s.attempts+', '+s.initial+', '+s.maximum+')'];
    if(s.mode===51)body.push('println(policy.valid())');
    else if(s.mode===53)body.push('println(policy.delay_ms('+s.attempt+'))');
    else{
      body.push('result = '+(s.sourceKind===1?'Effect::die('+s.status+')':'Effect::from_status('+s.status+', 0)'),'finished = result.with_cleanup('+s.cleanup+')');
      if(s.mode===52)body.push('println(policy.should_retry('+s.attempt+', finished))');
      else body.push('println(policy.valid())','if policy.valid() {','    for attempt in 1..'+Math.max(1,s.attempts+1)+' {','        println(policy.should_retry(attempt, finished))','        println(policy.delay_ms(attempt))','    }','} else {','    println(policy.should_retry(1, finished))','    println(policy.delay_ms(1))','}');
    }
  }else{
    imports='Deadline';body=['deadline = Deadline::after('+s.duration+')'];
    if(s.mode===61)body.push('println(deadline.valid())');
    else if(s.mode===62)body.push('println(deadline.remaining_ms())');
    else if(s.mode===63)body.push('println(deadline.expired())');
    else body.push('println(deadline.valid())','println(deadline.remaining_ms())','println(deadline.expired())');
  }
  return `import { ${imports} } from @effect\n\nfunc main() {\n${body.map(line=>'    '+line).join('\n')}\n}`;
}

// Keep the public-method example inventory auditable and reusable for actual
// CLI integration tests. Entries are the same selections rendered by the UI.
export function exampleCatalog(){
  return [['outcome',inputs.modeOutcome],['cleanup',inputs.modeCleanup],['retry',inputs.modeRetry],['deadline',inputs.modeDeadline]]
    .flatMap(([tab,spec])=>spec.choices.map(([mode,title])=>({tab,mode,title,engine:tab==='outcome'&&browserAsync.has(mode)?'browser':'wasm',state:{...initial[tab],mode}})));
}


const normalize=value=>value.normalize('NFD').replace(/[\u0300-\u036f]/g,'').toLowerCase().replace(/[\s_:·.-]/g,'');

// Each lesson belongs to one subject, regardless of the engine that runs it.
// Recipes use the primary call from the copyable program as the search heading.
const subjects=[
  ['Concurrency','Concorrência',[18,49,54,73,74,55],[
    ['fork','fork_child'],
    ['runners','run_fork'],
    ['deferred','deferred'],
    ['semaphore','semaphore'],
    ['supervise','with_supervisor']
  ]],
  ['Creating effects','Criação de efeitos',[6,5,7,0,14,29,24,25,26,113,114],[
    ['suspend','suspend'],
    ['values','succeed_some'],
    ['nullable','from_nullish_or'],
    ['types','result']
  ]],
  ['Promises & callbacks','Promises e callbacks',[17,30],[
    ['promises','run_promise'],
    ['callbacks','effectify'],
    ['handler','run_callback'],
    ['serviceCallback','run_callback_with']
  ]],
  ['Time & deadlines','Tempo e prazos',[58,76,75,16,21,60,61,62,63],[
    ['race','timeout_option'],
    ['clock','timed'],
    ['clockWith','clock_with']
  ]],
  ['Retries','Retentativas',[56,72,77,66,22,37,38,39,50,51,52,53],[
    ['retry','with_execution_plan']
  ]],
  ['Repetition & schedules','Repetição e agendamento',[64,65,115,116],[
    ['loops','replicate'],
    ['repeat','repeat_or_else'],
    ['schedule','schedule'],
    ['budget','forever']
  ]],
  ['Transformations','Transformação de valores',[80,81,82,83,84,11,12,13,27],[
    ['eager','map_eager'],
    ['bindings','bind_to']
  ]],
  ['Combining effects','Composição de efeitos',[85,86,102,1,8,9,15,31],[
    ['compose','gen'],
    ['zip','zip'],
    ['flatten','flatten']
  ]],
  ['Errors & recovery','Erros e recuperação',[57,2,10,28,90,91,92,93,94,95,96,97,118,129,131],[
    ['errors','catch_filter'],
    ['recover','plan_recover'],
    ['cause','fail_cause_sync']
  ]],
  ['Matching errors','Seleção de erros',[87,88,89,98,99,124,126,127,128],[
    ['reasons','catch_reason'],
    ['unwrap','unwrap_reason'],
    ['match','match_eager'],
    ['handlers','match_effect_eager'],
    ['tap','tap_cause_if'],
    ['filters','on_error_filter']
  ]],
  ['Filtering & validation','Filtros e validação',[67,68,100,101,112,120,121,122,123],[
    ['conditions','filter_map_effect'],
    ['schema','decode']
  ]],
  ['Execution & results','Execução e resultados',[34,35,117,19,20,33,36,103,104,130],[
    ['sync','run_sync'],
    ['fn','fn_traced']
  ]],
  ['Cancellation','Cancelamento',[125,109],[
    ['pending','never'],
    ['cancel','interrupt_fiber'],
    ['masks','uninterruptible_mask'],
    ['interrupt','interruptible_mask'],
    ['scope','fork_scoped']
  ]],
  ['Scope & cleanup','Escopo e liberação',[69,70,71,3,4,23,32,105,106,107,108,110,111],[
    ['release','close_scope'],
    ['disposable','acquire_disposable'],
    ['finalizers','acquire_release'],
    ['exit','on_exit_primitive']
  ]],
  ['Lists & batches','Listas e lotes',[59,119,40,41,42,43,44,45,46,47,48]],
  ['Streams & queues','Fluxos e filas',[],[
    ['stream','stream_to_queue'],
    ['partition','stream_filter'],
    ['selection','find_first_filter'],
    ['slice','stream_take'],
    ['capacity','queue'],
    ['pubsub','publish']
  ]],
  ['State & transactions','Estado e transações',[],[
    ['state','tx_commit'],
    ['conflict','tx_retry'],
    ['compare','compare_and_set'],
    ['atomic','tx']
  ]],
  ['Cache & requests','Cache e requisições',[],[
    ['cache','invalidate'],
    ['ttl','cached_with_ttl'],
    ['resolver','request']
  ]],
  ['Services & context','Serviços e contexto',[],[
    ['services','layer'],
    ['local','update_service_scoped'],
    ['context','context'],
    ['merge','provide_context'],
    ['plan','provide_service_effect'],
    ['inject','context_with']
  ]],
  ['Logs, traces & metrics','Logs, rastreamento e métricas',[],[
    ['logs','with_logger'],
    ['logscope','with_log_span'],
    ['tracing','make_span'],
    ['spans','make_span_scoped'],
    ['parent','with_parent_span'],
    ['annotations','annotate_spans'],
    ['metrics','track'],
    ['duration','track_duration']
  ]],
  ['Generics & closures','Genéricos e closures',[],[],[
    ['map','price.map::<int>'],
    ['bool','base.map::<bool>'],
    ['apply','Fx::apply'],
    ['catch','bill.catch_all'],
    ['flat_map','quantity.flat_map'],
    ['zip_with','cost.zip_with'],
    ['filter','base.filter_or_fail'],
    ['provide','price.provide'],
    ['recover','failed.map_error'],
    ['combine','Fx::combine'],
    ['closure','Fx::closure'],
    ['dispatch','f.call'],
    ['plan','Fx::access'],
    ['recursive','Fx::recursive']
  ]],
  ['Typed results','Resultados tipados',[],[],[
    ['record','Fx::make'],
    ['rejection','available.catch_all'],
    ['nested','plan.fold'],
    ['heap_result','plan.run'],
    ['boxed_result','Fx::boxed::<Result<int,int>>']
  ]],
  ['Heap & memory','Heap e memória',[],[],[
    ['heap','FxHeap::open'],
    ['cycle','root.link'],
    ['collect','heap.collect'],
    ['boxed','Fx::boxed::<Player>'],
    ['boxed_vector','Fx::boxed::<Vec<int>>'],
    ['boxed_closure','Fx::boxed::<FxFn<int,int>>'],
    ['scoped','Fx::scoped'],
    ['region','Fx::region'],
    ['region_loop','Fx::region::<int>']
  ]]
];

// Reuse short lesson notes. Longer explanations stay in the running example.
const searchNotes={
  0:['Create a result from a status code and value.','Crie um resultado com um código de status e um valor.'],
  1:['Use the next result only if the first succeeded.','Use o próximo resultado apenas se o primeiro tiver sucesso.'],
  2:['Replace a recoverable failure with another result.','Substitua uma falha recuperável por outro resultado.'],
  3:['See how a cleanup error affects recovery.','Veja como um erro na liberação afeta a recuperação.'],
  4:['Keep the first cleanup error alongside the operation status.','Preserve o primeiro erro de liberação e o status da operação.'],
  5:['Create a failure that can be handled.','Crie uma falha que pode ser tratada.'],
  6:['Return a successful value immediately.','Retorne um valor de sucesso imediatamente.'],
  7:['Create a defect that bypasses ordinary recovery.','Crie um defeito que escapa do tratamento de falhas comuns.'],
  8:['Chain two results and keep the first failure.','Encadeie dois resultados e preserve a primeira falha.'],
  9:['Check a second result while keeping the first value.','Confira o segundo resultado e mantenha o primeiro valor.'],
  10:['Handle ordinary errors while preserving defects.','Trate erros comuns e preserve defeitos.'],
  11:['Replace the value of a successful result.','Troque o valor de um resultado bem-sucedido.'],
  12:['Add a number to a successful result.','Some um número ao valor de sucesso.'],
  13:['Multiply a successful result by a number.','Multiplique o valor de sucesso por um número.'],
  14:['Defer a synchronous calculation until execution.','Adie um cálculo síncrono até a execução.'],
  15:['Run two pure plans in order and stop on failure.','Execute dois planos puros em ordem e pare na primeira falha.'],
  16:['Pause for a set number of milliseconds.','Pause por um número definido de milissegundos.'],
  17:['Wait for a promise and treat rejection as a defect.','Aguarde uma promessa e trate a rejeição como defeito.'],
  18:['Run several tasks and return results in input order.','Execute várias tarefas e reúna os resultados na ordem de entrada.'],
  19:['Check whether the result is a recoverable failure.','Verifique se o resultado é uma falha recuperável.'],
  20:['Check whether the result contains a defect.','Verifique se o resultado contém um defeito.'],
  21:['Set a time limit for a plan.','Defina o tempo máximo de execução de um plano.'],
  23:['Run cleanup after the plan, even on failure.','Faça a limpeza após o plano, mesmo em caso de falha.'],
  24:['Create a plan that returns a value when run.','Crie um plano que devolve um valor ao ser executado.'],
  25:['Create a plan that fails when run.','Crie um plano que falha ao ser executado.'],
  26:['Create a plan that produces a defect when run.','Crie um plano que produz um defeito ao ser executado.'],
  27:['Apply an arithmetic operation to a successful value.','Aplique uma operação aritmética ao valor de sucesso.'],
  29:['Turn calculation errors into recoverable failures.','Converta erros de cálculo em falhas recuperáveis.'],
  30:['Treat a rejected promise as a recoverable failure.','Trate a rejeição de uma promessa como falha recuperável.'],
  31:['Combine two plans into an ordered pair of results.','Combine dois planos em um par ordenado de resultados.'],
  32:['Attach a cleanup error without changing the original status.','Registre um erro de liberação sem alterar o status original.'],
  33:['Check for success with no defect or cleanup error.','Confira se houve sucesso sem defeito nem erro de liberação.'],
  34:['Run a pure plan without external tasks.','Execute um plano puro sem tarefas externas.'],
  35:['Run a deferred calculation and read its result.','Execute um cálculo adiado e leia o resultado.'],
  36:['Check whether both plans succeeded.','Verifique se os dois planos tiveram sucesso.'],
  49:['Race two tasks and return the first success.','Execute duas tarefas em paralelo e retorne o primeiro sucesso.'],
  50:['Double the delay between retries up to a limit.','Dobre o intervalo entre tentativas até atingir o limite.'],
  51:['Check that the retry settings are valid.','Verifique se a política de retentativas é válida.'],
  52:['Decide whether to retry after a failed attempt.','Decida se cabe outra tentativa após uma falha.'],
  53:['Calculate the delay before the next attempt.','Calcule a espera até a próxima tentativa.'],
  54:['Take the first success and cancel the remaining tasks.','Retorne o primeiro sucesso e interrompa as demais tarefas.'],
  55:['Stop the sequence as soon as one step fails.','Interrompa a sequência na primeira etapa que falhar.'],
  56:['Retry a failed task up to the attempt limit.','Repita uma tarefa que falhou até o limite de tentativas.'],
  58:['Interrupt a task when its time runs out.','Interrompa a tarefa se ela ultrapassar o prazo.'],
  59:['Apply the same operation to each item in order.','Aplique a mesma operação a cada item na ordem de entrada.'],
  60:['Start a deadline with a duration in milliseconds.','Inicie um prazo com duração em milissegundos.'],
  61:['Check whether the deadline is valid.','Verifique se o prazo é válido.'],
  62:['Read how many milliseconds remain.','Consulte quantos milissegundos faltam para o prazo acabar.'],
  63:['Check whether the deadline has passed.','Verifique se o prazo já expirou.'],
  64:['Repeat a task after each success.','Repita a tarefa após cada sucesso.'],
  72:['Increase the wait after each failed attempt.','Aumente a espera a cada tentativa que falhar.'],
  73:['Take the first of two results, even on failure.','Aceite o primeiro de dois resultados, mesmo em caso de falha.'],
  74:['Stop all tasks at the first completion, even on failure.','Encerre a corrida na primeira conclusão, mesmo se houver falha.'],
  90:['Swap success and recoverable failure.','Troque sucesso por falha recuperável e vice-versa.'],
  98:['Select a plan for success or recoverable failure.','Escolha um plano para sucesso ou falha recuperável.'],
  119:['Combine inputs with an initial value, from left to right.','Acumule os itens em ordem a partir de um valor inicial.']
};

export function exampleLibrary(runtime,pt){
  const t=(en,br)=>pt?br:en;
  const methods=new Map(exampleCatalog().map(item=>[item.mode,item]));
  const recipes={rt:new Map(runtime.catalog.map(s=>[s.id,s])),fx:new Map(runtime.typedCatalog.map(s=>[s.id,s]))};
  const library=[];
  for(const [en,br,modes,tasks=[],typed=[]] of subjects){
    const group=t(en,br);
    function add(item,name,description,aliases){
      const keys=[name,en,br,item.tab,...aliases,description].map(normalize);
      library.push({...item,group,name,description,keys});
    }
    for(const id of modes){
      const item=methods.get(id);
      add(item,item.title,t(...(searchNotes[id]??operationNotes[id])),[item.engine]);
    }
    for(const [tab,entries] of [['rt',tasks],['fx',typed]]){
      for(const [id,call] of entries){
        const sample=recipes[tab].get(id),title=t(sample.en,sample.pt);
        const name=tab==='rt'?'rt.'+call:call;
        const family=tab==='rt'?['Estado e tarefas','State & tasks','EffectRuntime',...sample.names.map(n=>'EffectRuntime.'+n)]:['Genéricos e closures','Generics & closures'];
        add({tab,sample,title},name,title,[id,tab+'.'+id,sample.en,sample.pt,...family,...sample.names,...sample.steps.map(([step])=>step)]);
      }
    }
  }
  return library;
}

// Move the entire section with an exact match so a category never appears twice.
export function searchExamples(catalog,text,category=''){
  const query=normalize(text);
  const groups=new Map();
  let best;
  for(const item of catalog){
    if(category&&item.group!==category)continue;
    if(query&&!item.keys.some(key=>key.includes(query)))continue;
    if(!groups.has(item.group))groups.set(item.group,[]);
    const exact=query&&(normalize(item.name)===query||item.sample&&normalize(item.tab+'.'+item.sample.id)===query);
    if(exact&&!best){best=item.group;groups.get(best).unshift(item);}
    else groups.get(item.group).push(item);
  }
  const first=groups.get(best)??[];
  groups.delete(best);
  return [...first,...[...groups.values()].flat()];
}

export function resolveExample(catalog,query){
  const recipe=/^(rt|ts|fx)\.(.*)$/.exec(query);
  if(recipe){
    const items=catalog.filter(item=>item.tab===(recipe[1]==='fx'?'fx':'rt'));
    return items.find(item=>item.sample.id===recipe[2])??items[0];
  }
  const key=normalize(query);
  // Prefer the plain method (map) over the plan operator (Effect::map).
  return catalog.find(item=>!item.sample&&normalize(item.title)===key)
    ??catalog.find(item=>!item.sample&&normalize(item.title)==='effect'+key)
    ??catalog.find(item=>item.mode===18);
}

function create(tag,attrs={},text=''){
  const el=document.createElement(tag);
  for(const [name,value] of Object.entries(attrs)){
    if(name==='class')el.className=value;else el.setAttribute(name,value);
  }
  if(text!=='')el.textContent=text;
  return el;
}
function cloneDefaults(){return Object.fromEntries(Object.entries(initial).map(([key,v])=>[key,{...v}]));}
function integer(input,min=-1000000,max=1000000){
  const n=Number(input);
  return Math.max(min,Math.min(max,Number.isFinite(n)?Math.trunc(n):0));
}

function versionedAsset(name){
  const url=new URL(name,import.meta.url);
  url.search=new URL(import.meta.url).search;
  return url;
}

function mountOperationPicker(wrapper,native,caption,choices,onChange,t,icons=operationIcons){
  // Keep the native select as the single value source (also used by Run).
  const picker=create('div',{class:'effect-picker'});
  const button=create('button',{type:'button',role:'combobox','aria-haspopup':'listbox','aria-expanded':'false','aria-labelledby':caption.id+' '+caption.id+'-value','aria-controls':caption.id+'-list',class:'effect-picker-button'});
  const displayed=create('span',{id:caption.id+'-value',class:'effect-picker-value'});
  const chevron=create('span',{class:'effect-picker-chevron','aria-hidden':'true'});
  chevron.innerHTML=glyph('<path d="m6 9 6 6 6-6"/>');button.append(displayed,chevron);
  const list=create('div',{role:'listbox',id:caption.id+'-list','aria-labelledby':caption.id,class:'effect-picker-list',hidden:''});
  const items=choices.map(([id,title])=>{
    const item=create('div',{role:'option',id:caption.id+'-option-'+id,'aria-selected':'false',class:'effect-picker-option','data-operation':String(id)});
    const name=create('span',{},title),tick=create('span',{class:'effect-picker-check','aria-hidden':'true'});
    tick.innerHTML=glyph('<path d="m5 12 4 4 10-10"/>');
    item.innerHTML=glyph(icons[id]);item.append(name,tick);list.append(item);return item;
  });
  picker.append(button,list);wrapper.append(picker);native.hidden=true;native.tabIndex=-1;
  let active=0,open=false,typing='',typedAt=0;
  const index=()=>Math.max(0,choices.findIndex(([id])=>String(id)===native.value));
  const sync=()=>{
    const selected=index();displayed.innerHTML=glyph(icons[choices[selected][0]]);
    displayed.append(create('span',{},choices[selected][1]));
    items.forEach((item,i)=>item.setAttribute('aria-selected',String(i===selected)));
  };
  function close(){
    open=false;list.hidden=true;button.setAttribute('aria-expanded','false');button.removeAttribute('aria-activedescendant');typing='';
    items.forEach(item=>item.removeAttribute('data-active'));
  }
  function highlight(next){
    active=Math.max(0,Math.min(items.length-1,next));
    items.forEach((item,i)=>item.toggleAttribute('data-active',i===active));
    button.setAttribute('aria-activedescendant',items[active].id);
    // Scroll only the menu, never the article beneath it.
    const option=items[active],top=option.offsetTop;
    if(top<list.scrollTop)list.scrollTop=top;
    else if(top+option.offsetHeight>list.scrollTop+list.clientHeight)list.scrollTop=top+option.offsetHeight-list.clientHeight;
  }
  function show(next=index()){
    open=true;list.hidden=false;button.setAttribute('aria-expanded','true');highlight(next);
  }
  function choose(next,event){
    const value=String(choices[next][0]);close();
    if(native.value===value)return;
    native.value=value;sync();onChange(event);
  }
  button.addEventListener('click',()=>open?close():show());
  button.addEventListener('blur',close);
  button.addEventListener('keydown',event=>{
    if(event.key==='Tab'){close();return;}
    if(event.key==='Escape'){if(open){event.preventDefault();close();}return;}
    if(event.key==='Enter'||event.key===' '){event.preventDefault();open?choose(active,event):show();return;}
    let next;
    if(event.key==='ArrowDown')next=open?active+1:index();
    else if(event.key==='ArrowUp')next=open?active-1:index();
    else if(event.key==='Home')next=0;
    else if(event.key==='End')next=items.length-1;
    else if(event.key.length===1&&!event.ctrlKey&&!event.altKey&&!event.metaKey){
      const now=Date.now();typing=(now-typedAt>650?'':typing)+event.key.toLowerCase();typedAt=now;
      next=choices.findIndex(([,title])=>title.toLowerCase().startsWith(typing));
      if(next<0)return;
    }else return;
    event.preventDefault();open?highlight(next):show(next);
  });
  items.forEach((item,i)=>{
    item.addEventListener('pointerdown',event=>event.preventDefault());
    item.addEventListener('pointermove',()=>{if(open)highlight(i);});
    item.addEventListener('click',event=>choose(i,event));
  });
  native.addEventListener('change',sync);sync();
}

export async function mount(root){
  const pt=root.dataset.language==='pt',t=(en,br)=>pt?br:en;
  const find=sel=>root.querySelector(sel);
  const options=find('[data-effect-fields]'),description=find('[data-effect-description]'),note=find('[data-effect-note]'),code=find('[data-effect-code]'),output=find('[data-effect-output]'),status=find('[data-effect-status]'),run=find('[data-effect-run]'),reset=find('[data-effect-reset]'),copy=find('[data-effect-copy]');
  let engine,highlight,tab='outcome',states=cloneDefaults(),timer=null,codeText='',start=0,deadlineView=null,browserRun=null,browserClock=null;
  const cancel=find('[data-effect-cancel]');
  const sound=find('[data-effect-sound]');
  let muted=false,playing=null,playingKind=null,queuedCue=null,deadlineGesture=null;
  try{muted=localStorage.getItem('mikasa-effect-muted')==='1';}catch{}
  function soundLabel(){
    sound.setAttribute('aria-pressed',String(!muted));
    sound.querySelector('span').textContent=muted?t('Sound off','Som desligado'):t('Sound on','Som ligado');
    sound.querySelector('svg').innerHTML=muted?'<path d="M3 9h4l5-4v14l-5-4H3zM16 9l5 6m0-6-5 6"/>':'<path d="M3 9h4l5-4v14l-5-4H3zM16 9a4 4 0 0 1 0 6m3-9a8 8 0 0 1 0 12"/>';
  }
  // Original non-musical gliding transients inspired by synchronized feedback
  // in Visual Effect. Local, licensed CC0 samples remain the media fallback.
  // Keep peaks safely below full scale and play only one cue at a time.
  const volumes={click:.72,run:.74,success:.78,failure:.78,fatal:.82};
  function cancelAudio(){
    queuedCue=null;playingKind=null;
    if(playing){const clip=playing;playing=null;clip.pause();}
  }
  function playCue(kind,after=null,fallback=false){
    if(muted)return;
    cancelAudio();
    const clip=new Audio(versionedAsset(cueAssetName(kind,fallback)).href);
    clip.volume=volumes[kind];playing=clip;playingKind=kind;queuedCue=after;
    const finish=()=>{
      if(playing!==clip)return; // An intervening action or mute cancels queued cues.
      const next=queuedCue;playing=null;playingKind=null;queuedCue=null;
      if(next&&!muted)playCue(next);
    };
    const retry=()=>{
      if(playing!==clip)return;
      if(!fallback){const next=queuedCue;playCue(kind,next,true);}
      else finish();
    };
    clip.addEventListener('ended',finish,{once:true});
    clip.addEventListener('error',retry,{once:true});
    clip.play().catch(error=>error?.name==='NotSupportedError'?retry():finish());
    // Rejected autoplay/permissions are not retried; media never blocks the effect.
  }
  function feedback(kind,event,after=null){
    if(!event?.isTrusted||muted)return; // No mount or synthetic event autoplay.
    playCue(kind,after);
  }
  function terminalCue(kind,event){
    if(!event?.isTrusted||muted)return;
    if(playing&&playingKind==='run'){queuedCue=kind;return;}
    feedback(kind,event);
  }
  function resultCue(kind,event,explicitRun){
    // The actual WASM result is displayed immediately. Only the short
    // start cue is sequenced before the distinct terminal cue.
    if(explicitRun)feedback('run',event,kind);else feedback(kind,event);
  }
  soundLabel();
  sound.addEventListener('click',event=>{
    muted=!muted;soundLabel();try{localStorage.setItem('mikasa-effect-muted',muted?'1':'0');}catch{}
    if(muted){cancelAudio();silenceStages();deadlineGesture=null;}else feedback('click',event);
  });
  const stop=()=>{if(timer!==null){window.clearInterval(timer);timer=null;}deadlineGesture=null;
    if(browserClock!==null){clearInterval(browserClock);browserClock=null;}
    if(browserRun){browserRun.abort();browserRun=null;cancelAudio();silenceStages();liveBoard=null;}
    cancel.hidden=true;cancel.disabled=true;
  };
  // Keep one disclosure so the reader can compare examples without reopening it.
  const lessons=JSON.parse(find('[data-effect-lessons]')?.textContent??'{}');
  const guide=create('details',{class:'effect-lesson'});
  const label=t('How it works and when to use it','Como funciona e quando usar');
  const heading=create('summary',{},label);
  guide.addEventListener('toggle',()=>{heading.textContent=guide.open?t('Hide explanation','Ocultar explicação'):label;});
  const how=create('dd'),when=create('dd'),body=create('dl');
  body.append(create('dt',{},t('How it works','Como funciona')),how,create('dt',{},t('When to use it','Quando usar')),when);
  guide.append(heading,body);
  const mainHero=find('.effect-hero');
  function showLesson(item,hero){
    const key=item.sample?item.tab+'.'+item.sample.id:item.mode;
    const entry=lessons[key];
    if(!entry){guide.remove();return;}
    how.textContent=entry[0];
    when.textContent=entry[1];
    guide.dataset.lesson=key;
    if(guide.parentNode!==hero)hero.append(guide);
  }
  // The extended lab loads Mikasa recipes for the shared WASM engine.
  function installCompanion(runtime){
    const native=find('.effect-frame'),host=create('div',{class:'effect-companion',hidden:''});
    native.after(host);
    let pending,generic=false;
    const button=(name,action)=>{
      const item=create('button',{type:'button'},name);
      item.addEventListener('click',action);return item;
    };
    const number=create('input',{type:'number',min:1,max:50,value:4});
    const choices=create('div',{class:'effect-rt-choices'});
    const param=create('label',{},t('Input (n) ','Entrada (n) '));param.append(number);choices.append(param);
    const hero=create('div',{class:'effect-hero'});
    const action=button('▶',play);
    action.className='effect-rt-run';action.setAttribute('aria-label',t('Run','Executar'));
    const title=create('strong',{class:'effect-method'});
    const summary=create('p',{class:'effect-description'});
    const text=create('div');text.append(title,summary);
    hero.append(action,text);
    const flow=create('div',{class:'effect-live-flow effect-scene','aria-live':'polite'});
    const outcome=create('div',{class:'effect-rt-result','aria-live':'polite'});
    const examples=create('div',{class:'effect-rt-code'});
    const source=create('pre',{class:'effect-code'}),language=create('code',{'data-lang':'mikasa'});
    const copyCode=button(t('Copy','Copiar'),async()=>{
      try{await navigator.clipboard.writeText(language.textContent);copyCode.textContent=t('Copied','Copiado');}
      catch{const range=document.createRange();range.selectNodeContents(language);window.getSelection().removeAllRanges();window.getSelection().addRange(range);}
    });
    source.append(language);examples.append(create('strong',{},'Mikasa · @effect'),copyCode);
    const explanation=create('p',{class:'effect-rt-help'});
    const intro=create('p',{class:'effect-rt-help'});
    let sample,rows=[],active=-1;
    function showSource(){
      if(!sample)return;
      copyCode.textContent=t('Copy','Copiar');
      const snippet=runtime.program(sample,integer(number.value,1,50));
      language.innerHTML=highlight(snippet,'mikasa');
      explanation.textContent=sample.imports?.includes('FxHeap')?t('In the terminal, use mikasa run --services main.mika. The browser runs this heap in WebAssembly.', 'No terminal, use mikasa run --services main.mika. No navegador, o heap roda em WebAssembly.'):sample.helpEN?t('Change n and run again. The three tiles match the printed values.', 'Mude n e execute novamente. Os três blocos mostram os valores impressos.'):generic?t('For Fx::access and Fx::make, the types are success, error and environment. Change n to see the three printed values.','Em Fx::access e Fx::make, os tipos indicam sucesso, erro e ambiente. Mude n para ver os três valores impressos.'):t('Each pair of lines prints status and value. The last line closes the runtime. Times are logical milliseconds.',
        'Cada par de linhas imprime o status e o valor. A última linha fecha o ambiente. Os tempos são milissegundos do relógio lógico.');
    }
    function errorName(code){
      if(generic&&['nested','heap_result'].includes(sample.id))return code===-7?t('Inner error','Erro interno'):t('Outer error','Erro externo');
      if(generic&&sample.id==='record')return t('Missing units','Unidades em falta');
      return ({
        '-1':t('Overflow','Estouro'),'-2':t('Invalid state','Estado inválido'),'-3':t('Invalid input','Valor inválido'),
        '-4':t('Missing','Ausente'),'-7':t('Rejected','Recusado'),'-8':t('Pending','Pendente'),
        '-10':t('Interrupted','Interrompido'),'-11':t('Limit reached','Limite atingido'),'-12':t('Conflict','Conflito')
      })[code]??t('Error','Erro');
    }
    function tile(label,state,value){
      const node=create('div',{class:'effect-node','data-state':state});
      const box=create('b');
      if(state==='running')box.append(create('i',{class:'effect-capsule'}));
      else if(state==='failure'||state==='fatal'){
        errorTile(box,state,value);
        const hint=box.querySelector('.effect-kaboom');
        hint.textContent=state==='fatal'?t('Defect','Defeito'):generic&&sample.id==='catch'?t('Out of stock','Sem estoque'):errorName(value);
      }else if(state==='cancelled')box.innerHTML=glyph(resultGlyphs.cancelled);
      else if(state==='waiting')box.innerHTML=glyph('<path fill="currentColor" stroke="none" d="M12 1Q13 1 14 9Q23 11 23 12T14 15Q13 23 12 23T10 15Q1 13 1 12T10 9Q11 1 12 1"/>');
      else box.textContent=String(value);
      node.append(box,create('span',{},label));return node;
    }
    function draw(phase='waiting'){
      const stateOf=r=>r.defect?'fatal':r.status||r.cleanup?'failure':'success';
      const total=sample.steps.length;
      const start=Math.min(Math.max(0,total-3),Math.floor(Math.max(active,0)/3)*3);
      const end=rows.at(-1);
      const nodes=sample.steps.slice(start,start+3).map(([name],i)=>{
        const row=rows[i+start];
        const state=row?stateOf(row):i+start===active?phase:'waiting';
        return tile(name,state,row?.status||row?.value);
      });
      flow.replaceChildren(...nodes,create('span',{class:'effect-arrow','aria-hidden':'true'},'➜'),
        tile(t('result','resultado'),phase,end?.status||end?.value));
      action.textContent=phase==='running'?'■':phase==='waiting'?'▶':'↻';
      action.setAttribute('aria-label',phase==='running'?t('Stop','Parar'):t('Run','Executar'));
      host.dataset.state=phase;
      summary.textContent=(phase==='running'?t('Step ','Etapa ')+(active+1)+' / '+total+' · ':'')+
        (generic?'Fx · ':'EffectRuntime.')+sample.steps[Math.max(0,active)][0];
      if(rows.length){
        outcome.replaceChildren(...rows.map((r,i)=>{
          const line=create('span',{class:'effect-rt-row','data-state':stateOf(r)});
          const message=r.name==='reserve'&&r.status?t('Missing ','Faltam ')+Math.abs(r.value)+' ('+r.value+')':r.status?(r.defect?t('Defect','Defeito'):errorName(r.status))+' '+r.status:'→ '+r.value;
          line.append(create('small',{},String(i+1)),create('span',{},r.name),create('b',{},message));
          return line;
        }));
        outcome.scrollTop=outcome.scrollHeight;
      }
    }
    function cancelRun(){
      if(pending){pending.abort();pending=null;}
    }
    function selectSample(){
      cancelRun();
      title.textContent=pt?sample.pt:sample.en;
      if(generic)intro.textContent=sample.helpEN?t(sample.helpEN,sample.helpPT):
        t('Fx builds a reusable plan. A closure like |x| x + fee reads fee from its surroundings. Run the plan with run or fold.',
          'Fx cria um plano reutilizável. Uma closure como |x| x + taxa usa a taxa definida fora dela. Execute o plano com run ou fold.');
      outcome.textContent=t('Ready','Pronto');rows=[];active=-1;draw();showSource();
    }
    async function play(event){
      if(!sample)return;
      if(pending){cancelRun();draw('cancelled');outcome.textContent=t('Cancelled','Cancelado');return;}
      const controller=new AbortController();pending=controller;
      const n=integer(number.value,1,50);number.value=n;showSource();
      rows=[];feedback('run',event);outcome.textContent=t('Running…','Executando…');
      try{
        await runtime.execute(engine,sample,n,async index=>{
          active=index;draw('running');
          await checkedDelay(260,controller.signal);
        },(index,row)=>{
          if(controller!==pending)return;
          rows.push(row);
          const kind=row.defect?'fatal':row.status?'failure':'success';
          draw(index===sample.steps.length-1?kind:'running');
          if(index===sample.steps.length-1)terminalCue(kind,event);
          else feedback(row.status?kind:'click',event);
        });
      }catch(error){
        if(controller!==pending)return;
        draw('failure');outcome.textContent=String(error);terminalCue('failure',event);
      }finally{if(controller===pending)pending=null;}
    }
    number.addEventListener('change',()=>{number.value=integer(number.value,1,50);selectSample();});
    const nativeNote=find('.effect-notes');
    function switchTo(item,event){
      cancelRun();stop();
      sample=item.sample;
      showLesson(item,sample?hero:mainHero);
      native.hidden=nativeNote.hidden=!!sample;host.hidden=!sample;
      if(!sample){
        states[item.tab].mode=item.mode;
        select(item.tab,event);
        return;
      }
      generic=item.tab==='fx';
      if(!generic)intro.textContent=t('EffectRuntime is a local session for tasks, queues and services. open creates the session and close releases it.',
        'EffectRuntime é uma sessão local para tarefas, filas e serviços. open cria a sessão e close libera os recursos.');
      host.replaceChildren(hero,choices,flow,outcome,examples,source,intro,explanation);
      selectSample();feedback('click',event);
    }
    window.addEventListener('pagehide',cancelRun);
    return {active:()=>!host.hidden,play,switchTo};
  }
  const setStatus=(en,br,state='idle')=>{
    // Don't continuously replace a polite live region on every clock tick.
    const text=t(en,br);if(status.textContent!==text)status.textContent=text;
    if(status.dataset.state!==state)status.dataset.state=state;
  };
  const playIcon=run.querySelector('svg').innerHTML;
  function updatePlayback(kind){
    const replay=['success','failure','fatal','timeout','expired','cancelled','cleanup'].includes(kind);
    run.querySelector('svg').innerHTML=replay?'<path d="M4 10a8 8 0 1 1 1 7M4 4v6h6" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="2.5"/>':playIcon;
    run.title=replay?t('Replay','Repetir'):t('Run · Ctrl/⌘ + Enter','Executar · Ctrl/⌘ + Enter');
  }
  function present(node,kind){
    updatePlayback(kind);
    // Real results remain in the DOM immediately; this is visual presentation only.
    node.classList.add('effect-result-enter');
    node.dataset.resultKind=kind;
    output.replaceChildren(node);
    output.dataset.resultKind=kind;
    root.dataset.phase=kind;
  }
  function stagger(node,index){
    // A 64-row policy must not create an unreasonably long animation queue.
    node.classList.add('effect-result-step');
    node.style.setProperty('--effect-step',String(Math.min(index,7)));
    return node;
  }
  function refreshCode(){
    codeText=exampleCode(tab,states[tab]);
    if(!highlight){code.textContent=codeText;return;}
    // Each generated statement is a complete line, with no multiline literals.
    const lines=codeText.split('\n');
    const method=find('[data-effect-method]').textContent.split(/::|\./).at(-1);
    const focus=lines.findIndex(line=>line.includes('.'+method+'(')||line.includes('::'+method+'(')||/^(?:    )(?:winner = |result = Effect::all\(|policy = RetryPolicy::)/.test(line)&&visualModes.has(states[tab].mode));
    code.innerHTML=lines.map((line,i)=>{
      const html=highlight(line,'mikasa');
      return i===focus?'<span class="effect-current">'+html+'</span>':html;
    }).join('\n');
  }
  function refreshMethods(){
    const active=states[tab].mode;
    const chosen=inputs[fields[tab][0]].choices.find(([id])=>id===active)[1];
    const heading=find('[data-effect-method]');
    const prefix=chosen.match(/^.+(?:::|\.)/)?.[0];
    heading.textContent=chosen;
    if(prefix)heading.replaceChildren(create('span',{class:'effect-prefix'},prefix),document.createTextNode(chosen.slice(prefix.length)));
    if(tab==='outcome'&&[55,56,72].includes(active)){
      const payment=active===55;
      heading.textContent=payment?'Effect::all':'Effect::retry';
      heading.append(create('span',{class:'effect-variant'},payment?t('short circuit','curto-circuito'):active===72?t('exponential','exponencial'):t('times','tentativas')));
    }
  }

  // Only display the input fields used by this operation. The terminal node
  // comes from the same completed WASM result as the detailed values below.
  // Filled silhouette with cut-out eyes so the two severities stay
  // distinguishable on light and dark themes without emoji fonts.
  function errorTile(tile,kind,value){
    const fatal=kind==='fatal';
    tile.classList.add('effect-skull');
    tile.setAttribute('aria-label',(fatal?t('Defect','Defeito'):t('Failure','Falha'))+' '+value);
    tile.innerHTML='<svg viewBox="0 0 48 48" aria-hidden="true"><path fill="currentColor" fill-rule="evenodd" d="M24 4C12 4 5 11 5 22c0 6 2 10 9 12v6q0 3 3 3h3v-6h2v6h4v-6h2v6h3q3 0 3-3v-6c7-2 9-6 9-12C43 11 36 4 24 4ZM11 23a6 6 0 1 0 12 0a6 6 0 1 0-12 0Zm14 0a6 6 0 1 0 12 0a6 6 0 1 0-12 0Zm-1 5-3 5h6Z"/></svg>';
    const bubble=create('span',{class:'effect-kaboom','aria-hidden':'true'},fatal?'KABOOM!':'Kaboom!');
    tile.append(bubble);
  }
  function scene(result,kind){
    const s=states.outcome,m=s.mode;
    const row=create('div',{class:'effect-flow effect-scene'});
    const tile=(name,text,state,delay=0)=>{
      const cell=create('div',{class:'effect-node','data-state':state});
      cell.style.setProperty('--delay',delay+'ms');
      const box=create('b',{},String(text));
      if(String(text).length>4)box.classList.add('long-value');
      if(state==='waiting')box.innerHTML=glyph('<path fill="currentColor" stroke="none" d="M12 1Q13 1 14 9Q23 11 23 12T14 15Q13 23 12 23T10 15Q1 13 1 12T10 9Q11 1 12 1"/>');
      if(state==='failure'||state==='fatal'||state==='cleanup'){
        row.classList.add('has-error');errorTile(box,state,text);
      }
      cell.append(box,create('span',{},name));row.append(cell);
    };
    const arrow=()=>row.append(create('span',{class:'effect-arrow','aria-hidden':'true'},'➜'));
    const label=t('result','resultado');
    const terminal=(value,delay=0)=>tile(label,result?.ok?value:result?.cleanup_status||result?.status||'',kind,delay);
    if([18,15,31,36,46].includes(m)){
      const names=m===18?(pt?['Rio','Berlim','Tóquio','Londres']:['Rio','Berlin','Tokyo','London']):[t('first','primeiro'),t('second','segundo')];
      const values=result?.values??(result?[result.first,result.second].slice(0,result.count):[]);
      names.forEach((name,i)=>{
        if(!result)tile(name,'','waiting');
        else if(i<values.length)tile(name,values[i]+(m===18?'°':''),'success',i*205);
        else if(i===values.length)tile(name,result.status,kind,i*205);
        else tile(name,'—','skipped');
      });
      arrow();
      if(!result)tile(label,'','waiting');
      else if(result.ok)terminal('['+values.join(', ')+']',names.length*205);
      else tile(label,'×','stopped',(values.length+1)*205);
    }else if([17,30].includes(m)){
      tile('Promise',result?(s.pending?'pending':s.status<0?'reject':'resolve'):'',result?'input':'waiting');
      arrow();terminal(result?.value,430);
    }else if([22,37].includes(m)){
      const path=result?.history??[];
      for(const step of path.slice(0,5))tile('#'+step.attempt,step.status||'✓',step.status?'stopped':'success',step.attempt*90);
      if(path.length>5)tile('…','+'+(path.length-5),'input');
      if(path.length)arrow();
      terminal(result?.value,Math.min(6,path.length)*90);
    }else if(result?.delays){
      result.delays.slice(0,5).forEach((ms,i)=>tile('#'+(i+1),ms<0?'—':ms+' ms',ms<0?'skipped':'input',i*80));
      arrow();terminal('✓',400);
    }else if(m===23){
      tile('plan',result.status||result.value,result.status?'stopped':'input');
      tile('cleanup',result.cleanup_status,result.cleanup_status?'stopped':'input',170);
      arrow();terminal(result.value,340);
    }else if(result?.info){
      Object.entries(result.info).forEach(([key,value],i)=>tile(key,value,'input',i*95));
      arrow();terminal('✓',300);
    }else{
      tile('sleep',s.duration+' ms','input');
      if(m===21)tile('timeout',s.timeout+' ms','input');
      arrow();terminal('✓');
    }
    return row;
  }
  function diagram(result,kind){
    if(tab==='outcome'&&([15,16,17,18,21,22,23,30,31,36,37].includes(states.outcome.mode)||result.info))return scene(result,kind);
    const row=create('div',{class:'effect-flow'});
    const node=(caption,value,state)=>{
      const cell=create('div',{class:'effect-node','data-state':state});
      const tile=create('b',{},String(value));
      if(String(value).length>4)tile.classList.add('long-value');
      cell.append(tile,create('span',{},caption));row.append(cell);
    };
    const state=states[tab];
    const visible=key=>options.querySelector('[data-field="'+key+'"]:not([hidden])');
    if(operators[state.mode]){
      for(const key of operators[state.mode][1]){
        const val=key==='plan'?(state.planKind?state.status||-1:state.value):key==='next'?state.nextStatus||state.nextValue:key==='other'?state.otherStatus||state.otherValue:state[operatorFields[key][0]];
        const failed=key==='plan'?state.planKind:key==='next'?state.nextStatus:key==='other'?state.otherStatus:false;
        node(key,val,failed?key==='plan'&&state.planKind===2?'fatal':'failure':'input');
      }
    }else if(visible('status')){
      const defect=(visible('sourceKind')&&state.sourceKind===1)||[7,26].includes(state.mode);
      node(defect?'defect':'status',state.status,defect?'fatal':state.status?'failure':'input');
    }else if(visible('value'))node('value',state.value,'input');
    else if(visible('left')){
      node('left',state.left,'input');node('right',state.right,'input');
    }else if(visible('duration'))node('ms',state.duration,'input');
    if(visible('cleanup'))node('cleanup',state.cleanup,'input');
    else if(visible('nextValue'))node(t('next','próximo'),state.nextValue,'input');
    if(row.children.length)row.append(create('span',{class:'effect-arrow','aria-hidden':'true'},'➜'));
    const value=kind==='success'?result.value??result.count:result.defect||result.cleanup_status||result.status;
    node(t('result','resultado'),value??'✓',kind);
    if(['failure','fatal','cleanup'].includes(kind)){
      row.classList.add('has-error');
      errorTile(row.lastElementChild.firstElementChild,kind,value);
    }
    return row;
  }
  function policyTimeline(data){
    const chart=create('div',{class:'effect-policy-line','aria-hidden':'true'});
    for(const row of data.rows){
      const mark=create('span',{'data-retry':String(row.retry)});
      mark.title='#'+row.attempt+(row.delay>=0?' · '+row.delay+' ms':'');
      mark.style.flexGrow=String(Math.max(1,row.delay));
      chart.append(mark);
    }
    return chart;
  }
  const tools=create('div',{class:'effect-demo-tools'});
  options.before(tools);
  const params=create('button',{type:'button',class:'effect-params'});
  const toggleParams=visible=>{
    root.toggleAttribute('data-inputs-open',visible);
    params.setAttribute('aria-expanded',String(visible));
  };
  params.addEventListener('click',()=>toggleParams(!root.hasAttribute('data-inputs-open')));
  function configureDemo(){
    const s=states.outcome,m=s.mode,demo=tab==='outcome'&&visualModes.has(m);
    root.toggleAttribute('data-demo',demo);
    tools.hidden=!demo;
    if(!demo){tools.dataset.key='';return;}
    const key=[m,s.concurrency,s.parallel,s.raceCase,s.paymentFail,s.misses,s.backoff,s.tries,s.spacing,s.catchCase,s.delivery,s.limitMs,s.adjust,s.validCase,s.scopeCase,s.rounds,s.interval,s.budget].join('/');
    if(tools.dataset.key===key)return;
    if(tools.dataset.key?.split('/')[0]!==String(m))toggleParams(false);
    tools.dataset.key=key;
    tools.replaceChildren();
    function choose(name,choices,selected,change){
      const group=create('div',{class:'effect-choice',role:'group','aria-label':name});
      if(name)group.append(create('span',{},name));
      const buttons=create('div');
      for(const [id,text] of choices){
        const button=create('button',{type:'button','aria-pressed':String(id===selected),'data-choice':String(id)},text);
        button.addEventListener('click',event=>{
          if(id===selected)return;
          const key=button.dataset.choice;
          change(id);stop();hideUnused();evaluate(event);
          [...tools.querySelectorAll('[data-choice]')].find(b=>b.dataset.choice===key&&b.closest('[role=group]').ariaLabel===name)?.focus({preventScroll:true});
        });
        buttons.append(button);
      }
      group.append(buttons);tools.append(group);
    }
    function number(label,key,min,max,step=1){
      const field=create('label',{},label);
      const input=create('input',{type:'number',min,max,step,'aria-label':label,'data-demo-input':key});
      input.value=s[key];
      input.addEventListener('change',event=>{
        s[key]=integer(input.value,min,max);
        if(key==='parallel')s.concurrency=s.parallel;
        hideUnused();evaluate(event);
      });
      field.append(input);tools.append(field);
    }
    if(m===18){
      choose(t('Concurrency','Concorrência'),[[1,t('sequential','sequencial')],[2,t('numbered','limitada')],[0,t('unbounded','ilimitada')]],
        s.concurrency>1?2:s.concurrency,value=>s.concurrency=value===2?s.parallel:value);
      if(s.concurrency>1)number(t('Limit','Limite'),'parallel',2,4);
    }else if(isRace(m)){
      choose(t('Race','Corrida'),[[0,t('Fastest','Mais rápido')],[1,t('First fails','Primeiro falha')],[2,t('All fail','Todos falham')]],s.raceCase,value=>s.raceCase=value);
    }else if(m===55){
      choose(t('Fail at','Falha em'),[[1,t('Credit','Crédito')],[2,t('Payment','Pagamento')],[-1,t('None','Nenhuma')]],s.paymentFail,value=>s.paymentFail=value);
    }else if(m===57){
      choose(t('Shoot','Disparo'),[[0,t('Out of ammo','Sem munição')],[1,t('Hit','Acerto')],[2,t('Defect','Defeito')]],s.catchCase,v=>s.catchCase=v);
    }else if(m===75){
      number(t('Delay (ms)','Espera (ms)'),'delivery',0,60000,100);
    }else if(m===58||m===76){
      number(t('Delivery (ms)','Entrega (ms)'),'delivery',0,60000,100);
      number(t('Timeout (ms)','Prazo (ms)'),'limitMs',0,60000,100);
    }else if(m===59){
      number(t('Adjust °C','Ajuste °C'),'adjust',-50,50);
    }else if(m===68){
      choose(t('Password','Senha'),[[0,t('Weak','Fraca')],[1,t('Strong','Forte')]],s.validCase,v=>s.validCase=v);
    }else if(scopeMode(m)){
      choose(t('Outcome','Saída'),[[0,t('Success','Sucesso')],[1,t('Fail','Falha')],[2,t('Die','Defeito')],[3,t('Interrupt','Interromper')]],s.scopeCase,v=>s.scopeCase=v);
    }else if(repeatMode(m)){
      number(t('Runs','Execuções'),'rounds',1,8);
      number(t('Spacing (ms)','Intervalo (ms)'),'interval',0,2000,50);
      if(m===65)number(t('Budget (ms)','Prazo (ms)'),'budget',0,30000,100);
    }else if(scheduleMode(m)){
      number(t('Attempts','Tentativas'),'tries',1,8);
      number(t('Failures','Falhas'),'misses',0,8);
      if(m!==66)number(t('Delay (ms)','Espera (ms)'),'spacing',100,2000,50);
    }
    if(m===18){
      params.textContent=t('Inputs','Parâmetros');
      tools.append(params);
    }
  }
  const scenarios=create('div',{class:'effect-scenarios'});
  options.before(scenarios);
  function refreshScenarios(){
    const s=states.outcome,m=s.mode;
    root.dataset.mode=String(states[tab].mode);
    configureDemo();
    const all=m===18,promise=m===17||m===30,retry=m===22||m===37;
    scenarios.hidden=tab!=='outcome'||!(all||promise||retry);
    if(scenarios.hidden)return;
    const choices=all?[[t('Success','Sucesso'),-1],[t('Berlin fails','Falha em Berlim'),1],[t('Tokyo fails','Falha em Tóquio'),2]]:
      promise?[[t('Resolve','Resolver'),0],[t('Reject','Rejeitar'),-7],[t('Pending','Pendente'),1]]:
      [[t('Success','Sucesso'),0],[t('Divide by zero','Dividir por zero'),3]];
    const current=all?s.failAt:promise?(s.pending?1:s.status<0?-7:0):s.operation===3&&s.right===0?3:s.operation===0?0:null;
    if(scenarios.dataset.mode!==String(m)){
      scenarios.dataset.mode=String(m);
      scenarios.replaceChildren(create('span',{},all?t('Scenario','Cenário'):promise?'Promise':t('Calculation','Cálculo')));
      for(const [label,value] of choices){
        const button=create('button',{type:'button','data-scenario':String(value)},label);
        button.addEventListener('click',event=>{
          const state=states.outcome;
          if(all)state.failAt=value;
          else if(promise){state.pending=value===1;state.status=value<0?value:0;}
          else Object.assign(state,{operation:value,right:value===3?0:2});
          renderFields();evaluate(event);
        });
        scenarios.append(button);
      }
    }
    for(const button of scenarios.querySelectorAll('button'))button.setAttribute('aria-pressed',String(Number(button.dataset.scenario)===current));
  }
  function updateOperationControls(){
    refreshScenarios();
    refreshMethods();
    const web=tab==='outcome'&&browserAsync.has(states.outcome.mode);
    const badge=find('.effect-engine-badge');
    badge.dataset.engine=web?'browser':'wasm';
    badge.lastChild.textContent=web?' '+t('Browser + WASM','Navegador + WASM'):' WebAssembly';
    run.disabled=!engine;
    if(tab==='outcome'&&visualModes.has(states.outcome.mode)){
      run.setAttribute('aria-label',t('Run example','Executar exemplo'));
    }else run.removeAttribute('aria-label');
    find('[data-effect-run] span').textContent=tab==='deadline'?t('Start deadline','Iniciar prazo'):t('Run example','Executar exemplo');
    if(tab==='outcome'){
      description.textContent=t('Inspect the result of this operation.','Confira o resultado desta operação.');
      note.textContent=web?t('The browser supplies real timers and Promises. WASM computes the results.','O navegador fornece temporizadores e Promises reais. O WASM calcula os resultados.'):t('The example uses the shared Effect core compiled to WebAssembly.','O exemplo usa o núcleo compartilhado de Effect compilado para WebAssembly.');
    }
    if(tab==='outcome'&&operationNotes[states.outcome.mode])description.textContent=t(...operationNotes[states.outcome.mode]);
  }
  function hideUnused(){
    updateOperationControls();
    if(tab==='outcome'){
      const mode=states.outcome.mode;
      const visible=new Set();
      const add=(...names)=>names.forEach(name=>visible.add(name));
      if(operators[mode]){
        for(const key of operators[mode][1])add(...operatorFields[key]);
        visible.delete(states.outcome.planKind?'value':'status');
      }
      if([0,5,7,25,26].includes(mode))add('status');
      if([0,6,24].includes(mode))add('value');
      if([1,2,8,9,10,11,12,13,19,20,27,28,32,33].includes(mode)){
        add('sourceKind','status');if(states.outcome.sourceKind===0)add('value');
      }
      if([1,2,8,9,10,28].includes(mode))add('nextStatus','nextValue');
      if([11,12,13,27].includes(mode))add('nextValue');
      if(mode===27)add('mapOperation');
      if(mode===18)add(...cities);
      if([14,15,22,23,29,31,34,35,36,37,43,44,46,47,48].includes(mode))add('operation','left','right');
      if([15,31,36,43,44,46,47,48].includes(mode))add('operation2','left2','right2');
      if([16,21].includes(mode))add('duration');
      if([17,21,30,37].includes(mode))add('timeout');
      if([17,30].includes(mode)&&!states.outcome.pending)add(states.outcome.status<0?'status':'value');
      if([22,37].includes(mode))add('attempts','initial','maximum');
      if(mode===38)add('attempts','initial');
      if(mode===39)add('attempts');
      if(mode===23||mode===32)add('cleanup');
      if([44,47].includes(mode))add('index');
      for(const wrapper of options.querySelectorAll('[data-field]'))wrapper.hidden=!visible.has(wrapper.dataset.field);
      const rename=(key,en,br)=>{const wrapper=options.querySelector('[data-field='+key+']');if(wrapper?.firstChild?.nodeType===3)wrapper.firstChild.textContent=t(en,br);};
      if(operators[mode])rename('status',states.outcome.planKind===2?'Defect code':'Failure code',states.outcome.planKind===2?'Código do defeito':'Código de falha');
      else if([5,25].includes(mode))rename('status','Failure code','Código de falha');
      else if([17,30].includes(mode))rename('status','Reject code (<0 rejects)','Código de rejeição (<0 rejeita)');
      else if([7,26].includes(mode)||states.outcome.sourceKind===1)rename('status','Defect code','Código do defeito');
      else rename('status','Operation status (0 = OK)','Status da operação (0 = OK)');
      if(mode===11)rename('nextValue','Replacement value','Valor de substituição');
      else if([12,13,27].includes(mode))rename('nextValue','Operand','Operando');
      else rename('nextValue','Next / fallback value','Próximo valor / recuperação');

    } else if(tab==='retry'){
      const method=states.retry.mode;
      for(const wrapper of options.querySelectorAll('[data-field]')){const key=wrapper.dataset.field;wrapper.hidden=key==='attempt'?![52,53].includes(method):['sourceKind','status','cleanup'].includes(key)&&[51,53].includes(method);}
    } else if(tab==='cleanup'){
      const wrapper=options.querySelector('[data-field=nextValue]');
      if(wrapper)wrapper.hidden=states.cleanup.mode!==3;
    }
    options.dataset.count=String(options.querySelectorAll('[data-field]:not([hidden])').length);
  }
  function renderFields(){
    options.replaceChildren();
    // The first field is the method, already handled by the shared picker.
    for(const key of fields[tab].slice(1)){
      const spec=inputs[key],name=key;
      const choices=spec.options?.map(([id,title])=>[id,Array.isArray(title)?t(...title):title]);
      const label=create(choices?'div':'label',{'data-field':key,...(choices?{class:'effect-operation-field is-compact'}:{})},choices?'':spec.label[pt?1:0]);
      let caption;
      if(choices){caption=create('span',{id:'effect-label-'+key},spec.label[pt?1:0]);label.append(caption);}
      let control;
      if(choices){
        control=create('select',{'data-effect-field':name});
        for(const [id,title] of choices)control.append(create('option',{value:String(id)},title));
      }else{
        control=create('input',{type:'number',min:String(spec.min??-1000000),max:String(spec.max??1000000),step:'1','data-effect-field':name});
      }
      control.value=String(states[tab][name]);
      const commit=event=>{
        states[tab][name]=integer(control.value,spec.min,spec.max);control.value=String(states[tab][name]);
        hideUnused();refreshCode();stop();
        if(tab==='deadline') {present(create('p',{},t('Press Start deadline to begin.','Pressione Iniciar prazo para começar.')),'idle');setStatus('Ready','Pronto');}
        else evaluate(event);
      };
      control.addEventListener('change',commit);
      label.append(control);options.append(label);
      if(choices)mountOperationPicker(label,control,caption,choices,commit,t,key==='sourceKind'?sourceIcons:mathIcons);
    }
    hideUnused();
  }
  const resultNames={
    success:['Success','Sucesso'],failure:['Failure','Falha'],fatal:['Fatal defect','Defeito fatal'],
    timeout:['Timed out','Tempo esgotado'],cleanup:['Cleanup failed','Falha na liberação'],
    cancelled:['Cancelled','Cancelado'],running:['Running','Executando'],expired:['Expired','Expirou'],
  };
  function resultBadge(kind,label=t(...resultNames[kind])){
    const badge=create('span',{class:'effect-result-badge','data-ok':String(kind==='success'),'data-result-state':kind});
    const icon=create('span',{class:'effect-state-mark','aria-hidden':'true'});
    icon.innerHTML=glyph(resultGlyphs[kind]);
    if(kind==='failure'||kind==='fatal'){
      errorTile(icon,kind,'');icon.querySelector('.effect-kaboom').remove();icon.removeAttribute('aria-label');
    }
    badge.append(icon,create('span',{class:'effect-state-label'},label));
    return badge;
  }
  function resultStatus(kind,fromBrowser=false){
    const [en,br]=resultNames[kind];
    setStatus((fromBrowser?'Browser + WASM · ':'WASM · ')+en,(fromBrowser?'Navegador + WASM · ':'WASM · ')+br,kind);
  }
  function outcomePanel(result,kind=resultKind(result)){
    const wrapper=create('div',{class:'effect-outcome'});
    const badge=resultBadge(kind);
    const dl=create('dl',{class:'effect-values'});
    const keys=['status','value','cleanup_status','defect'];if('count' in result)keys.splice(1,1,'first','second','count');
    if('elapsedMs' in result)keys.push('elapsedMs');
    if(tab==='outcome'&&[19,20,33,36].includes(states.outcome.mode))keys.push(states.outcome.mode===19?'is_failure':states.outcome.mode===20?'is_defect':'ok');
    const details=result.info??Object.fromEntries(keys.map(key=>[key,result[key]]));
    if(result.history)details[t('attempts','tentativas')]=result.history.length;
    for(const [key,value] of Object.entries(details)){
      const entry=create('div');entry.append(create('dt',{},key),create('dd',{},String(value)));dl.append(stagger(entry,dl.children.length+1));
    }
    wrapper.append(diagram(result,kind),stagger(badge,0),dl);return wrapper;
  }
  function retryPanel(data){
    const section=create('div',{class:'effect-retry-result'});
    section.append(stagger(resultBadge(data.valid?'success':'failure',data.valid?t('Policy valid','Política válida'):t('Invalid policy','Política inválida')),0));
    if([52,53].includes(states.retry.mode)){const selected=readRetryAt(engine,states.retry,states.retry.attempt),key=states.retry.mode===52?'should_retry':'delay_ms';
      section.append(stagger(create('p',{class:'effect-selected-policy'},key+'('+selected.attempt+'): '+(states.retry.mode===52?String(selected.retry):selected.delay+' ms')),1));}
    const table=create('table',{class:'effect-retry-table'}),head=create('thead'),hr=create('tr');
    for(const title of [t('Attempt','Tentativa'),t('Retry?','Repetir?'),t('Policy delay','Atraso')])hr.append(create('th',{scope:'col'},title));
    head.append(stagger(hr,1));table.append(head);
    const rows=create('tbody');
    for(const row of data.rows){
      const tr=create('tr');
      tr.append(create('td',{},String(row.attempt)),create('td',row.retry?{class:'effect-yes'}:{},row.retry?t('Yes','Sim'):t('No','Não')),create('td',{},row.delay<0?'—':row.delay+' ms'));
      rows.append(stagger(tr,row.attempt+1));
    }
    table.append(rows);section.append(policyTimeline(data),table);return section;
  }
  function tickDeadline(){
    const duration=states.deadline.duration,now=Math.floor(performance.now());
    const result=readDeadline(engine,start,duration,now);
    const phase=result.valid?result.expired?'expired':'running':'invalid';
    const label=result.valid?result.expired?t('Expired','Expirou'):t('Running','Em andamento'):t('Invalid duration','Duração inválida');
    // Create the real countdown view once for this run. Updating text/progress
    // in place preserves both animation progress and assistive-tech focus.
    const firstFrame=!deadlineView;
    if(firstFrame){
      const wrapper=create('div',{class:'effect-deadline','data-phase':phase});
      const title=create('div',{class:'effect-deadline-title'});
      title.append(stagger(resultBadge(result.valid?result.expired?'expired':'running':'failure',label),0));
      const remaining=stagger(create('strong'),1);
      const caption=create('span',{class:'effect-deadline-caption'},t('REMAINING TIME','TEMPO RESTANTE'));
      const flags=stagger(create('span',{class:'effect-deadline-flags'}),3);
      let progress=null;
      const dial=create('div',{class:'effect-dial'});
      const elapsed=create('span',{class:'effect-total'},result.valid?'/ '+duration+' ms':'');
      dial.append(caption,remaining,elapsed);
      wrapper.append(title,dial);
      if(result.valid){
        progress=stagger(create('progress',{max:String(Math.max(1,duration)),'aria-label':t('Remaining deadline time','Tempo restante do prazo')}),2);
        const axis=create('div',{class:'effect-axis','aria-hidden':'true'});
        axis.append(create('i'),create('b'));
        const ticks=create('div',{class:'effect-ticks','aria-hidden':'true'});
        for(let i=0;i<=4;i++)ticks.append(create('span',{},i===4?duration+' ms':String(Math.round(duration*i/4))));
        wrapper.append(progress,axis,ticks);
      }
      wrapper.append(flags);deadlineView={wrapper,title,remaining,progress,flags};
      present(wrapper,result.valid?result.expired?'expired':'deadline':'failure');
    }
    const {wrapper,title,remaining,progress,flags}=deadlineView;
    const phaseChanged=wrapper.dataset.phase!==phase;
    if(phaseChanged){
      wrapper.dataset.phase=phase;title.replaceChildren(resultBadge(result.valid?'expired':'failure',label));
      root.dataset.phase=wrapper.dataset.resultKind=output.dataset.resultKind=result.valid?'expired':'failure';
      updatePlayback(output.dataset.resultKind);
    }
    const time=result.remaining<0?'-':result.remaining+' ms';
    if(remaining.textContent!==time)remaining.textContent=time;
    if(progress){
      progress.value=result.remaining;
      const fraction=duration?Math.max(0,Math.min(1,1-result.remaining/duration)):1;
      wrapper.style.setProperty('--elapsed',(fraction*100)+'%');
      progress.setAttribute('aria-valuetext',time);
    }
    const validity='valid: '+result.valid+'  ·  expired: '+result.expired;
    if(flags.textContent!==validity){
      flags.replaceChildren(create('span',{},'valid: '+result.valid),document.createTextNode('  ·  '),create('span',{},'expired: '+result.expired));
    }
    // A trusted Start authorizes exactly one completion cue. Intermediate
    // 50ms clock ticks are silent, and selecting another tab cancels it.
    if(!result.valid){
      resultCue('failure',deadlineGesture,firstFrame);stop();setStatus('Invalid deadline','Prazo inválido','failure');
    }else if(result.expired){
      if(firstFrame)resultCue(cueFor('expired'),deadlineGesture,true);else terminalCue(cueFor('expired'),deadlineGesture);stop();setStatus('Deadline expired','Prazo expirado','expired');
    }else{
      if(firstFrame)feedback('run',deadlineGesture);
      setStatus('Clock running','Relógio ativo','running');
    }
    return result.valid&&!result.expired;
  }
  // One persistent tile per task. A completion changes only its own tile.
  function visualBoard(s){
    const m=s.mode,race=isRace(m),alarm=scheduleMode(m),pay=m===55,repeat=repeatMode(m);
    const special=stepsFor(s),jobs=special??jobsFor(s);
    const runners=pairRace(m)?['🐢','🏃']:faces;
    const tries=repeat?s.rounds:s.tries,spacing=repeat?s.interval:m===66?0:s.spacing;
    const board=create('div',{class:'effect-live-board'});
    const flow=create('div',{class:'effect-scene effect-live-flow'});
    const track=create('div',{class:'effect-live-track'});
    const hand=create('i');
    const summary=create('div',{class:'effect-live-meta'});
    const label=create('span'),clock=create('span',{'data-effect-elapsed':''});
    summary.append(label,clock);
    const names=special?jobs.map(job=>t(job.name,job.br)):pay?[t('balance','saldo'),t('credit','crédito'),t('payment','pagamento')]:
      pairRace(m)?(pt?['tartaruga','aquiles']:['tortoise','achilles']):race?(pt?['gato','cão','rato','coelho']:animals):(pt?['rio','berlim','tóquio','londres']:cities);
    const cells=[];
    function paint(i,phase,value,message){
      const node=cells[i];
      node.dataset.state=phase;
      const box=create('b');
      if(phase==='waiting'||phase==='skipped'){
        box.innerHTML=glyph('<path stroke="none" fill="currentColor" d="M12 1Q14 1 14 9Q23 10 23 12Q23 14 14 15Q13 23 12 23Q10 23 9 15Q1 14 1 12Q1 10 9 9Q10 1 12 1Z"/>');
      }else if(phase==='running'){
        box.append(create('i',{class:'effect-capsule'}));
      }else if(phase==='interrupted'||phase==='cancelled'){
        box.innerHTML=glyph(resultGlyphs.cancelled);
      }else if(phase==='timeout'){
        box.innerHTML=glyph(resultGlyphs.expired);
        if(message)box.append(create('span',{class:'effect-kaboom','aria-hidden':'true'},message));
      }else if(phase==='failure'||phase==='fatal'){
        errorTile(box,phase,value);
        const bubble=box.querySelector('.effect-kaboom');
        if(message)bubble.textContent=message;else bubble.remove();
      }else{
        box.textContent=value;
        if(String(value).length>6)box.classList.add('long-value');
      }
      if(!node.firstChild)node.append(box);else node.firstChild.replaceWith(box);
      node.title=message||({waiting:t('Waiting','Aguardando'),skipped:t('Skipped','Ignorado'),running:t('Running','Executando'),interrupted:t('Interrupted','Interrompido'),cancelled:t('Cancelled','Cancelado'),timeout:t('Timeout','Prazo esgotado'),fatal:t('Defect','Defeito'),failure:t('Failure','Falha'),success:String(value)})[phase];
      node.setAttribute('aria-label',node.dataset.name+' · '+node.title);
    }
    for(let i=0;i<=jobs.length;i++){
      const last=i===jobs.length;
      if(last)flow.append(create('span',{class:'effect-arrow','aria-hidden':'true'},'➜'));
      const name=last?t('result','resultado'):names[i];
      const node=create('div',{class:'effect-node','data-name':name,role:'img'});
      cells.push(node);paint(i,'waiting');node.append(create('span',{},name));flow.append(node);
    }
    board.append(flow);
    const finalizers=create('div',{class:'effect-finalizers','aria-live':'polite'});
    if(scopeMode(m)){
      finalizers.append(create('span',{},t('Finalizers','Limpeza')));
      board.append(finalizers);
    }
    const total=alarm?Array.from({length:tries},(_,i)=>(repeat?260:360)+(i===tries-1?0:Math.min(2400,spacing*(m===72?2**i:1)))).reduce((a,b)=>a+b,0):1;
    if(alarm){track.append(hand);board.append(track);}
    board.append(summary);
    const elapsed=ms=>{
      clock.textContent=ms+' ms';
      if(alarm)hand.style.left=Math.min(100,100*ms/total)+'%';
    };
    const end=jobs.length;
    function update({i,phase,attempt,result,elapsed:ms,delay,name}){
      if(phase==='released'){
        finalizers.append(create('b',{},'✓ '+(pt?({database:'banco',logger:'log',cleanup:'limpeza'})[name]??name:name)));
        return;
      }
      const value=result?.value;
      const text=race?runners[i]:special&&m!==59?jobs[i].icon:pay?['$58',t('Approved','Aprovado'),'✓'][i]:value+'°';
      const failed=['failure','fatal','timeout'].includes(phase);
      const error=!failed?'':phase==='fatal'?t('Defect!','Defeito!'):jobs[i].msg?t(...jobs[i].msg):
        pay?(i===1?t('Declined!','Recusado!'):t('Gateway Error!','Erro no gateway!')):
        m===72?t('Too close!','Muito perto!'):m===66?t('Declined!','Recusado!'):
        alarm?t('Snooze!','Só mais 5 min!'):race?t('Missed!','Errou!'):t('Offline!','Sem sinal!');
      paint(i,phase,failed?result.status:text,error);
      if(alarm){
        label.textContent=(repeat?t('Run ','Execução '):t('Attempt ','Tentativa '))+attempt+' / '+tries+(delay?'  ·  +'+delay+' ms':'');
        if(phase!=='running'){
          const mark=create('b',{'data-state':phase,title:label.textContent},String(attempt));
          mark.style.left=Math.min(98,100*ms/total)+'%';track.append(mark);
        }
      }
      if(ms!==undefined)elapsed(ms);
    }
    return {board,elapsed,update,
      start(){paint(end,'running');elapsed(0);},
      cancel(){
        cells.forEach((cell,i)=>{if(cell.dataset.state==='running')paint(i,'cancelled');});
        label.textContent=t('Cancelled','Cancelado');
      },
      finish(data){
        const r=data.result;
        const text=race?runners[r.winner]:m===67?'✓ '+r.values.length+'  ✕ '+r.errors.length:
          m===57||m===76?jobs[r.value===42?1:0].icon:m===77&&r.value===42?'42':alarm||m===58||m===75?jobs[0].icon:
          pay||scopeMode(m)||m===68?'✓':'['+r.values.join(', ')+']';
        const phase=scopeMode(m)&&s.scopeCase===3?'interrupted':resultKind(r,data.reason);
        paint(end,phase,r.ok?text:r.status);
        if(!alarm)label.textContent=race&&r.ok?t('Winner · ','Vencedor · ')+names[r.winner]:r.ok?t('Completed','Concluído'):t('Failure','Falha')+' '+r.status;
        if(m===68&&!r.ok)label.textContent=t('Errors','Erros')+' · '+r.errors.join(', ');
        if(m===58&&!r.ok)label.textContent=t('Timeout','Prazo esgotado')+' · '+s.limitMs+' ms';
        if((m===57||m===76||m===77)&&r.ok&&r.value===42)label.textContent=t('Recovered','Recuperado');
        if(scopeMode(m)&&s.scopeCase===3)label.textContent=t('Interrupted','Interrompido');
        elapsed(data.elapsedMs);
      }
    };
  }
  const stageClips=new Set();
  function silenceStages(){
    for(const clip of stageClips)clip.pause();
    stageClips.clear();
  }
  function stageSound(step,event){
    if(muted||!event?.isTrusted||!['success','failure','fatal','timeout','interrupted','released'].includes(step.phase))return;
    const tone=step.phase==='fatal'?'fatal':['failure','timeout'].includes(step.phase)?'failure':step.phase==='interrupted'?'run':'click';
    const clip=new Audio(versionedAsset(cueAssetName(tone)).href);
    clip.volume=step.phase==='interrupted'?.13:.54;
    clip.preservesPitch=false;
    clip.playbackRate=step.phase==='failure'?1.24:.95+.13*((step.attempt??step.i??0)%5);
    stageClips.add(clip);
    const done=()=>stageClips.delete(clip);
    clip.addEventListener('ended',done,{once:true});
    clip.addEventListener('error',done,{once:true});
    clip.play().catch(done);
  }
  let liveBoard=null;
  async function startVisual(event){
    const state={...states.outcome};
    const controller=new AbortController(),startTime=performance.now();
    browserRun=controller;
    const view=visualBoard(state);liveBoard=view;
    present(view.board,'running');view.start();
    cancel.hidden=false;cancel.disabled=false;
    setStatus('Running','Executando','running');feedback('run',event);
    browserClock=setInterval(()=>view.elapsed(Math.floor(performance.now()-startTime)),50);
    try{
      const data=await runBrowserPlan(engine,state,controller.signal,step=>{
        if(browserRun!==controller)return;
        view.update(step);stageSound(step,event);
      });
      if(browserRun!==controller)return;
      // Give the last task its own beat before revealing the aggregate.
      clearInterval(browserClock);browserClock=null;
      await checkedDelay(155,controller.signal);
      if(browserRun!==controller)return;
      browserRun=null;liveBoard=null;stop();
      view.finish(data);
      const kind=scopeMode(state.mode)&&state.scopeCase===3?'cancelled':resultKind(data.result,data.reason);
      root.dataset.phase=output.dataset.resultKind=view.board.dataset.resultKind=kind;
      updatePlayback(kind);
      const details=create('dl',{class:'effect-values'});
      for(const [key,value] of Object.entries(data.result.info)){
        const entry=create('div');entry.append(create('dt',{},key),create('dd',{},String(value)));details.append(entry);
      }
      view.board.append(details);
      resultStatus(kind,true);terminalCue(cueFor(kind),event);
    }catch(error){
      if(browserRun!==controller||error.name==='AbortError')return;
      stop();present(create('p',{class:'effect-error'},t('Execution failed.','Falha na execução.')),'failure');
      setStatus('Error','Erro','failure');console.error(error);
    }
  }
  function readyBrowser(){
    present(scene(null,'waiting'),'idle');setStatus('Ready','Pronto');
  }
  async function startBrowser(event){
    const controller=new AbortController(),state={...states.outcome};browserRun=controller;
    const start=performance.now();
    const wrapper=create('div',{class:'effect-browser-pending'});
    const title=resultBadge('running',t('Running in browser','Executando no navegador'));
    const elapsed=create('span',{'data-effect-elapsed':''},'0 ms');
    const line=create('div',{class:'effect-browser-elapsed'});
    line.append(create('span',{},t('Elapsed time','Tempo decorrido')),elapsed);
    const progress=create('progress',{'aria-label':t('Browser execution','Execução no navegador')});
    const limit=state.mode===16?state.duration:state.mode===21?Math.min(state.duration,state.timeout):[17,30].includes(state.mode)&&state.pending?state.timeout:0;
    if(boundedMs(limit)&&limit>0){progress.max=limit;progress.value=0;}
    wrapper.append(scene(null,'waiting'),title,line,progress);
    present(wrapper,'deadline');setStatus('Browser running','Navegador executando','running');
    cancel.hidden=false;cancel.disabled=false;
    feedback('run',event);
    browserClock=setInterval(()=>{
      const ms=Math.floor(performance.now()-start);elapsed.textContent=ms+' ms';
      if(progress.hasAttribute('value'))progress.value=Math.min(ms,limit);
    },50);
    try{
      const data=await runBrowserPlan(engine,state,controller.signal,(attempt,delay)=>{
        line.firstChild.textContent=t('Attempt ','Tentativa ')+attempt+' · +'+delay+' ms';
      });
      if(browserRun!==controller)return;
      browserRun=null;stop();
      const result={...data.result,elapsedMs:data.elapsedMs},kind=resultKind(result,data.reason);
      present(outcomePanel(result,kind),kind);resultStatus(kind,true);terminalCue(cueFor(kind),event);
    }catch(error){
      if(browserRun!==controller||error.name==='AbortError')return;
      browserRun=null;stop();
      present(create('p',{class:'effect-error'},t('Browser execution unavailable.','Execução no navegador indisponível.')),'failure');setStatus('Error','Erro','failure');terminalCue('failure',event);console.error(error);
    }
  }
  function evaluate(event=null,explicitRun=false){
    if(!engine)return;
    stop();refreshCode();
    if(tab==='outcome'&&visualModes.has(states.outcome.mode)){
      if(explicitRun)void startVisual(event);
      else{present(visualBoard(states.outcome).board,'idle');setStatus('Ready','Pronto');if(event?.isTrusted)feedback('click',event);}
      return;
    }
    if(tab==='outcome'&&browserAsync.has(states.outcome.mode)){
      if(explicitRun)void startBrowser(event);else{readyBrowser();if(event?.isTrusted)feedback('click',event);}return;
    }
    try{
      if(tab==='deadline'){
        start=Math.floor(performance.now());deadlineView=null;
        deadlineGesture=event?.isTrusted&&!muted?event:null;
        if(tickDeadline())timer=window.setInterval(tickDeadline,50);
      }else if(tab==='retry'){
        const data=readRetry(engine,states.retry);
        present(retryPanel(data),data.valid?'success':'failure');
        setStatus(data.valid?'WASM · Policy valid':'WASM · Invalid policy',data.valid?'WASM · Política válida':'WASM · Política inválida',data.valid?'success':'failure');
        resultCue(data.valid?'success':'failure',event,explicitRun);
      }else{
        const result=tab==='outcome'?readExample(engine,states.outcome):readOutcome(engine,states[tab],true);
        const kind=resultKind(result);present(outcomePanel(result,kind),kind);resultStatus(kind);
        resultCue(cueFor(kind),event,explicitRun);
      }
    }catch(error){
      stop();present(create('p',{class:'effect-error'},t('Execution unavailable.','Execução indisponível.')),'failure');setStatus('Error','Erro','failure');resultCue('failure',event,explicitRun);console.error(error);
    }
  }
  function select(next,event){
    if(!fields[next])return;stop();tab=next;root.dataset.tab=tab;
    description.textContent=labels[tab].description[pt?1:0];
    note.textContent=labels[tab].note[pt?1:0];
    find('[data-effect-run] span').textContent=tab==='deadline'?t('Start deadline','Iniciar prazo'):t('Run example','Executar exemplo');
    renderFields();refreshCode();
    if(tab==='deadline'){
      present(create('p',{},t('Press Start deadline to begin.','Pressione Iniciar prazo para começar.')),'idle');setStatus('Ready','Pronto');
    }else evaluate(event);
  }
  run.addEventListener('click',event=>{
    // Capture pending edits even if the browser did not dispatch change.
    for(const control of options.querySelectorAll('[data-effect-field]')){
      const min=control.min===''||control.min===undefined?undefined:Number(control.min),max=control.max===''||control.max===undefined?undefined:Number(control.max);
      states[tab][control.dataset.effectField]=integer(control.value,min,max);
      control.value=String(states[tab][control.dataset.effectField]);
    }
    hideUnused();evaluate(event,true);
  });
  cancel.addEventListener('click',event=>{if(!browserRun)return;
    const view=liveBoard;stop();
    if(view){
      view.cancel();root.dataset.phase=output.dataset.resultKind=view.board.dataset.resultKind='cancelled';
      updatePlayback('cancelled');
      setStatus('Cancelled','Cancelado','cancelled');feedback('click',event);run.focus();return;
    }
    const cancelled=create('div',{class:'effect-cancelled'});cancelled.append(resultBadge('cancelled'),create('p',{},t('Browser example cancelled. No terminal Effect result was produced.','Exemplo do navegador cancelado. Nenhum resultado final de Effect foi produzido.')));
    present(cancelled,'cancelled');setStatus('Cancelled','Cancelado','cancelled');feedback('click',event);run.focus();
  });
  reset.addEventListener('click',event=>{feedback('click',event);states[tab]={...initial[tab],mode:states[tab].mode};tools.dataset.key='';select(tab);});
  copy.addEventListener('click',async event=>{
    feedback('click',event);
    try {
      if(!navigator.clipboard)throw Error('clipboard unavailable');
      await navigator.clipboard.writeText(codeText);setStatus('Code copied','Código copiado');
    }catch{
      const selection=window.getSelection(),range=document.createRange();
      range.selectNodeContents(code);selection.removeAllRanges();selection.addRange(range);setStatus('Code selected','Código selecionado');
    }
  });
  window.addEventListener('pagehide',()=>{stop();cancelAudio();},{once:true});
  try{
    const highlighter=await import(versionedAsset('./effect-playground-highlight.js').href);highlight=highlighter.highlight;
    const response=await fetch(versionedAsset('./effect-playground.wasm'));
    if(!response.ok)throw Error('WASM returned '+response.status);
    const wasm=await WebAssembly.instantiate(await response.arrayBuffer());engine=wasm.instance.exports;
    const runtime=await import(versionedAsset('./effect-runtime.js').href);
    const companion=installCompanion(runtime);
    const catalog=exampleLibrary(runtime,pt);
    const library=create('div',{class:'effect-library'});
    const hint=t('Search or choose an example','Buscar ou escolher exemplo');
    const search=create('input',{type:'search',placeholder:hint,'aria-label':hint,autocomplete:'off',spellcheck:'false',role:'combobox','aria-keyshortcuts':'/','aria-controls':'effect-methods','aria-expanded':'false','aria-autocomplete':'list'});
    const glass=create('span',{class:'effect-glass','aria-hidden':'true'});
    glass.innerHTML=glyph('<circle cx="10.5" cy="10.5" r="6.8"/><path d="m16 16 5 5"/>');
    const results=create('div',{id:'effect-methods',role:'listbox','aria-label':hint,class:'effect-matches'});
    const popup=create('div',{class:'effect-popup',hidden:''});
    const filterBar=create('div',{class:'effect-category-bar'});
    const category=create('select',{'aria-label':t('Filter by category','Filtrar por categoria'),'aria-controls':'effect-methods'});
    category.append(create('option',{value:''},t('All categories','Todas as categorias')));
    const categories=[...new Set(catalog.map(item=>item.group))];
    categories.sort((a,b)=>a.localeCompare(b,pt?'pt-BR':'en'));
    for(const group of categories)category.append(create('option',{value:group},group));
    const count=create('span',{class:'effect-count','aria-live':'polite'});
    filterBar.append(category,count);
    popup.append(filterBar,results);
    const shortcut=create('kbd',{'aria-hidden':'true'},'/');
    library.append(glass,search,shortcut,popup);
    find('.effect-playground-header').insertBefore(library,find('.effect-header-tools'));
    let active=-1,matches=[];
    function closeResults(){
      popup.hidden=results.hidden=true;active=-1;
      search.setAttribute('aria-expanded','false');
      search.removeAttribute('aria-activedescendant');
    }
    function highlightResult(index,scroll=true){
      const items=results.querySelectorAll('button');
      if(!items.length)return;
      active=(index+items.length)%items.length;
      items.forEach((el,i)=>el.setAttribute('aria-selected',String(i===active)));
      search.setAttribute('aria-activedescendant',items[active].id);
      if(scroll)items[active].scrollIntoView({block:'nearest'});
    }
    function resetSearch(){
      search.value='';category.value='';closeResults();
    }
    function choose(item,event){
      resetSearch();
      tools.dataset.key='';toggleParams(false);
      companion.switchTo(item,event);
      (item.sample?find('.effect-rt-run'):run).focus({preventScroll:true});
    }
    function filterExamples(){
      matches=searchExamples(catalog,search.value,category.value);
      results.replaceChildren();active=-1;search.removeAttribute('aria-activedescendant');
      count.textContent=String(matches.length);
      count.setAttribute('aria-label',t('Matching examples','Exemplos encontrados')+' '+matches.length);
      let group,section;
      for(const [i,item] of matches.entries()){
        if(group!==item.group){
          group=item.group;
          section=create('div',{role:'group','aria-label':group});
          if(!category.value)section.append(create('strong',{'aria-hidden':'true'},group));
          results.append(section);
        }
        const link=create('button',{type:'button',id:'effect-match-'+i,role:'option',tabindex:'-1','data-kind':item.tab,'data-id':item.mode??item.sample.id});
        link.innerHTML=glyph(operationIcons[item.mode]??operationIcons[item.tab==='fx'?12:14]);
        const text=create('span');
        text.append(create('b',{},item.name),create('small',{},item.description));
        link.append(text);
        link.addEventListener('pointerdown',event=>{if(event.pointerType==='mouse')event.preventDefault();});
        link.addEventListener('click',event=>choose(item,event));
        section.append(link);
      }
      if(!matches.length)results.append(create('span',{},category.value
        ?t('No matches here. Try all categories.','Nada nesta categoria. Tente todas as categorias.')
        :t('No matching examples','Nenhum exemplo encontrado')));
      popup.hidden=results.hidden=false;results.scrollTop=0;search.setAttribute('aria-expanded','true');
      highlightResult(0,false);
    }
    category.addEventListener('change',filterExamples);
    category.addEventListener('keydown',event=>{
      if(event.key==='Escape'){event.preventDefault();search.focus();resetSearch();}
    });
    search.addEventListener('input',filterExamples);
    search.addEventListener('focus',filterExamples);
    library.addEventListener('click',event=>{
      if(!popup.contains(event.target)&&results.hidden){
        search.focus();if(results.hidden)filterExamples();
      }
    });
    search.addEventListener('keydown',event=>{
      if(event.key==='Enter'&&!event.isComposing&&!event.ctrlKey&&!event.metaKey){
        event.preventDefault();
        if(results.hidden)filterExamples();
        else {
          if(matches[active])choose(matches[active],event);
        }
      }
      if(event.key==='Escape'){event.preventDefault();resetSearch();}
      if(event.key==='ArrowDown'||event.key==='ArrowUp'){
        event.preventDefault();
        if(results.hidden)filterExamples();else highlightResult(active+(event.key==='ArrowDown'?1:-1));
      }
    });
    document.addEventListener('pointerdown',event=>{if(!library.contains(event.target))resetSearch();});
    document.addEventListener('focusin',event=>{if(!library.contains(event.target))resetSearch();});
    document.addEventListener('keydown',event=>{
      if(event.key!=='/'||event.ctrlKey||event.altKey||event.metaKey||event.isComposing||event.defaultPrevented||event.target.closest?.('input,select,textarea,[contenteditable]'))return;
      const box=root.getBoundingClientRect();
      if(box.top<innerHeight&&box.bottom>0){event.preventDefault();search.focus();search.select();}
    },{capture:true});
    root.addEventListener('keydown',event=>{
      if((event.ctrlKey||event.metaKey)&&event.key==='Enter'&&!run.disabled){
        event.preventDefault();if(companion.active())companion.play(event);else run.click();
      }
    });
    run.title=t('Run · Ctrl/⌘ + Enter','Executar · Ctrl/⌘ + Enter');
    cancel.title=t('Cancel','Cancelar');
    resetSearch();
    const query=new URL(location.href).searchParams.get('effect')??'all';
    const chosen=resolveExample(catalog,query);
    run.disabled=reset.disabled=copy.disabled=false;
    companion.switchTo(chosen);
  }catch(error){
    stop();description.textContent=t('The WebAssembly engine could not load. The documentation examples below remain available.','Não foi possível carregar o motor WebAssembly. Os exemplos da documentação abaixo continuam disponíveis.');
    setStatus('Engine unavailable','Motor indisponível');
    console.error(error);
  }
}

if(typeof document!=='undefined')for(const root of document.querySelectorAll('[data-effect-playground]'))mount(root);
