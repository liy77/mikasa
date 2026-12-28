// Recipes contain only method names and integer arguments. The actual operations
// run inside the same bounded native service compiled into the WASM adapter.
const methods = {
  succeed: 10,
  fail: 11,
  die: 12,
  map_eager: 13,
  map_error_eager: 14,
  map_both_eager: 15,
  catch_eager: 16,
  match_eager: 17,
  match_cause_eager: 18,
  flip: 19,
  succeed_none: 20,
  succeed_some: 21,
  option: 22,
  from_nullish_or: 23,
  get_or_else: 24,
  is_some: 25,
  as_some: 26,
  transpose_option: 27,
  catch_no_such_element: 28,
  fail_reason: 29,
  catch_reason: 30,
  catch_reasons: 31,
  unwrap_reason: 32,
  fail_cause: 33,
  catch_filter: 34,
  catch_cause_filter: 35,
  tap_cause_if: 36,
  tap_cause_filter: 37,
  on_error_filter: 38,
  on_exit_filter: 39,
  bind_to: 40,
  bind: 41,
  let_value: 42,
  binding: 43,
  result: 44,
  suspend: 50,
  plan_map: 51,
  plan_service: 52,
  plan_fail: 53,
  plan_read: 54,
  plan_write: 55,
  plan_recover: 56,
  plan_log: 57,
  plan_input: 58,
  run_sync: 59,
  flat_map_eager: 60,
  flatten: 61,
  zip: 62,
  zip_at: 63,
  gen: 64,
  run_sync_exit: 65,
  run_sync_with: 66,
  run_sync_exit_with: 67,
  match_effect_eager: 68,
  match_cause_effect_eager: 69,
  cached: 70,
  cached_with_ttl: 71,
  invalidate: 72,
  cache_hits: 73,
  with_execution_plan: 74,
  request: 75,
  request_unsafe: 76,
  clear_requests: 77,
  replicate: 78,
  repeat_or_else: 79,
  schedule: 80,
  schedule_from: 81,
  timed: 82,
  clock: 83,
  advance: 84,
  timeout_option: 85,
  never: 86,
  yield_now: 87,
  yield_now_with: 88,
  provide_service: 90,
  provide_service_effect: 91,
  service: 92,
  service_option: 93,
  update_service: 94,
  context: 95,
  provide_context: 96,
  set_context: 97,
  update_context: 98,
  context_with: 99,
  update_service_scoped: 100,
  open_scope: 101,
  add_finalizer: 102,
  acquire_release: 103,
  acquire_disposable: 104,
  close_scope: 105,
  scoped_with: 106,
  release_count: 107,
  layer: 108,
  provide: 109,
  ref_set: 110,
  ref_get: 111,
  ref_update: 112,
  compare_and_set: 113,
  tx_begin: 114,
  tx_set: 115,
  tx_get: 116,
  tx_retry: 117,
  tx_commit: 118,
  tx_rollback: 119,
  semaphore: 120,
  acquire: 121,
  release: 122,
  deferred: 123,
  resolve: 124,
  reject: 125,
  await_deferred: 126,
  queue: 127,
  offer: 128,
  take: 129,
  queue_size: 130,
  shutdown: 131,
  subscribe: 132,
  publish: 133,
  receive: 134,
  unsubscribe: 135,
  stream: 136,
  stream_map: 137,
  stream_filter: 138,
  stream_take: 139,
  stream_drop: 140,
  stream_fold: 141,
  stream_at: 142,
  stream_to_queue: 143,
  head: 144,
  find_first_filter: 145,
  filter_map_effect: 146,
  schema: 147,
  decode: 148,
  encode: 149,
  fork_child: 150,
  fork_detach: 151,
  fork_scoped: 152,
  fork_in: 153,
  fiber_id: 154,
  join: 155,
  interrupt_fiber: 156,
  await_all_children: 157,
  with_supervisor: 158,
  completed: 159,
  interruptible: 160,
  uninterruptible: 161,
  interruptible_mask: 162,
  uninterruptible_mask: 163,
  restore_mask: 164,
  abort_signal: 165,
  run_fork: 166,
  run_fork_with: 167,
  run_promise: 168,
  run_promise_with: 169,
  run_promise_exit: 170,
  run_promise_exit_with: 171,
  callback: 172,
  effectify: 173,
  run_callback: 174,
  run_callback_with: 175,
  with_fiber: 176,
  with_fiber_succeed: 177,
  forever: 178,
  with_logger: 180,
  annotate_logs: 181,
  annotate_logs_scoped: 182,
  log_with_level: 183,
  log_trace: 184,
  log_debug: 185,
  log_info: 186,
  log_warning: 187,
  log_error: 188,
  log_fatal: 189,
  log: 190,
  log_count: 191,
  log_at: 192,
  log_annotation: 193,
  with_log_span: 194,
  with_tracer: 195,
  with_tracer_timing: 196,
  make_span: 197,
  make_span_scoped: 198,
  current_span: 199,
  current_parent_span: 200,
  annotate_current_span: 201,
  span_annotation: 202,
  link_spans: 203,
  span_links: 204,
  with_parent_span: 205,
  end_span: 206,
  with_span: 207,
  with_span_scoped: 208,
  use_span: 209,
  span_duration: 210,
  track: 211,
  track_duration: 212,
  track_successes: 213,
  track_errors: 214,
  track_defects: 215,
  metric: 216,
  with_error_reporting: 217,
  error_count: 218,
  log_level: 219,
  log_span: 220,
  log_time: 221,
  span_label: 222,
  clock_with: 223,
  on_exit_primitive: 224,
  tx: 225,
  annotate_spans: 226,
  span_annotations: 227,
  is_effect: 228,
  fail_sync: 229,
  fail_cause_sync: 230,
  fn_traced: 231,
  fn_untraced: 232,
  fn_untraced_eager: 233,
  match_value: 234,
  match_cause: 235,
};

export const catalog = [
  ["values","create","Preserve zero inside an option","Preserve o zero dentro de uma opção","succeed_none;is_some;succeed_some 0;is_some;get_or_else n"],
  ["suspend","create","Delay the write until the plan runs","Adie a gravação até executar o plano","suspend 1 n;plan_map 2 2;plan_write 0;ref_get 0;run_sync 1 0;ref_get 0"],
  ["nullable","create","Supply a fallback for missing values","Use uma alternativa quando faltar um valor","from_nullish_or 0 n;catch_no_such_element n;as_some;transpose_option 0;get_or_else 99"],
  ["callbacks","create","Pass the response to a callback plan","Passe a resposta ao plano de retorno","suspend 2 0;plan_input;plan_map 0 1;effectify 0 n;callback 2"],
  ["compose","create","Feed one plan into the next","Passe a saída de um plano ao próximo","suspend 1 n;suspend 2 0;plan_input;plan_map 2 3;gen 1 2;flat_map_eager 2"],
  ["eager","create","Transform the current result immediately","Transforme o resultado atual na hora","succeed n;map_eager 2 2;map_both_eager 1 -4;fail -3;map_error_eager -7;catch_eager n"],
  ["bindings","create","Keep an intermediate value by key","Guarde um valor intermediário por chave","succeed n;bind_to 1;bind 2 10;let_value 3 100;binding 2"],
  ["types","create","Observe a failure as a status","Leia o status de uma falha","fail -7;result;succeed n;option;is_some"],
  ["zip","create","Read two results in input order","Leia duas saídas na ordem de entrada","suspend 1 n;suspend 2 42;zip 1 2;zip_at 1;zip_at 0"],
  ["flatten","create","Use a result as a plan identifier","Use um resultado como identificador de plano","suspend 1 n;plan_map 0 1;succeed 1;flatten"],
  ["fn","create","Invoke a named plan with and without tracing","Execute o mesmo plano com e sem rastreamento","suspend 1 0;plan_input;plan_map 0 1;is_effect 1;fn_traced 1 n;fn_untraced 1 n;fn_untraced_eager 1"],
  ["errors","errors","Recover only a matching error range","Recupere apenas os erros da faixa escolhida","fail -7;catch_filter -9 -6;map_eager 0 n;die -5;catch_cause_filter -5 -5;catch_eager n"],
  ["reasons","errors","Route a failure by its reason","Escolha uma saída pelo motivo do erro","fail_reason -7 2;catch_reason 2 n;fail_reason -7 3;catch_reasons 2 3"],
  ["unwrap","errors","Extract a nested reason by tag","Extraia o motivo de um erro pela etiqueta","fail_reason -7 -12;unwrap_reason -7;catch_eager n"],
  ["match","errors","Select handlers for errors and defects","Escolha o tratamento de erros e defeitos","fail -5;match_eager n 0;die -5;match_cause_eager n 0"],
  ["handlers","errors","Select and run a recovery plan","Escolha e execute o plano de recuperação","suspend 1 n;suspend 2 9;fail -3;match_effect_eager 1 2;die -4;match_cause_effect_eager 1 2"],
  ["tap","errors","Log a cause without erasing it","Registre a causa preservando a falha","fail_cause -6 1;tap_cause_if -6 n;tap_cause_filter -7 -5;log_count;log_at 0"],
  ["recover","errors","Flip a failure and recover a plan","Inverta uma falha e recupere um plano","fail -7;flip;suspend 1 0;plan_fail -5;plan_recover n;run_sync 1 0"],
  ["conditions","errors","Run a transform above the threshold","Transforme o valor a partir do limite","suspend 1 0;plan_input;plan_map 2 2;succeed n;filter_map_effect 3 1;catch_eager 0"],
  ["filters","errors","Observe selected failures and exits","Observe falhas e saídas selecionadas","fail -8;on_error_filter -9 -1;on_exit_filter -9 0;log_count;log_at 1"],
  ["partition","errors","Keep the readings above a threshold","Mantenha as leituras a partir do limite","stream n 6;stream_filter 5;stream_fold 0 0"],
  ["selection","errors","Choose the first qualifying reading","Escolha a primeira leitura válida","stream n 5;head;find_first_filter 5"],
  ["schema","errors","Check a value against an integer range","Valide um valor dentro de uma faixa inteira","schema 1 10;decode n;encode n;catch_eager 0"],
  ["cause","errors","Construct an error or defect from a plan","Crie um erro ou defeito a partir de um plano","suspend 1 -7;fail_sync 1;match_value n 0;fail_cause_sync 1 1;match_cause n 0"],
  ["race","time","Apply a deadline to an optional value","Aplique um prazo a um valor opcional","succeed n;timeout_option n 10;is_some;get_or_else 0"],
  ["retry","time","Switch plans when the first fails","Troque de plano se o primeiro falhar","suspend 1 0;plan_fail -7;suspend 2 n;with_execution_plan 1 2"],
  ["loops","time","Repeat a plan with a limit","Repita o plano com um limite","suspend 1 n;plan_log 2;replicate 1 3;log_count"],
  ["repeat","time","Recover when a repeated plan fails","Recupere uma falha durante a repetição","suspend 1 0;plan_fail -8;repeat_or_else 3 n"],
  ["schedule","time","Accumulate on a fixed schedule","Acumule com intervalos fixos","suspend 1 0;plan_input;plan_map 0 n;schedule_from 2 5;schedule 1 3;clock"],
  ["ttl","time","Read the cache before and after expiry","Leia o cache antes e depois da expiração","suspend 1 0;plan_read 1;ref_set 1 n;cached_with_ttl 1 10;ref_update 1 1;cached_with_ttl 1 10;advance 10;cached_with_ttl 1 10"],
  ["cache","time","Invalidate a cached result","Invalide um resultado em cache","suspend 1 n;cached 1;cached 1;invalidate 1;cache_hits"],
  ["clock","time","Measure logical time across yields","Meça o tempo lógico entre pausas","suspend 1 0;timed 1 n;yield_now;yield_now_with 2;clock"],
  ["budget","time","Stop a loop at the execution budget","Interrompa o laço ao atingir o orçamento","suspend 1 n;plan_log 2;forever 1 3;log_count"],
  ["pending","time","Observe a pending result at a deadline","Observe um resultado pendente no prazo","never;advance n;join 1;interrupt_fiber 1;join 1;option;get_or_else n"],
  ["clockWith","time","Use the logical clock as a plan input","Use o relógio lógico como entrada de um plano","suspend 1 0;plan_input;plan_map 0 1;advance n;clock_with 1"],
  ["fork","concurrency","Join children and detached work separately","Aguarde filhos e tarefas independentes em separado","suspend 1 n;fork_child 1 5;fork_detach 1 12;fiber_id;await_all_children;clock;join 2"],
  ["cancel","concurrency","Interrupt a child before it can write","Interrompa o filho antes de ele gravar","suspend 1 n;plan_write 1;fork_child 1 10;interrupt_fiber 1;abort_signal;join 1;catch_eager 0"],
  ["masks","concurrency","Restore the previous interruption policy","Restaure a política de interrupção anterior","suspend 1 n;interruptible;uninterruptible_mask;fork_child 1 10;restore_mask;interrupt_fiber 1;join 1"],
  ["interrupt","concurrency","Temporarily allow interruption","Permita a interrupção temporariamente","suspend 1 n;uninterruptible;interruptible_mask;fork_child 1 10;restore_mask;interrupt_fiber 1;join 1;catch_eager 0"],
  ["state","concurrency","Commit a transaction atomically","Confirme uma transação de forma atômica","ref_set 0 n;tx_begin;tx_set 0 42;ref_get 0;tx_get 0;tx_commit;ref_get 0"],
  ["conflict","concurrency","Detect a concurrent write and restart","Detecte uma gravação concorrente e recomece","ref_set 0 n;tx_begin;tx_set 0 10;ref_update 0 1;tx_commit;tx_retry;tx_get 0;tx_rollback;ref_get 0"],
  ["compare","concurrency","Replace a reference only if it matches","Substitua uma referência se o valor coincidir","ref_set 0 n;compare_and_set 4 42;ref_get 0"],
  ["stream","concurrency","Double a stream and drain a FIFO queue","Dobre um fluxo e consuma a fila em ordem","stream n 3;stream_map 2 2;queue 3;stream_to_queue;take;take;take"],
  ["slice","concurrency","Drop the first reading and keep two","Descarte a primeira leitura e mantenha duas","stream n 5;stream_drop 1;stream_take 2;stream_at 1"],
  ["capacity","concurrency","Observe a full queue and close it","Observe uma fila cheia e encerre o uso","queue 1;offer n;offer 9;queue_size;take;shutdown"],
  ["deferred","concurrency","Resolve once and reject a second write","Resolva uma vez e recuse a segunda gravação","deferred;await_deferred;resolve n;reject -7;await_deferred"],
  ["semaphore","concurrency","Reserve and return permits","Reserve e devolva permissões","semaphore 2;acquire 2;acquire 1;release 2;acquire 1;release 1"],
  ["pubsub","concurrency","Deliver to two independent subscribers","Entregue a dois assinantes independentes","subscribe;subscribe;publish n;receive 1;unsubscribe 1;receive 2"],
  ["atomic","concurrency","Undo a reference write after a failed plan","Desfaça a gravação após uma falha no plano","ref_set 1 n;suspend 1 9;plan_write 1;plan_fail -7;tx 1 0;ref_get 1"],
  ["release","scope","Run finalizers in reverse order","Execute as limpezas em ordem inversa","suspend 1 n;plan_log 2;suspend 2 42;plan_log 2;open_scope;add_finalizer 1;add_finalizer 2;close_scope;log_at 0;log_at 1"],
  ["disposable","scope","Register cleanup after acquisition","Registre a limpeza após adquirir o recurso","suspend 1 n;suspend 2 0;plan_log 2;open_scope;acquire_disposable 1 2;close_scope;release_count"],
  ["finalizers","scope","Release an acquired resource exactly once","Libere o recurso adquirido uma única vez","suspend 1 n;suspend 2 0;open_scope;acquire_release 1 2;close_scope;release_count"],
  ["scope","scope","Cancel workers when a scope closes","Cancele tarefas ao fechar um escopo","suspend 1 n;open_scope;fork_scoped 1 20;fork_in 1 1;close_scope;join 1;catch_eager 0"],
  ["local","scope","Isolate a service override","Isole a alteração de um serviço","provide_service 1 n;open_scope;update_service_scoped 1 2;service 1;close_scope;service 1"],
  ["services","scope","Build a service from a layer","Construa um serviço a partir de uma camada","suspend 1 n;plan_map 2 2;layer 5 1;provide 5;service 5"],
  ["context","scope","Snapshot and restore dependencies","Salve e restaure dependências","provide_service 1 n;context;update_service 1 10;set_context 0;service 1"],
  ["merge","scope","Merge two service environments","Combine dois ambientes de serviços","provide_service 1 n;context;update_context 0 2;provide_context 0;service_option 1;get_or_else 0"],
  ["plan","scope","Provide a service from a deferred plan","Forneça um serviço com um plano adiado","suspend 1 n;provide_service_effect 2 1;suspend 3 0;plan_service 2;scoped_with 3"],
  ["inject","scope","Inject a service into a plan","Injete o serviço em um plano","provide_service 1 n;suspend 1 0;plan_input;plan_map 0 1;context_with 1 1"],
  ["resolver","scope","Deduplicate requests by key and plan","Elimine requisições repetidas por chave e plano","suspend 1 0;plan_input;plan_log 2;request n 1;request n 1;request_unsafe n 1;clear_requests;log_count"],
  ["exit","scope","Pass the exit status to a cleanup plan","Passe o status de saída ao plano de limpeza","suspend 1 0;plan_input;plan_log 2;fail -7;on_exit_primitive 1;log_at 0"],
  ["sync","runtime","Run synchronously with a service","Execute de forma síncrona com um serviço","provide_service 1 n;suspend 1 0;plan_input;run_sync 1 n;run_sync_exit 1 0;run_sync_exit_with 1 1;run_sync_with 1 1"],
  ["promises","runtime","Await a scheduled plan and inspect its exit","Aguarde um plano agendado e confira sua saída","provide_service 1 n;suspend 1 0;plan_input;run_promise_exit 1;run_promise_exit_with 1 1;run_promise 1;run_promise_with 1 1"],
  ["runners","runtime","Launch two fibers and join by ID","Inicie duas fibras e aguarde pelo ID","provide_service 1 n;suspend 1 0;plan_input;run_fork 1;run_fork_with 1 1;with_fiber_succeed 1;with_fiber 2 1"],
  ["handler","runtime","Use another plan as a callback","Use outro plano como retorno","suspend 1 n;suspend 2 0;plan_input;plan_map 2 2;run_callback 1 2"],
  ["serviceCallback","runtime","Run a callback with a service","Execute o retorno com um serviço","provide_service 1 n;suspend 1 0;plan_input;run_callback_with 1 1"],
  ["supervise","runtime","Count completed children","Conte as tarefas concluídas","suspend 1 n;with_supervisor 1;fork_child 1 5;fork_child 1 10;advance 6;completed;await_all_children;completed"],
  ["logs","runtime","Filter log levels and retain metadata","Filtre níveis de log e preserve os metadados","with_logger 2;annotate_logs 1 n;log_trace 1;log_debug 2;log_info 3;log_warning 4;log_error 5;log_fatal 6;log_count;log_annotation 1"],
  ["logscope","runtime","Read metadata attached to a scoped event","Consulte os metadados de um evento no escopo","open_scope;annotate_logs_scoped 1 n;with_log_span 9;log_with_level 3 n;log n;close_scope;log_level 1;log_span 1;log_time 1"],
  ["tracing","runtime","Trace a child span and its links","Rastreie o trecho filho e seus vínculos","with_tracer 1;make_span 8;make_span 9;current_parent_span;annotate_current_span 1 n;span_annotation 1;link_spans 1;span_links;current_span;end_span;end_span;span_label 2"],
  ["spans","runtime","Collect a duration on scope exit","Meça a duração ao fechar o escopo","with_tracer_timing 1;open_scope;make_span_scoped 2;advance n;close_scope;span_duration 1"],
  ["parent","runtime","Choose a parent span for a plan","Escolha o trecho pai de um plano","suspend 1 n;make_span 4;with_parent_span 1;with_span 5 1;open_scope;with_span_scoped 6 1;use_span 1;close_scope;end_span"],
  ["metrics","runtime","Count success, failure and defects","Conte sucessos, falhas e defeitos","with_error_reporting 1;succeed n;track_successes 1;fail -7;track_errors 2;die -8;track_defects 3;track 1 n;metric 1;error_count"],
  ["duration","runtime","Add elapsed time to a metric","Some o tempo decorrido a uma métrica","make_span 1;advance n;end_span;track_duration 1 1;metric 1"],
  ["annotations","runtime","Apply default annotations to new spans","Aplique anotações padrão aos próximos trechos","annotate_spans 1 n;make_span 9;span_annotations;span_annotation 1;end_span"],
].map(([id,group,en,pt,recipe])=>{
  const steps=recipe.split(';').map(call=>call.split(' '));
  const names=[...new Set(steps.map(([method])=>method))];
  return {id,group,en,pt,steps,names};
});

// Each source prints the same three values produced by the compiled lesson.
export const typedCatalog=[
  ["map","Map a price with a captured fee","Some a taxa capturada e dobre o preço","n access map",`fee = 3
price = Fx::access::<int,int,int>(|env| env + fee)
total = price.map::<int>(|x| x * 2)
println(n)
println(price.fold::<int>(n, |e| e, |x| x))
println(total.fold::<int>(n, |e| e, |x| x))`],
  ["bool","Change the success type to bool","Transforme o sucesso de int em bool","n limit map",`limit = 10
base = Fx::succeed::<int,int,int>(n)
check = base.map::<bool>(|x| x >= limit)
println(n)
println(limit)
println(check.fold::<bool>(0, |e| false, |b| b))`, [2]],
  ["apply","Pass a local closure as an argument","Passe uma closure local como argumento","n fee apply",`fee = 3
square = |x| x * x + fee
println(n)
println(fee)
println(Fx::apply::<int,int>(n, square))`],
  ["catch","Recover when stock runs out","Recupere a falha de estoque","n make catch_all",`stock = 12
bill = Fx::make::<int,int,int>(|x| {
    if x > stock { return Err(-7) }
    return Ok(x * 5)
})
safe = bill.catch_all(|e| 0)
println(n)
println(bill.fold::<int>(n, |e| e, |x| x))
println(safe.fold::<int>(n, |e| e, |x| x))`],
  ["flat_map","Run a second plan with the first result","Use o resultado como entrada de outro plano","n access flat_map",`rate = 5
quantity = Fx::access::<int,int,int>(|r| r + 1)
bill = Fx::access::<int,int,int>(|x| x * rate)
total = quantity.flat_map::<int>(|x| bill.run(x))
println(n)
println(quantity.fold::<int>(n, |e| e, |x| x))
println(total.fold::<int>(n, |e| e, |x| x))`],
  ["zip_with","Add shipping with a two-argument closure","Some o frete com uma closure de dois argumentos","n cost zip_with",`cost = Fx::access::<int,int,int>(|x| x * 3)
shipping = Fx::succeed::<int,int,int>(5)
sum = cost.zip_with::<int,int>(shipping, |a, b| a + b)
println(n)
println(cost.fold::<int>(n, |e| e, |x| x))
println(sum.fold::<int>(n, |e| e, |x| x))`],
  ["filter","Return the missing quantity below eight","Calcule quanto falta para oito unidades","n min fold",`min = 8
base = Fx::succeed::<int,int,int>(n)
valid = base.filter_or_fail(|x| x >= min, |x| x - min)
println(n)
println(min)
println(valid.fold::<int>(0, |e| e, |x| x))`],
  ["provide","Adapt the input environment","Adapte o ambiente de entrada","n price provide",`price = Fx::access::<int,int,int>(|x| x * 5)
local = price.provide::<int>(|x| x + 2)
println(n)
println(price.fold::<int>(n, |e| e, |x| x))
println(local.fold::<int>(n, |e| e, |x| x))`],
  ["recover","Convert the error type and recover","Mude o tipo do erro e recupere o valor","fail map_error recover",`failed = Fx::fail::<int,int,int>(-7)
error = failed.map_error::<bool>(|e| e < 0)
fixed = error.recover::<int>(|b| {
    if b { return Ok(n) }
    return Err(-2)
})
println(failed.fold::<int>(0, |e| e, |x| x))
println(error.fold::<bool>(0, |b| b, |x| false))
println(fixed.fold::<int>(0, |e| e, |x| x))`, [1]],
  ["combine","Apply a bonus starting at ten","Aplique um bônus a partir de dez","n enabled combine",`bonus = 3
enabled = n >= 10
value = Fx::combine::<int,bool,int>(n, enabled, |x, b| {
    if b { return x + bonus }
    return x
})
println(n)
println(enabled)
println(value)`, [1]],
  ["closure","Return a closure and call it twice","Retorne uma closure e chame duas vezes","n first second",`add = offset(n)
println(n)
println(add.call(4))
println(add.call(10))`,[],"Fx, FxFn",`func FxFn<int,int> offset(delta: int) {
    return Fx::closure::<int,int>(move |value| value + delta)
}`,"Try changing n. The same function keeps the offset for both calls.","Mude n. A mesma função conserva o valor capturado para as duas chamadas."],
  ["dispatch","Pass a returned closure to another function","Passe uma closure retornada para outra função","n add scale",`add = offset(3)
triple = scale(3)
println(n)
println(use_saved(add, n))
println(use_saved(triple, n))`,[],"Fx, FxFn",`func FxFn<int,int> offset(delta: int) {
    return Fx::closure::<int,int>(move |value| value + delta)
}

func FxFn<int,int> scale(factor: int) {
    return Fx::closure::<int,int>(move |value| value * factor)
}

func int use_saved(f: FxFn<int,int>, n: int) {
    return f.call(n)
}`,"Both functions capture 3. One adds it, the other multiplies by it.","As duas funções capturam 3. Uma soma e a outra multiplica."],
  ["plan","Keep two prices after the factory returns","Guarde dois preços após o retorno da função","n basic express",`basic = price(3, 1)
express = price(4, 2)
println(n)
println(checkout(basic, n))
println(checkout(express, n))`,[],"Fx, FxPlan",`func FxPlan<int,int,int> price(rate: int, fee: int) {
    base = Fx::access::<int,int,int>(move |units| units * rate)
    return base.map::<int>(move |x| x + fee)
}

func int checkout(plan: FxPlan<int,int,int>, units: int) {
    return plan.fold::<int>(units, |e| e, |x| x)
}`,"Each plan owns its rate and fee. Compare both for the same quantity.","Cada plano guarda a própria tarifa e taxa. Compare os dois para a mesma quantidade."],
  ["record","Read a nested receipt or a stock error","Leia um recibo aninhado ou um erro de estoque","n stock reserve",`store = warehouse(8)
println(n)
println(8)
println(store.fold::<int>(n, |e| 0 - e.missing, |r| r.amount.cents))`,[],"Fx, FxPlan",`struct Money {
    cents: int,
    paid: bool,
}

struct Receipt {
    amount: Money,
    units: int,
}

struct Rejection {
    code: int,
    missing: int,
}

func Result<Receipt,Rejection> reserve(n: int, stock: int) {
    if n > stock {
        return Err(Rejection { code: 7, missing: n - stock })
    }
    return Ok(Receipt { amount: Money { cents: n * 5, paid: true }, units: n })
}

func FxPlan<Receipt,Rejection,int> warehouse(stock: int) {
    return Fx::make::<Receipt,Rejection,int>(move |n| reserve(n, stock))
}`,"Try 8 and 11. Success returns cents. A negative result gives the number of missing units.","Experimente 8 e 11. O sucesso retorna centavos. Um valor negativo indica quantas unidades faltam."],
  ["rejection","Recover from a structured error","Recupere um erro com vários campos","n missing partial",`store = warehouse(8)
shortage = store.map_error::<int>(|e| e.missing)
available = shortage.map::<int>(|r| r.units)
partial = available.catch_all(|missing| n - missing)
println(n)
println(shortage.fold::<int>(n, |e| e, |r| 0))
println(partial.fold::<int>(n, |e| e, |x| x))`,[],"Fx, FxPlan",`struct Money {
    cents: int,
    paid: bool,
}

struct Receipt {
    amount: Money,
    units: int,
}

struct Rejection {
    code: int,
    missing: int,
}

func Result<Receipt,Rejection> reserve(n: int, stock: int) {
    if n > stock {
        return Err(Rejection { code: 7, missing: n - stock })
    }
    return Ok(Receipt { amount: Money { cents: n * 5, paid: true }, units: n })
}

func FxPlan<Receipt,Rejection,int> warehouse(stock: int) {
    return Fx::make::<Receipt,Rejection,int>(move |n| reserve(n, stock))
}`,"For n above 8, subtract the missing quantity from the order.","Acima de 8, subtraia do pedido a quantidade que faltou."],
  ["recursive","Reuse a recursive environment","Reutilize um ambiente recursivo","n step sum",`step = 3
count = counter(step)
println(n)
println(step)
println(count.call(n))`,[],"Fx, FxFn",`func FxFn<int,int> counter(step: int) {
    return Fx::recursive::<int,int>(move |again, x| {
        if x <= 0 { return 0 }
        return step + again.call(x - 1)
    })
}`,"Each recursive call reuses step. At zero the function stops. Try 4 and 7.","A cada chamada, a closure reutiliza o passo 3 e para ao chegar a zero. Experimente 4 e 7."],
  ["nested","Distinguish two layers of Result","Diferencie duas camadas de Result","n outer inner",`println(n)
println(n <= 16)
println(total(n))`,[1],"Fx",`func Result<Result<int,int>,int> order(n: int) {
    if n > 16 { return Err(-2) }
    if n > 8 { return Ok(Err(-7)) }
    return Ok(Ok(n * 5))
}

func int total(n: int) {
    plan = Fx::make::<Result<int,int>,int,int>(|x| order(x))
    return plan.fold::<int>(n, |code| code, |inner| {
        return match inner {
            Ok(v) => v,
            Err(e) => e,
        }
    })
}`,"Try 4 for success, 12 for Ok(Err(-7)) and 20 for the outer Err(-2).","Experimente 4 para sucesso, 12 para Ok(Err(-7)) e 20 para o Err(-2) externo."],
  ["heap","Store fields and bytes in a heap object","Guarde campos e bytes em um objeto","n field byte",`heap = FxHeap::open()
node = heap.alloc()
node.put(1, n * 5)
node.flag(2, true)
node.append_byte(n + 32)
field = node.read(1)
println(n)
println(field.value)
println(node.byte_at(0))
closed = heap.close()`,[],"FxHeap, FxObject",``,"Change n to update a numeric field and the first byte of a binary payload.","Altere n para mudar o campo numérico e o primeiro byte dos dados binários."],
  ["cycle","Follow a cycle back to its root","Siga um ciclo de volta à raiz","root child back",`heap = FxHeap::open()
root = heap.alloc()
leaf = heap.alloc()
root.put(0, n)
leaf.put(0, n + 1)
root.link(1, leaf)
leaf.link(1, root)
next = root.child(1)
back = next.child(1)
first = next.read(0)
last = back.read(0)
println(n)
println(first.value)
println(last.value)
closed = heap.close()`,[],"FxHeap, FxObject",``,"Follow the link twice. The last read uses the original object.","Siga a referência duas vezes. A última leitura usa o objeto original."],
  ["collect","Collect an unreachable cycle","Libere um ciclo inacessível","before freed kept",`heap = FxHeap::open()
root = heap.alloc()
child = heap.alloc()
orphan = heap.alloc()
root.link(0, child)
orphan.link(0, orphan)
if n > 8 {
    root.link(1, orphan)
}
println(heap.size())
println(heap.collect(root))
println(heap.size())
closed = heap.close()`,[],"FxHeap, FxObject",``,"At 8, an object points only to itself. At 9, the root keeps it alive.","Com 8, um objeto aponta só para si. Com 9, uma referência na raiz mantém o objeto vivo."],
  ["heap_result","Return a heap object through nested Results","Retorne um objeto em Results aninhados","n objects lookup",`heap = FxHeap::open()
root = heap.alloc()
root.put(0, n * 2)
println(n)
println(heap.size())
println(inspect_node(root, n))
closed = heap.close()`,[],"Fx, FxHeap, FxObject",`func Result<Result<FxObject,int>,int> select_node(root: FxObject, n: int) {
    if n > 16 { return Err(-2) }
    if n > 8 { return Ok(Err(-7)) }
    return Ok(Ok(root))
}
func int node_value(node: FxObject) {
    v = node.read(0)
    return v.value
}

func int inspect_node(root: FxObject, n: int) {
    plan = Fx::make::<Result<FxObject,int>,int,int>(|x| select_node(root, x))
    outcome = plan.run(n)
    return match outcome {
        Ok(inner) => match inner {
            Ok(node) => node_value(node),
            Err(reason) => reason,
        },
        Err(code) => code,
    }
}`,"Try 6, 9 and 17. Only Ok(Ok(node)) reads the stored field.","Teste 6, 9 e 17. Somente Ok(Ok(node)) lê o campo armazenado."],
  ["boxed","Store a custom record","Guarde um registro personalizado","x y active",`pos = Point { x: n, y: n + 3 }
slot = Fx::boxed::<Player>(Player { pos: pos, active: n <= 8 })
player = slot.take()
println(player.pos.x)
println(player.pos.y)
println(player.active)`,[2],"Fx",`struct Point { x: int, y: int }
struct Player { pos: Point, active: bool }`,"The box owns a Player and its Point. Try 4 and 12 to change the flag. take() moves the record out once.","A caixa contém um Player com um Point. Tente 4 e 12 para mudar o campo active. take() retira o registro uma única vez."],
  ["boxed_vector","Move an owned vector","Transfira a posse de um vetor","first second third",`slot = Fx::boxed::<Vec<int>>([n, n * 2, n * 3])
values = slot.take()
println(values[0])
println(values[1])
println(values[2])`,[],"Fx","","After take(), values owns the vector. At the end of main the compiler releases it.","Depois de take(), o vetor pertence a values. O compilador o libera ao final de main."],
  ["boxed_result","Keep a typed error in a box","Guarde um erro tipado na caixa","n limit price",`println(n)
println(8)
println(total(n))`,[],"Fx",`func Result<int,int> price(n: int) {
    if n > 8 { return Err(-7) }
    return Ok(n * 5)
}

func int total(n: int) {
    slot = Fx::boxed::<Result<int,int>>(price(n))
    outcome = slot.take()
    return match outcome {
        Ok(v) => v,
        Err(_) => 0,
    }
}`,"Use 4 to get 20 or 12 to recover with zero. The box preserves the Result tag.","Use 4 para obter 20 ou 12 para recuperar com zero. A caixa preserva o ramo do Result."],
  ["scoped","Release a whole heap automatically","Libere o heap automaticamente","n saved released",`node = Fx::scoped::<FxObject>(|heap| {
    item = heap.alloc()
    item.put(0, n)
    item.link(1, item)
    return item
})
println(n)
println(node.id > 0)
println(node.kind(0) == -2)`,[1,2],"Fx, FxHeap, FxObject","","Even a cycle is released when the callback returns. The returned ID is deliberately stale. Return a value instead to keep data.","Até um ciclo é liberado ao sair da função. Aqui o identificador volta inválido de propósito. Para preservar o dado, devolva o valor."],
  ["region","Collect temporary objects","Recolha objetos temporários","start peak kept",`kept = Fx::scoped::<int>(|heap| {
    root = heap.alloc()
    println(heap.size())
    peak = Fx::region::<int>(heap, |area| {
        temp = area.alloc()
        temp.link(0, temp)
        if n > 8 {
            root.link(1, temp)
        }
        return area.size()
    })
    println(peak)
    return heap.size()
})
println(kept)`,[],"Fx, FxHeap, FxObject","","With 4 the cycle vanishes. With 12 the older root keeps it alive. Neither path calls collect or close.","Com 4 o ciclo é recolhido. Com 12 a raiz anterior mantém o ciclo vivo. Nenhum dos caminhos chama collect ou close."],
  ["region_loop","Reuse memory between iterations","Reutilize memória entre iterações","rounds created live",`live = Fx::scoped::<int>(|heap| {
    for i in 0..n {
        peak = Fx::region::<int>(heap, |area| {
            a = area.alloc()
            b = area.alloc()
            a.link(0, b)
            b.link(0, a)
            return area.size()
        })
        if peak != 2 { return -1 }
    }
    return heap.size()
})
println(n)
println(n * 2)
println(live)`,[],"Fx, FxHeap, FxObject","","Each round creates two objects that reference each other. Check that live stays zero at 50 rounds.","Cada rodada cria dois objetos que apontam um para o outro. Experimente 50 rodadas e confira que live continua em zero."],
  ["boxed_closure","Return a boxed closure","Retorne uma closure na caixa","step first second",`slot = saved(n)
add = slot.take()
println(n)
println(add.call(4))
println(add.call(10))`,[],"Fx, FxBox, FxFn",`func FxFn<int,int> offset(step: int) {
    return Fx::closure::<int,int>(move |x| x + step)
}

func FxBox<FxFn<int,int>> saved(step: int) {
    return Fx::boxed::<FxFn<int,int>>(offset(step))
}`,"The closure keeps its step after the factory and the box are gone. Try 3 and 7.","A closure preserva o passo após sair da função e da caixa. Experimente 3 e 7."],
].map(([id,en,pt,labels,body,booleans=[],imports='Fx',prefix='',helpEN,helpPT],lesson)=>({
  id,en,pt,body,lesson,booleans,imports,prefix,helpEN,helpPT,steps:labels.split(' ').map(x=>[x]),names:[body,prefix,imports]
}));

function validateInput(n){
  if(!Number.isSafeInteger(n)||n<1||n>50)throw RangeError('n');
}

function calls(sample,n){
  validateInput(n);
  return sample.steps.map(([name,...values])=>({
    name,op:methods[name],args:values.map(x=>x==='n'?n:Number(x))
  }));
}

export function program(sample,n){
  if(sample.lesson!==undefined){
    validateInput(n);
    return ['import { '+sample.imports+' } from @effect','',...(sample.prefix?[sample.prefix,'']:[]),'func main() {','    n = '+n,
      ...sample.body.split('\n').map(line=>'    '+line),'}'].join('\n');
  }
  const lines=['import { EffectRuntime } from @effect','','func main() {','    rt = EffectRuntime::open()',
    '    if rt.handle <= 0 {','        println(rt.handle)','        return','    }'];
  for(const [i,{name,args}] of calls(sample,n).entries()){
    const out='step'+(i+1);
    lines.push('    '+out+' = rt.'+name+'('+args.join(', ')+')',
      '    println('+out+'.status)','    println('+out+'.value)');
  }
  return [...lines,'    println(rt.close())','}'].join('\n');
}

export async function execute(engine,sample,n,before=()=>{},after=()=>{}){
  if(sample.lesson!==undefined){
    validateInput(n);
    const rows=[];
    for(const [i,[name]] of sample.steps.entries()){
      await before(i,name);
      const value=Number(engine.typed_demo(sample.lesson,BigInt(n),i));
      if(!Number.isSafeInteger(value))throw RangeError('Unknown Fx lesson');
      // A folded error is also one of the printed values. Keep its failure tile until recovery.
      const status=(name==='fail'||name==='make'||name==='reserve'||name==='inner'||name==='lookup')&&value<0?value:0;
      const row={name,status,value:sample.booleans.includes(i)?Boolean(value):value,cleanup:0,defect:0};
      rows.push(row);
      after(i,row);
    }
    return rows;
  }
  const invoke=(id,op,a=0,b=0)=>Number(engine.session(BigInt(id),BigInt(op),BigInt(a),BigInt(b)));
  const id=invoke(0,0);
  if(id<=0)throw Error('EffectRuntime.open '+id);
  const results=[];
  try{
    for(const [index,{name,op,args}] of calls(sample,n).entries()){
      await before(index,name);
      const status=invoke(id,op,...args);
      const result={name,status,value:invoke(id,-1,1),cleanup:invoke(id,-1,2),defect:invoke(id,-1,3)};
      results.push(result);
      after(index,result);
    }
    return results;
  }finally{
    if(invoke(id,1)!==0)throw Error('EffectRuntime.close');
  }
}
