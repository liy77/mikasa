# Efeitos explícitos: @effect

[English](../en/native-effect.md)

Inspirado no guia [Effect v4: Creating Effects](https://effect.website/docs/v4/getting-started/creating-effects), Mikasa separa resultados inteiros, falhas recuperáveis e defeitos, com operações verificadas adiadas, espera real de tarefas, sleep, coleções ordenadas, retry, limpeza e prazos. Efeitos nativos usam os workers do Astra; Rust gerado usa o mesmo registro Tokio de `@async`. Use `Fx` para expressar cálculos genéricos com closures.

## Succeed, fail, die e recuperação

```mikasa
import { Effect } from @effect

func main() {
    success = Effect::succeed(42)
    failed = Effect::fail(7)
    defect = Effect::die(9)
    println(success.ok())
    println(failed.catch_all(success).value)
    println(defect.catch_all(success).is_defect())
}
```

`EffectResult` contém `status`, `value`, `cleanup_status` e `defect`. `ok()` exige os três campos de status/defeito iguais a zero. `fail` cria erro esperado; `die` cria defeito explícito, sem panic nem derrubar o processo. Ambos normalizam zero para -1. `catch_all`, `recover` e `or_else` recuperam apenas falha esperada da operação, nunca defeito ou falha da limpeza. `is_failure()` e `is_defect()` distinguem os casos.

## Sync: adie operações inteiras verificadas

```mikasa
import { Effect } from @effect

func main() {
    plan = Effect::sync(0,40,2)
    println(plan.run_pure().value)
    divide = Effect::try_sync(3,10,0)
    println(divide.run().status)
    println(Effect::succeed(6).map_add(4).map_multiply(3).value)
}
```

`sync(op,a,b)` e `try_sync(op,a,b)` criam um `EffectPlan` sem começar a executar. Operações: `0` adição verificada, `1` subtração, `2` multiplicação, `3` divisão, `4` soma inclusiva (até 10.000 termos). Overflow retorna falha -1, divisão por zero -2, intervalo inválido -3, limite da soma -11, seletor desconhecido defeito -3. `run_pure()` executa somente planos puros; `run()` suporta também planos host. `succeed_plan(value)`, `fail_plan(code)` e `die_plan(code)` são constantes adiadas. `try_sync` é um alias verificado, não captura exceção de callback arbitrário. Para callbacks adiados use `Fx::make`. `map(op,operand)` aceita seletores 0–3 sobre valor já bem-sucedido; `map_add`, `map_multiply` e `as_value` são atalhos. `flat_map(next)`, `and_then(next)` e `tap(next)` compõem resultados já avaliados, não callbacks lazy; `tap` conserva o primeiro valor quando o segundo tem sucesso. Use um `if` ou lista adiada para sequenciar preguiçosamente.

## Promise, try_promise e sleep

```mikasa
import { Effect, Deadline } from @effect
import { Promise } from @async

func main() {
    timer = Effect::sleep(25)
    deadline = Deadline::after(20)
    println(timer.run().ok() && deadline.expired())
    pending = Promise::pending()
    waiting = Effect::promise(pending.task(),1000)
    println(waiting.timeout(5).status)
    _resolve = pending.resolve(42)
    println(waiting.run().value)
    _close = pending.close()
}
```

Timer inicia tarefa real apenas na execução, espera, cancela em timeout e fecha a tarefa própria. `promise(task,timeout_ms)` espera uma tarefa existente ou `p.task()` quando o plano executa. Tarefa rejeitada vira defeito; `try_promise(task,timeout_ms)` converte rejeição em falha esperada recuperável com `catch_all`. Nenhum começa, cancela ou fecha a tarefa já pertencente ao chamador. Tarefas iniciadas antes podem rodar antes da criação do plano. Pendente/timeout é falha -8, cancelamento -10, código de rejeição preservado e erros host negativos propagados. Timeout de 0–60000 ms. No plano puro, timeout compara tempo monotônico após a operação limitada (sem preempção). `run_pure()` rejeita trabalho host com defeito -7. O laboratório usa um adaptador Web para temporizadores e Promise em vez de executar o registro de tarefas do SO.

## All: coleção real, limitada e ordenada

```mikasa
import { Effect, EffectList } from @effect

func main() {
    plans = EffectList::create()
    _a = plans.push(Effect::sync(0,1,2))
    _b = plans.push(Effect::succeed_plan(4))
    _c = plans.push(Effect::fail_plan(9))
    _d = plans.push(Effect::sleep(1000))
    batch = Effect::all(plans)
    println(batch.count)
    println(batch.value_at(0).value)
    println(batch.status)
    _closed = batch.close()
    _freed = plans.close()
}
```

`EffectList` guarda 0–64 planos. `push` adiciona plano, retornando 0 ou erro. `all(list)` executa sequencialmente na ordem de inserção e para antes do próximo plano em qualquer falha, defeito ou erro de limpeza. Seu `EffectBatch` independente contém `status`, `defect`, `cleanup_status`, `count` (tamanho do prefixo bem-sucedido), `ok()` e `value_at(index)` verificado, retornando `EffectResult` com índice a partir de zero. Lista continua utilizável e ambas têm `close()` explícito. `all2(first,second)` executa dois planos sem alocar lista e retorna `EffectPair` com `first`, `second`, `count` e status. `all_pure(first,second)` usa `run_pure()` e funciona em WASM. Sem paralelismo automático nem cancelamento de tarefas já iniciadas pelo chamador.

## Concorrência e corridas

No laboratório, escolha **sequencial** para iniciar uma leitura por vez, **limitada** para definir quantas podem ficar ativas ou **ilimitada** para disparar as quatro juntas. O controle regula o início das tarefas. O programa em Mikasa usa `Task` para sobrepor esperas e `Effect::all` para coletar os resultados em ordem. As temperaturas são entradas locais. O exemplo de pagamento mostra onde a execução para quando o crédito ou o pagamento falha.

`Effect::race(first, second, timeout_ms)` disputa duas tarefas já iniciadas. `Effect::race_all(handles, timeout_ms)` recebe de 1 a 64 identificadores de tarefas. Os dois devolvem um `EffectResult` com o primeiro sucesso observado. No exemplo, o coelho vale 3.

```mikasa
import { Effect } from @effect
import { Task } from @async

func main() {
    cat = Task::sleep(940, 1)
    dog = Task::sleep(630, 2)
    rabbit = Task::sleep(410, 3)
    winner = Effect::race_all([cat.id(), dog.id(), rabbit.id()], 3000)
    println(winner.value)
    cat.cancel()
    dog.cancel()
    rabbit.cancel()
    cat.close()
    dog.close()
    println(rabbit.close())
}
```

Uma rejeição ou um cancelamento individual permite continuar a corrida. Se todas falharem, prevalece a última falha observada. Entre tarefas já concluídas, vale a ordem da lista. O prazo de 0 a 60.000 ms é compartilhado. Zero consulta o estado atual. Um prazo esgotado retorna -8. Quem criou as tarefas continua responsável por cancelar as pendentes e fechar os identificadores. O laboratório faz isso nas corridas e marca as interrupções em laranja.

## Tratamento de erros e prazos

O laboratório agrupa 130 exemplos básicos e 75 programas avançados por tema. A busca aceita `raceAll` e `Effect::race_all`. Use os nomes em snake_case no código Mikasa. Os ícones representam valores inteiros e os balões explicam as falhas.

```mikasa
import { Effect } from @effect

func main() {
    shoot = Effect::fail_plan(-7)
    question = Effect::succeed_plan(42)
    answer = Effect::catch(shoot, question)
    println(answer.value)

    pizza = Effect::sleep(1400)
    delivery = Effect::timeout(pizza, 1000)
    println(delivery.status)
}
```

- `Effect::catch(plan, fallback)` executa o segundo plano somente se o primeiro terminar com falha recuperável e sem erro de limpeza. O exemplo retorna 42. Um defeito continua sendo um defeito.
- `Effect::timeout(plan, ms)` usa o mesmo prazo de `plan.timeout(ms)`. A entrega excede 1.000 ms e retorna -8. O limite aceita de 0 a 60.000 ms. Uma tarefa recebida do chamador continua sob responsabilidade dele.
- `Effect::for_each(values, op, operand)` aplica a operação de `sync` a até 64 inteiros em ordem e para no primeiro erro. Feche o `EffectBatch` retornado. A operação 0 soma o ajuste a cada leitura.
- `Effect::partition(plans, passed, errors)` executa os planos em ordem e grava valores e códigos de erro em duas listas separadas. O resultado indica o número de sucessos.
- `Effect::validate(plans, errors)` guarda todos os erros recuperáveis e retorna a primeira falha ou a quantidade de sucessos. As listas de saída de ambos os métodos devem estar vazias, abertas e distintas da entrada e entre si. Leia cada registro com `at(i)` e execute o plano de valor retornado. Defeitos e erros de limpeza interrompem a coleta. Feche todas as listas.

## Agendamento e escopo

- `Effect::retry(plan, policy)` repete após falhas recuperáveis com o intervalo da política. `Effect::eventually(plan, attempts)` tenta novamente sem intervalo adicional. O limite de 1 a 64 tentativas inclui a primeira. No exemplo copiável, cada tentativa aguarda a mesma tarefa por até 360 ms.
- `Effect::repeat(plan, times, spacing_ms)` executa de 1 a 64 vezes enquanto houver sucesso, com intervalo fixo e janela de 60 segundos para iniciar execuções. `Effect::repeat_while(plan, times, spacing_ms, budget_ms)` permite ajustar essa janela. A primeira execução sempre acontece para parâmetros válidos. O prazo impede novas execuções e preserva a última resposta. A janela e o intervalo aceitam de 0 a 60.000 ms.
- `Effect::add_finalizer(scope, cleanup)` registra uma ação de limpeza em uma `EffectList`. Retorna 0 ao registrar. `Effect::acquire_release(scope, acquire, release)` executa a aquisição, registra a liberação após sucesso e libera imediatamente se o registro falhar.
- `Effect::scoped(scope, program)` executa o programa, roda todas as limpezas em ordem inversa e fecha a lista. Preserva o resultado e o primeiro erro de limpeza. Passe uma lista exclusiva e use o escopo uma única vez. A opção de interrupção representa o status -10. O exemplo usa planos locais para demonstrar a ordem de liberação.

## Retry, timeout e ensuring

```mikasa
import { Effect, RetryPolicy } from @effect

func main() {
    policy = RetryPolicy::exponential(3,10,25)
    tried = Effect::fail_plan(-5).retry(policy)
    println(tried.status)
    timed = Effect::sleep(100).timeout(10)
    println(timed.status)
    ensured = Effect::succeed_plan(7).ensuring(Effect::fail_plan(-6))
    println(ensured.cleanup_status)
}
```

`RetryPolicy::exponential(attempts,initial_ms,max_ms)` aceita 1–64 tentativas e atrasos limitados de 0–60000 ms. `should_retry(attempt,result)` exclui sucesso, defeitos, erros de limpeza e tentativa final; `delay_ms(attempt)` duplica até o limite. `plan.retry(policy)` executa novamente e realmente espera entre tentativas; retry de promise espera a mesma tarefa, não recria pedido externo. `plan.ensuring(cleanup_plan)` executa limpeza após sucesso/falha/defeito retornado normalmente, preservando resultado primário e registrando erro da limpeza; não é RAII automático nem tratamento de exceções. `with_cleanup(status)` preserva o primeiro status explícito de limpeza não zero. `Deadline::after(ms)` cria prazo monotônico com `remaining_ms()`, `expired()` e `valid()`; prazo sozinho não cancela trabalho.

## Combine planos adiados

Escolha uma operação no laboratório, altere a entrada e clique em **Executar**. Compare [a primeira conclusão](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=race_first#effect-playground) com [o primeiro sucesso](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=race#effect-playground) usando **Primeiro falha**. Um bloco vermelho indica falha. O exemplo interrompe as demais tarefas assim que obtém uma resposta. No programa nativo, quem criou as tarefas deve cancelá-las e fechá-las.

Os métodos estáticos a seguir retornam EffectResult. Os argumentos `plan`, `next` e `other` são planos adiados do tipo EffectPlan. Em `Effect::map`, use 0 para somar, 1 para subtrair, 2 para multiplicar e 3 para dividir. Troque o divisor 2 por 0 no exemplo e observe o status −2.

```mikasa
import { Effect } from @effect

func main() {
    plan = Effect::succeed_plan(84)
    result = Effect::map(plan, 3, 2)
    println(result.status)
    println(result.value)
}
```

### Prazos e corridas

| Método | Comportamento |
| --- | --- |
| [`Effect::race_first(first, second, timeout_ms)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Arace_first#effect-playground) | Retorne a primeira das duas tarefas a terminar, mesmo em caso de falha. |
| [`Effect::race_all_first(handles, timeout_ms)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Arace_all_first#effect-playground) | Aguarde a primeira conclusão entre 1 e 64 IDs de tarefas. O prazo vencido retorna −8. |
| [`Effect::delay(plan, ms)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Adelay#effect-playground) | Aguarde de 0 a 60000 ms antes de executar o plano. |
| [`Effect::timeout_or_else(plan, ms, fallback)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Atimeout_or_else#effect-playground) | Execute o plano alternativo no status recuperável −8 após limpeza bem-sucedida. |
| [`Effect::retry_or_else(plan, policy, fallback)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aretry_or_else#effect-playground) | Execute a alternativa após a última falha recuperável. Políticas inválidas retornam −3. |

### Transforme um plano

| Método | Comportamento |
| --- | --- |
| [`Effect::map(plan, op, value)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Amap#effect-playground) | Transforme o sucesso com aritmética verificada. |
| [`Effect::map_error(plan, value)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Amap_error#effect-playground) | Substitua o código de uma falha recuperável. |
| [`Effect::map_both(plan, op, value, code)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Amap_both#effect-playground) | Transforme o erro e o sucesso por caminhos diferentes. |
| [`Effect::as_value(plan, value)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aas_value#effect-playground) | Substitua o valor de sucesso. |
| [`Effect::as_void(plan)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aas_void#effect-playground) | Descarte o valor e mantenha o status. |
| [`Effect::and_then(plan, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aand_then#effect-playground) | Execute o segundo plano apenas após sucesso. |
| [`Effect::tap(plan, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Atap#effect-playground) | Execute o segundo plano e preserve o valor original se ambos funcionarem. |
| [`Effect::tap_error(plan, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Atap_error#effect-playground) | Execute outro plano ao observar um erro recuperável. |
| [`Effect::tap_defect(plan, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Atap_defect#effect-playground) | Execute um diagnóstico se houver defeito. |
| [`Effect::tap_cause(plan, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Atap_cause#effect-playground) | Inspecione falhas e defeitos. |

### Recupere ou propague uma falha

| Método | Comportamento |
| --- | --- |
| [`Effect::flip(plan)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aflip#effect-playground) | Inverta sucesso e falha recuperável. Erros com código zero viram −1. |
| [`Effect::ignore(plan)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aignore#effect-playground) | Descarte resultados comuns e preserve defeitos. |
| [`Effect::ignore_cause(plan)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aignore_cause#effect-playground) | Descarte explicitamente falhas e defeitos. |
| [`Effect::or_die(plan)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aor_die#effect-playground) | Converta uma falha recuperável em defeito. |
| [`Effect::or_else_succeed(plan, value)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aor_else_succeed#effect-playground) | Use um valor alternativo apenas para erros comuns. |
| [`Effect::catch_if(plan, code, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Acatch_if#effect-playground) | Recupere apenas o código indicado. |
| [`Effect::catch_defect(plan, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Acatch_defect#effect-playground) | Trate defeitos explicitamente e preserve erros comuns. |
| [`Effect::catch_cause(plan, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Acatch_cause#effect-playground) | Trate uma falha recuperável ou um defeito. |
| [`Effect::match_effect(plan, next, other)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Amatch_effect#effect-playground) | Selecione um plano para erro e outro para sucesso. Defeitos são preservados. |
| [`Effect::match_cause_effect(plan, next, other)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Amatch_cause_effect#effect-playground) | Escolha o ramo de erro também para defeitos. |

### Verificações e limpeza

| Método | Comportamento |
| --- | --- |
| [`Effect::filter_or_fail(plan, value, code)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Afilter_or_fail#effect-playground) | Falhe quando o valor ficar abaixo do mínimo. |
| [`Effect::filter_or_else(plan, value, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Afilter_or_else#effect-playground) | Execute a alternativa se o valor estiver abaixo do limite. |
| [`Effect::zip_with(plan, next, op)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Azip_with#effect-playground) | Combine dois sucessos com uma operação verificada. |
| [`Effect::is_success(plan)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Ais_success#effect-playground) | Retorne 1 para sucesso e 0 para falha recuperável. |
| [`Effect::is_failure(plan)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Ais_failure#effect-playground) | Retorne 1 para falha recuperável e 0 para sucesso. |
| [`Effect::on_error(plan, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aon_error#effect-playground) | Finalize em falha ou defeito. Preserve os dois status. |
| [`Effect::on_error_if(plan, code, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aon_error_if#effect-playground) | Finalize apenas no erro indicado. |
| [`Effect::on_exit(plan, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aon_exit#effect-playground) | Faça a limpeza em qualquer saída. |
| [`Effect::on_exit_if(plan, code, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aon_exit_if#effect-playground) | Finalize no status de saída escolhido. |
| [`Effect::on_interrupt(plan, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aon_interrupt#effect-playground) | Finalize no cancelamento do Mikasa com status −10. |
| [`Effect::ensuring(plan, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aensuring#effect-playground) | Faça a limpeza uma vez, mesmo em caso de defeito. |
| [`Effect::acquire_use_release(plan, next, other)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aacquire_use_release#effect-playground) | Libere o recurso após o uso somente se a aquisição funcionar. |

### Valores e iteração

| Método | Comportamento |
| --- | --- |
| [`Effect::when(plan, code)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Awhen#effect-playground) | Execute o plano apenas para uma condição diferente de zero. |
| [`Effect::from_option(code, value, missing)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Afrom_option#effect-playground) | Leia o indicador de presença sem perder o valor zero. |
| [`Effect::from_result(code, value)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Afrom_result#effect-playground) | Converta status e valor em um resultado. |
| [`Effect::replicate_effect(plan, times)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Areplicate_effect#effect-playground) | Execute o plano até 64 vezes e retorne o total de execuções concluídas. |
| [`Effect::while_loop(plan, times, op, value)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Awhile_loop#effect-playground) | Aplique uma atualização por uma quantidade limitada de iterações. |
| [`Effect::run_sync(plan)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Arun_sync#effect-playground) | Execute apenas cálculos puros. Planos assíncronos geram defeito. |
| [`Effect::first_success_of(plan, next, other)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Afirst_success_of#effect-playground) | Tente até três alternativas em ordem até obter sucesso. |
| [`Effect::reduce(plan, left, right, op)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Areduce#effect-playground) | Acumule dois valores a partir de um resultado inicial, da esquerda para a direita. |
| [`Effect::find_first(left, right, value)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Afind_first#effect-playground) | Encontre a primeira de duas leituras que alcance o mínimo. |
| [`Effect::filter_map(plan, value, op, code)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Afilter_map#effect-playground) | Confira o mínimo antes de transformar o valor. |

### Selecione uma alternativa

| Método | Comportamento |
| --- | --- |
| [`Effect::filter_map_or_else(plan, value, op, code, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Afilter_map_or_else#effect-playground) | Execute a alternativa para valores abaixo do mínimo. |
| [`Effect::filter_map_or_fail(plan, value, op, code, missing)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Afilter_map_or_fail#effect-playground) | Escolha o erro para uma leitura insuficiente. |
| [`Effect::catch_cause_if(plan, code, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Acatch_cause_if#effect-playground) | Trate o código selecionado de erro ou defeito. |
| [`Effect::interrupt()`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Ainterrupt#effect-playground) | Produza o status de cancelamento das tarefas do Mikasa. |
| [`Effect::tap_error_tag(plan, code, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Atap_error_tag#effect-playground) | Execute um diagnóstico para a etiqueta numérica do erro. |
| [`Effect::catch_tag(plan, code, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Acatch_tag#effect-playground) | Escolha um erro comum pela etiqueta numérica. |
| [`Effect::catch_tags(plan, code, left, next, other)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Acatch_tags#effect-playground) | Encaminhe duas etiquetas numéricas a tratadores diferentes. |
| [`Effect::or_else(plan, next)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aor_else#effect-playground) | Use uma alternativa adiada em caso de erro comum. |
| [`Effect::exit(plan)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Aexit#effect-playground) | Observe status, valor, defeito e limpeza no mesmo resultado. |
| [`Effect::sandbox(plan)`](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=Effect%3A%3Asandbox#effect-playground) | Exponha o código de defeito como falha recuperável. |

## Genéricos e closures com Fx

[Execute o exemplo de preço](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.map#effect-playground) e mude `n` de 4 para 10. A taxa continua em 3. O total muda de 14 para 26. A expressão `|env| env + fee` é uma closure. Ela lê `fee` do escopo em que foi criada e recebe `env` a cada execução.

Em `Fx::access::<A,E,R>`, **A** é o valor de sucesso, **E** é o erro e **R** é o ambiente enviado ao plano. Aqui os três são inteiros. Use `map::<bool>` para transformar apenas o sucesso em uma condição.

```mikasa
import { Fx } from @effect

func main() {
    fee = 3
    price = Fx::access::<int,int,int>(|env| env + fee)
    total = price.map::<int>(|x| x * 2)
    println(total.fold::<int>(4, |e| e, |x| x))
}
```

O plano espera até `run(env)` ou `fold::<B>(env, erro, sucesso)`. O primeiro devolve `Result<A,E>`. O segundo chama apenas o ramo escolhido e produz um valor do tipo B. Cada execução repete o cálculo. Nenhuma sessão é necessária.

| Operação | Como usar |
| --- | --- |
| `Fx::succeed`, `Fx::fail` | Guarde um valor ou erro já calculado. |
| `Fx::access`, `Fx::make` | Leia o ambiente. Em make, devolva Ok ou Err. |
| `map`, `flat_map` | Transforme A em B ou devolva Result<B,E> com a próxima etapa. |
| `filter_or_fail`, `zip_with` | Valide um valor ou combine dois sucessos. A primeira falha interrompe a composição. |
| `map_error`, `catch_all`, `recover` | Mude o tipo do erro, devolva um valor alternativo ou tente outro resultado. |
| `provide` | Converta a entrada do novo plano no ambiente original. |
| `tap`, `ensuring` | Observe o sucesso ou execute uma ação com o ambiente após sucesso ou erro. |
| `Fx::apply`, `Fx::combine`, `Fx::run` | Chame imediatamente uma função com um valor, dois valores ou um ambiente que produz Result. |

O navegador executa os exemplos pré-compilados em WebAssembly. Copie o código para `main.mika` para editar a lógica. Os cálculos puros de Fx funcionam sem `--services` com `mikasa run main.mika`.

### Closures que sobrevivem ao retorno

Uma closure pode guardar valores depois que a função que a criou termina. Use `FxFn<A,B>` para receber A e devolver B. Escreva `move` para levar os valores capturados junto com a função. O exemplo imprime 7 e 13. Cada chamada lê o mesmo incremento de 3.

```mikasa
import { Fx, FxFn } from @effect

func FxFn<int,int> offset(delta: int) {
    return Fx::closure::<int,int>(move |x| x + delta)
}

func main() {
    add = offset(3)
    println(add.call(4))
    println(add.call(10))
}
```

Para devolver um cálculo que pode falhar, declare `FxPlan<A,E,R>`. Monte o plano com `Fx::access` ou `Fx::make`. Depois do retorno, atribua o plano a uma variável e execute `run` ou `fold`. Você também pode passar a variável para outra função. No exemplo de preços, cada plano retém sua própria tarifa e taxa.

### Recibos e erros estruturados

O exemplo de estoque retorna `Result<Receipt,Rejection>`. Com 4 unidades, leia `r.amount.cents` no ramo de sucesso para obter 20. Com 11, o ramo de erro recebe `e.code` igual a 7 e `e.missing` igual a 3. A recuperação usa esse campo para atender 8 unidades.

O Astra guarda as capturas por valor. Use vínculos imutáveis e registros com campos escalares. Closures com a mesma assinatura podem capturar inteiros e booleanos diferentes. Para capturas de texto ou registros, use os mesmos tipos em todas as variantes da assinatura. Para autorrecursão, use `Fx::recursive`. Nunca capture referências à pilha de uma função encerrada. Consulte os limites de [Result verificado](./astra-result.md).

- [Retorne uma closure e chame duas vezes](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.closure#effect-playground)
- [Passe uma closure retornada para outra função](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.dispatch#effect-playground)
- [Guarde dois preços após o retorno da função](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.plan#effect-playground)
- [Leia um recibo aninhado ou um erro de estoque](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.record#effect-playground)
- [Recupere um erro com vários campos](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.rejection#effect-playground)

### Recursão após o retorno

O primeiro parâmetro da closure em `Fx::recursive` representa a própria função. Cada chamada de `counter` cria um ambiente independente. A chamada recursiva lê o mesmo `step`, mesmo depois que a função criadora termina. Pare em zero porque cada chamada usa espaço na pilha.

```mikasa
import { Fx, FxFn } from @effect

func FxFn<int,int> counter(step: int) {
    return Fx::recursive::<int,int>(move |again, x| {
        if x <= 0 { return 0 }
        return step + again.call(x - 1)
    })
}

func main() {
    n = 4
    step = 3
    count = counter(step)
    println(n)
    println(step)
    println(count.call(n))
}
```

- [Reutilize um ambiente recursivo](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.recursive#effect-playground)

### Uma requisição bem-sucedida pode conter uma recusa

Em `Result<Result<int,int>,int>`, a camada externa indica se a requisição terminou. A interna informa se o pedido foi aprovado. A função de sucesso em `fold` recebe o resultado interno inteiro. Experimente 4 para `Ok(Ok(20))`, 12 para `Ok(Err(-7))` e 20 para `Err(-2)`. Só a última entrada aciona o tratamento do erro externo.

```mikasa
import { Fx } from @effect

func Result<Result<int,int>,int> order(n: int) {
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
}

func main() {
    n = 4
    println(n)
    println(n <= 16)
    println(total(n))
}
```

- [Diferencie duas camadas de Result](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.nested#effect-playground)

### Objetos, ligações e ciclos

Use `mikasa run --services main.mika` para acessar o heap nativo. Cada chamada de `alloc` cria um objeto. A cópia de um `FxObject` aponta para o mesmo objeto, inclusive em uma captura ou em um resultado aninhado. Use chaves inteiras para campos dinâmicos e bytes para dados personalizados. O heap gerencia as ligações entre seus objetos, sem expor ponteiros brutos ou converter automaticamente tipos arbitrários do sistema.

```mikasa
import { FxHeap, FxObject } from @effect

func main() {
    n = 4
    heap = FxHeap::open()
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
    closed = heap.close()
}
```

Com 4, o programa imprime 3, 1, 2. O objeto órfão só aponta para si mesmo. Com 12, a raiz também aponta para ele e a saída é 3, 0, 3. Só sobrevivem a raiz passada a `collect` e os objetos alcançáveis a partir dela. Variáveis locais não mantêm o objeto vivo. Ligue os objetos que deseja preservar à raiz antes da coleta. Chame `close` para liberar todo o heap.

| Operação | Resultado |
| --- | --- |
| `put(k,n)`, `flag(k,b)`, `link(k,node)` | Gravam um inteiro, um booleano ou uma ligação. Zero indica sucesso. |
| `kind(k)`, `read(k)`, `child(k)` | Para tipos 1 e 2, use `read` e confira `status` antes de ler `value`. Para tipo 3, use `child` e verifique se o `id` é positivo. |
| `remove(k)` | 1 se removeu o campo, 0 se ele estava ausente. |
| `append_byte(n)`, `byte_at(i)`, `byte_len()` | Adicione um byte de 0 a 255 e receba o novo tamanho, leia pelo índice a partir de zero ou consulte o tamanho. |

Os erros indicam referência inválida ou de outro heap (-2), tipo ou faixa incorreta (-3), campo ou byte ausente (-4) e capacidade excedida (-11). Cada registro de execução admite 4096 objetos, com até 256 campos e 16384 bytes por objeto.

- [Guarde campos e bytes em um objeto](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.heap#effect-playground)
- [Siga um ciclo de volta à raiz](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.cycle#effect-playground)
- [Libere um ciclo inacessível](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.collect#effect-playground)
- [Retorne um objeto em Results aninhados](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.heap_result#effect-playground)

### Coleta automática de memória

Para um grafo com tempo de vida definido, use `Fx::scoped::<T>`. Ele abre um heap exclusivo, executa a função e fecha o heap quando ela termina, inclusive em retornos antecipados e em `Err`. Retorne um valor independente, como um preço ou uma contagem. Mesmo dentro de uma closure, caixa ou Result, o identificador de um `FxObject` pertence ao heap original e perde a validade quando ele fecha.

Para um laço ou um lote de alocações temporárias, use `Fx::region::<T>` dentro do escopo. O coletor identifica os objetos que já existiam antes da chamada. Ao final, percorre as ligações de todos eles e libera os objetos novos que não conseguiu alcançar, inclusive ciclos. Uma região pode conter outra. O código abaixo dispensa chamadas a `collect` e `close`.

```mikasa
import { Fx, FxHeap, FxObject } from @effect

func main() {
    n = 4
    kept = Fx::scoped::<int>(|heap| {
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
    println(kept)
}
```

Execute `mikasa run --services main.mika`. Com 4, a saída é 1, 2, 1. A ligação do objeto consigo mesmo é insuficiente para mantê-lo vivo. Mude a entrada para 12 e observe 1, 2, 2. Agora a raiz anterior aponta para o objeto novo. Para preservar um nó após a região, ligue-o a um nó anterior antes do retorno. O coletor não examina as variáveis locais.

A coleta acontece ao sair de cada função passada a essas APIs. Coloque a região dentro do laço para limitar o pico de memória. As alocações de uma mesma região continuam sujeitas ao limite de 4096 objetos simultâneos. Para gerenciar um grafo de longa duração diretamente, `FxHeap::open()` mantém as operações manuais `collect(root)` e `close()`.

- [Libere o heap automaticamente](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.scoped#effect-playground)
- [Recolha objetos temporários](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.region#effect-playground)
- [Reutilize memória entre iterações](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.region_loop#effect-playground)

### Valores com posse no heap usando FxBox<T>

Use `Fx::boxed::<T>(valor)` para guardar um valor tipado sem escolher chaves inteiras nem codificar os campos em bytes. Associe a caixa a uma variável local imutável nova. Use `take()` uma vez para transferir a posse do conteúdo. Uma caixa que sai do escopo sem ser usada é liberada automaticamente. Execute estes exemplos com `mikasa run main.mika`.

```mikasa
import { Fx } from @effect

struct Point { x: int, y: int }
struct Player { pos: Point, active: bool }

func main() {
    n = 4
    pos = Point { x: n, y: n + 3 }
    slot = Fx::boxed::<Player>(Player { pos: pos, active: n <= 8 })
    player = slot.take()
    println(player.pos.x)
    println(player.pos.y)
    println(player.active)
}
```

Uma função pode devolver `FxBox<T>` diretamente com `return Fx::boxed::<T>(valor)`. Aqui o passo capturado sobrevive ao retorno. A chamada a `take()` consome a caixa. A função extraída pode ser chamada várias vezes.

```mikasa
import { Fx, FxBox, FxFn } from @effect

func FxFn<int,int> offset(step: int) {
    return Fx::closure::<int,int>(move |x| x + step)
}

func FxBox<FxFn<int,int>> saved(step: int) {
    return Fx::boxed::<FxFn<int,int>>(offset(step))
}

func main() {
    n = 4
    slot = saved(n)
    add = slot.take()
    println(n)
    println(add.call(4))
    println(add.call(10))
}
```

O backend Rust usa `Box<T>` genérico. O Astra verificado especializa a representação dos tipos compatíveis, incluindo inteiros, booleanos, registros personalizados com campos escalares aninhados, vetores e matrizes de inteiros e booleanos, conteúdos compatíveis de Result e closures tipadas de Fx. Texto nativo exige um backend com suporte a texto. Valem os [limites de registros e Result](./astra-result.md). Ponteiros externos, registros recursivos por valor e registros com vetores ficam fora dessa representação. Para um grafo cíclico, use ligações entre objetos. A caixa possui seu valor separadamente do grafo.

- [Guarde um registro personalizado](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.boxed#effect-playground)
- [Transfira a posse de um vetor](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.boxed_vector#effect-playground)
- [Guarde um erro tipado na caixa](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.boxed_result#effect-playground)
- [Retorne uma closure na caixa](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.boxed_closure#effect-playground)

### Exemplos interativos

- [Some a taxa capturada e dobre o preço](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.map#effect-playground)
- [Transforme o sucesso de int em bool](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.bool#effect-playground)
- [Passe uma closure local como argumento](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.apply#effect-playground)
- [Recupere a falha de estoque](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.catch#effect-playground)
- [Use o resultado como entrada de outro plano](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.flat_map#effect-playground)
- [Some o frete com uma closure de dois argumentos](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.zip_with#effect-playground)
- [Calcule quanto falta para oito unidades](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.filter#effect-playground)
- [Adapte o ambiente de entrada](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.provide#effect-playground)
- [Mude o tipo do erro e recupere o valor](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.recover#effect-playground)
- [Aplique um bônus a partir de dez](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=fx.combine#effect-playground)

## EffectRuntime nativo

**O que é EffectRuntime?** É uma sessão local do Mikasa que mantém o estado de filas, tarefas, serviços e relógio entre chamadas. `open()` cria a sessão. `handle` identifica essa sessão e `close()` libera os recursos. Use `Fx` para um cálculo que só precisa da entrada e de valores capturados.

No laboratório, use **Buscar ou escolher exemplo**. Em **Todas as categorias**, escolha um assunto ou busque uma palavra da descrição. Digite `estado e tarefas` para ver os 75 programas desse grupo ou pesquise pelo nome de um método. Digite um inteiro de 1 a 50, clique em Executar e acompanhe cada etapa. O navegador usa a mesma implementação em Rust compilada para WebAssembly. Os programas copiados importam apenas o módulo integrado do Mikasa. Use uma versão recente do Mikasa com `mikasa run --services main.mika` ou `mikasa run --backend vm main.mika`.

Experimente um fluxo com entrada 4. A sequência 4, 5, 6 vira 8, 10, 12. A primeira leitura devolve 8.

```mikasa
import { EffectRuntime } from @effect

func main() {
    rt = EffectRuntime::open()
    if rt.handle <= 0 {
        println(rt.handle)
        return
    }
    rt.stream(4, 3)
    rt.stream_map(2, 2)
    rt.queue(3)
    batch = rt.stream_to_queue()
    if batch.ok() { println(rt.take().value) }
    println(rt.close())
}
```

Cada operação abaixo retorna EffectResult com status, valor, defeito e status de limpeza. Uma etapa vermelha pode fazer parte do exercício. A etapa seguinte pode recuperar o erro. Feche toda sessão com rt.close(), que devolve um código de status. A sessão usa uma interface limitada a inteiros, uma fila local, um fluxo, um semáforo e uma célula de resolução única. Use sessões separadas para isolar estados. Há até 64 sessões por registro, 64 planos por sessão e 64 etapas por plano. Cada avanço de tempo aceita de 0 a 60000 ms. Callbacks e fibras usam IDs de planos e agendamento cooperativo. Para closures com captura, use `Fx` ou `FxPlan`.

Códigos comuns incluem −2 para recurso fechado ou estado inválido, −3 para argumento inválido, −4 para chave ausente, −8 para leitura pendente ou prazo vencido, −10 para interrupção, −11 para limite de capacidade e −12 para conflito de transação. Consulte `examples/native/effect_runtime.mika` para verificações de isolamento, limites e limpeza.

### Valores e composição

suspend(id, seed) define um plano local. Cada chamada plan_* acrescenta uma etapa à última definição. plan_input() substitui o acumulador pela entrada da próxima execução. plan_read e plan_service leem a referência ou o serviço no momento da execução. plan_map usa os quatro operadores aritméticos verificados descritos acima. Redefinir um plano invalida os resultados em cache. Métodos eager operam na saída anterior. A presença de uma opção é explícita e preserva Some(0).

| Execute o exemplo | Métodos |
| --- | --- |
| [Preserve o zero dentro de uma opção](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.values#effect-playground) | `succeed_none()`, `is_some()`, `succeed_some(value)`, `get_or_else(fallback)` |
| [Adie a gravação até executar o plano](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.suspend#effect-playground) | `suspend(plan, seed)`, `plan_map(op, operand)`, `plan_write(key)`, `ref_get(key)`, `run_sync(plan, input)` |
| [Use uma alternativa quando faltar um valor](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.nullable#effect-playground) | `from_nullish_or(present, value)`, `catch_no_such_element(fallback)`, `as_some()`, `transpose_option(code)` |
| [Passe a resposta ao plano de retorno](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.callbacks#effect-playground) | `plan_input()`, `effectify(code, value)`, `callback(plan)` |
| [Passe a saída de um plano ao próximo](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.compose#effect-playground) | `gen(first, second)`, `flat_map_eager(plan)` |
| [Transforme o resultado atual na hora](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.eager#effect-playground) | `succeed(value)`, `map_eager(op, operand)`, `map_both_eager(delta, code)`, `fail(code)`, `map_error_eager(code)`, `catch_eager(value)` |
| [Guarde um valor intermediário por chave](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.bindings#effect-playground) | `bind_to(key)`, `bind(key, delta)`, `let_value(key, value)`, `binding(key)` |
| [Leia o status de uma falha](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.types#effect-playground) | `result()`, `option()` |
| [Leia duas saídas na ordem de entrada](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.zip#effect-playground) | `zip(left, right)`, `zip_at(index)` |
| [Use um resultado como identificador de plano](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.flatten#effect-playground) | `flatten()` |
| [Execute o mesmo plano com e sem rastreamento](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.fn#effect-playground) | `is_effect(plan)`, `fn_traced(plan, input)`, `fn_untraced(plan, input)`, `fn_untraced_eager(plan)` |

### Falhas e defeitos

Uma causa inclui falha ou defeito. Etiquetas numéricas identificam erros e um segundo inteiro pode representar um motivo aninhado. match_eager preserva defeitos e match_cause_eager permite tratá-los. Os filtros incluem os extremos da faixa. Filtros de diagnóstico registram um evento estruturado e preservam o resultado anterior. O esquema de inteiros valida o intervalo inclusivo na entrada e na saída.

| Execute o exemplo | Métodos |
| --- | --- |
| [Recupere apenas os erros da faixa escolhida](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.errors#effect-playground) | `catch_filter(low, high)`, `die(code)`, `catch_cause_filter(low, high)` |
| [Escolha uma saída pelo motivo do erro](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.reasons#effect-playground) | `fail_reason(tag, reason)`, `catch_reason(reason, fallback)`, `catch_reasons(first, second)` |
| [Extraia o motivo de um erro pela etiqueta](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.unwrap#effect-playground) | `unwrap_reason(tag)` |
| [Escolha o tratamento de erros e defeitos](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.match#effect-playground) | `match_eager(failure, success)`, `match_cause_eager(failure, success)` |
| [Escolha e execute o plano de recuperação](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.handlers#effect-playground) | `match_effect_eager(failure, success)`, `match_cause_effect_eager(failure, success)` |
| [Registre a causa preservando a falha](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.tap#effect-playground) | `fail_cause(code, defect)`, `tap_cause_if(code, note)`, `tap_cause_filter(low, high)`, `log_count()`, `log_at(index)` |
| [Inverta uma falha e recupere um plano](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.recover#effect-playground) | `flip()`, `plan_fail(code)`, `plan_recover(fallback)` |
| [Transforme o valor a partir do limite](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.conditions#effect-playground) | `filter_map_effect(minimum, plan)` |
| [Observe falhas e saídas selecionadas](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.filters#effect-playground) | `on_error_filter(low, high)`, `on_exit_filter(low, high)` |
| [Mantenha as leituras a partir do limite](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.partition#effect-playground) | `stream(first, count)`, `stream_filter(minimum)`, `stream_fold(initial, op)` |
| [Escolha a primeira leitura válida](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.selection#effect-playground) | `head()`, `find_first_filter(minimum)` |
| [Valide um valor dentro de uma faixa inteira](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.schema#effect-playground) | `schema(minimum, maximum)`, `decode(value)`, `encode(value)` |
| [Crie um erro ou defeito a partir de um plano](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.cause#effect-playground) | `fail_sync(plan)`, `match_value(failure, success)`, `fail_cause_sync(plan, defect)`, `match_cause(failure, success)` |

### Relógio, requisições e cache

O relógio da sessão começa em 0. advance e yield_now_with avançam o agendador em milissegundos lógicos. O cache vence no prazo exato, inclusive para resultados de falha. invalidate remove uma entrada. schedule executa o plano um número limitado de vezes e passa a saída anterior à próxima rodada. timed mede o tempo desde o agendamento até a conclusão. Uma fibra never fica pendente até ser interrompida. O laço limitado forever retorna −11 quando esgota o orçamento indicado.

| Execute o exemplo | Métodos |
| --- | --- |
| [Aplique um prazo a um valor opcional](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.race#effect-playground) | `timeout_option(delay_ms, deadline_ms)` |
| [Troque de plano se o primeiro falhar](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.retry#effect-playground) | `with_execution_plan(first, fallback)` |
| [Repita o plano com um limite](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.loops#effect-playground) | `plan_log(level)`, `replicate(plan, times)` |
| [Recupere uma falha durante a repetição](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.repeat#effect-playground) | `repeat_or_else(times, fallback)` |
| [Acumule com intervalos fixos](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.schedule#effect-playground) | `schedule_from(start, spacing)`, `schedule(plan, times)`, `clock()` |
| [Leia o cache antes e depois da expiração](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.ttl#effect-playground) | `plan_read(key)`, `ref_set(key, value)`, `cached_with_ttl(plan, ttl_ms)`, `ref_update(key, delta)`, `advance(ms)` |
| [Invalide um resultado em cache](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.cache#effect-playground) | `cached(plan)`, `invalidate(plan)`, `cache_hits()` |
| [Meça o tempo lógico entre pausas](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.clock#effect-playground) | `timed(plan, duration)`, `yield_now()`, `yield_now_with(ms)` |
| [Interrompa o laço ao atingir o orçamento](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.budget#effect-playground) | `forever(plan, budget)` |
| [Observe um resultado pendente no prazo](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.pending#effect-playground) | `never()`, `join(fiber)`, `interrupt_fiber(fiber)` |
| [Use o relógio lógico como entrada de um plano](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.clockWith#effect-playground) | `clock_with(plan)` |

### Coordenação e fluxos

As fibras capturam o plano e o ambiente de serviços ao iniciar. A sessão executa as fibras prontas por prazo e desempata pelo ID. join avança até o prazo escolhido. Fechar um escopo cancela suas fibras pendentes. Tarefas independentes duram até o fechamento da sessão. Uma máscara protege a fibra de interrupção explícita. Para workers nativos, use Task e Effect::race. tx(plan, input) restaura as referências em caso de falha e mantém os logs. Transações explícitas mantêm as alterações em uma cópia privada das referências. Uma gravação concorrente causa conflito ao confirmar. tx_retry atualiza a cópia e descarta alterações pendentes. Reaplique a mudança antes de confirmar. Leituras pendentes de filas e promessas retornam −8. A transferência do fluxo para a fila é integral. Cada assinante tem a própria fila.

| Execute o exemplo | Métodos |
| --- | --- |
| [Aguarde filhos e tarefas independentes em separado](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.fork#effect-playground) | `fork_child(plan, delay_ms)`, `fork_detach(plan, delay_ms)`, `fiber_id()`, `await_all_children()` |
| [Interrompa o filho antes de ele gravar](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.cancel#effect-playground) | `abort_signal()` |
| [Restaure a política de interrupção anterior](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.masks#effect-playground) | `interruptible()`, `uninterruptible_mask()`, `restore_mask()` |
| [Permita a interrupção temporariamente](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.interrupt#effect-playground) | `uninterruptible()`, `interruptible_mask()` |
| [Confirme uma transação de forma atômica](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.state#effect-playground) | `tx_begin()`, `tx_set(key, value)`, `tx_get(key)`, `tx_commit()` |
| [Detecte uma gravação concorrente e recomece](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.conflict#effect-playground) | `tx_retry()`, `tx_rollback()` |
| [Substitua uma referência se o valor coincidir](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.compare#effect-playground) | `compare_and_set(expected, value)` |
| [Dobre um fluxo e consuma a fila em ordem](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.stream#effect-playground) | `stream_map(op, operand)`, `queue(capacity)`, `stream_to_queue()`, `take()` |
| [Descarte a primeira leitura e mantenha duas](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.slice#effect-playground) | `stream_drop(count)`, `stream_take(count)`, `stream_at(index)` |
| [Observe uma fila cheia e encerre o uso](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.capacity#effect-playground) | `offer(value)`, `queue_size()`, `shutdown()` |
| [Resolva uma vez e recuse a segunda gravação](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.deferred#effect-playground) | `deferred()`, `await_deferred()`, `resolve(value)`, `reject(code)` |
| [Reserve e devolva permissões](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.semaphore#effect-playground) | `semaphore(permits)`, `acquire(permits)`, `release(permits)` |
| [Entregue a dois assinantes independentes](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.pubsub#effect-playground) | `subscribe()`, `publish(value)`, `receive(subscriber)`, `unsubscribe(subscriber)` |
| [Desfaça a gravação após uma falha no plano](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.atomic#effect-playground) | `tx(plan, input)` |

### Serviços, camadas e escopos

As chaves de serviço e os IDs de plano são inteiros locais. layer guarda o plano de criação e provide o executa e instala o valor. context devolve o índice de uma cópia do ambiente a partir de zero. provide_context mescla os serviços e set_context substitui o ambiente. open_scope guarda os serviços, anotações de log e trecho de rastreamento ativo. close_scope executa as limpezas em ordem inversa, continua após uma falha e restaura o ambiente. A chave de requisição é combinada com o plano de resolução. request_unsafe ignora a deduplicação.

| Execute o exemplo | Métodos |
| --- | --- |
| [Execute as limpezas em ordem inversa](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.release#effect-playground) | `open_scope()`, `add_finalizer(plan)`, `close_scope()` |
| [Registre a limpeza após adquirir o recurso](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.disposable#effect-playground) | `acquire_disposable(acquire, release)`, `release_count()` |
| [Libere o recurso adquirido uma única vez](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.finalizers#effect-playground) | `acquire_release(acquire, release)` |
| [Cancele tarefas ao fechar um escopo](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.scope#effect-playground) | `fork_scoped(plan, delay_ms)`, `fork_in(plan, scope)` |
| [Isole a alteração de um serviço](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.local#effect-playground) | `provide_service(key, value)`, `update_service_scoped(key, delta)`, `service(key)` |
| [Construa um serviço a partir de uma camada](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.services#effect-playground) | `layer(key, plan)`, `provide(key)` |
| [Salve e restaure dependências](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.context#effect-playground) | `context()`, `update_service(key, delta)`, `set_context(id)` |
| [Combine dois ambientes de serviços](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.merge#effect-playground) | `update_context(id, delta)`, `provide_context(id)`, `service_option(key)` |
| [Forneça um serviço com um plano adiado](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.plan#effect-playground) | `provide_service_effect(key, plan)`, `plan_service(key)`, `scoped_with(plan)` |
| [Injete o serviço em um plano](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.inject#effect-playground) | `context_with(key, plan)` |
| [Elimine requisições repetidas por chave e plano](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.resolver#effect-playground) | `request(key, plan)`, `request_unsafe(key, plan)`, `clear_requests()` |
| [Passe o status de saída ao plano de limpeza](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.exit#effect-playground) | `on_exit_primitive(cleanup)` |

### Execução e observabilidade

run_fork agenda o trabalho e retorna o ID da fibra. run_promise aguarda o plano agendado. Variantes exit devolvem o status como inteiro. fn_traced cria um trecho de rastreamento por chamada. fn_untraced_eager usa a saída anterior como entrada. O callback é outro plano que consome o resultado com plan_input. Os níveis de log vão de 0 (trace) a 5 (fatal). Índices de evento e de fluxo começam em 0. IDs de trechos começam em 1. Cada sessão guarda contadores, anotações e durações locais. Nenhuma telemetria é enviada.

| Execute o exemplo | Métodos |
| --- | --- |
| [Execute de forma síncrona com um serviço](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.sync#effect-playground) | `run_sync_exit(plan, input)`, `run_sync_exit_with(plan, key)`, `run_sync_with(plan, key)` |
| [Aguarde um plano agendado e confira sua saída](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.promises#effect-playground) | `run_promise_exit(plan)`, `run_promise_exit_with(plan, key)`, `run_promise(plan)`, `run_promise_with(plan, key)` |
| [Inicie duas fibras e aguarde pelo ID](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.runners#effect-playground) | `run_fork(plan)`, `run_fork_with(plan, key)`, `with_fiber_succeed(fiber)`, `with_fiber(fiber, plan)` |
| [Use outro plano como retorno](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.handler#effect-playground) | `run_callback(plan, callback)` |
| [Execute o retorno com um serviço](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.serviceCallback#effect-playground) | `run_callback_with(plan, key)` |
| [Conte as tarefas concluídas](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.supervise#effect-playground) | `with_supervisor(enabled)`, `completed()` |
| [Filtre níveis de log e preserve os metadados](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.logs#effect-playground) | `with_logger(minimum)`, `annotate_logs(key, value)`, `log_trace(value)`, `log_debug(value)`, `log_info(value)`, `log_warning(value)`, `log_error(value)`, `log_fatal(value)`, `log_annotation(key)` |
| [Consulte os metadados de um evento no escopo](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.logscope#effect-playground) | `annotate_logs_scoped(key, value)`, `with_log_span(label)`, `log_with_level(level, value)`, `log(value)`, `log_level(index)`, `log_span(index)`, `log_time(index)` |
| [Rastreie o trecho filho e seus vínculos](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.tracing#effect-playground) | `with_tracer(enabled)`, `make_span(label)`, `current_parent_span()`, `annotate_current_span(key, value)`, `span_annotation(key)`, `link_spans(id)`, `span_links()`, `current_span()`, `end_span()`, `span_label(id)` |
| [Meça a duração ao fechar o escopo](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.spans#effect-playground) | `with_tracer_timing(enabled)`, `make_span_scoped(label)`, `span_duration(id)` |
| [Escolha o trecho pai de um plano](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.parent#effect-playground) | `with_parent_span(id)`, `with_span(label, plan)`, `with_span_scoped(label, plan)`, `use_span(plan)` |
| [Conte sucessos, falhas e defeitos](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.metrics#effect-playground) | `with_error_reporting(enabled)`, `track_successes(key)`, `track_errors(key)`, `track_defects(key)`, `track(key, delta)`, `metric(key)`, `error_count()` |
| [Some o tempo decorrido a uma métrica](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.duration#effect-playground) | `track_duration(key, span)` |
| [Aplique anotações padrão aos próximos trechos](https://liy77.github.io/mikasa/docs/pt-br/native-effect/?effect=rt.annotations#effect-playground) | `annotate_spans(key, value)`, `span_annotations()` |

## Backends e limites

APIs gerenciadas de resultado/plano funcionam em Astra VM, VM com ownership, JIT opcional, nativo PE/ELF com serviços e Rust. O laboratório executa o mesmo núcleo puro compilado para WebAssembly. `sleep` e `plan.timeout` utilizam temporizadores reais da Web; `promise` e `try_promise` resolvem ou rejeitam uma Promise real da Web e constroem o resultado final no WASM. É um adaptador para o host do navegador, não a execução do registro de tarefas do SO/Tokio. `all` reúne quatro temperaturas de exemplo em ordem e para na primeira falha. O WASM usa as mesmas listas, lotes, políticas e planos de limpeza do backend Rust. O navegador controla os intervalos de `retry` e o prazo compartilhado de `retry_within`. O navegador não é um compilador Mikasa geral. Execute o exemplo completo de 40 verificações `examples/native/effect_advanced.mika` com `mikasa run --services main.mika`, `mikasa run --backend vm main.mika` ou `mikasa build --backend rust main.mika`. Coleções host usam recursos gerenciados limitados; libere-as e tarefas pertencentes ao chamador. Para concorrência real consulte [Async / await, tarefas e promises](native_services_tasks.md).

### Orçamento único para tentativas

`RetryPolicy::fixed(attempts,delay_ms)` usa um intervalo constante;
`RetryPolicy::immediate(attempts)` não espera entre tentativas.
`plan.retry_within(policy,budget_ms)` usa um prazo monotônico compartilhado
para tentativas e esperas, de 0 a 60000 ms. Não inicia outra tentativa quando
o prazo expira (status -8) nem uma espera que consuma o orçamento restante.
Defeitos e falhas de limpeza continuam não recuperáveis. A verificação
do tempo de operações puras é cooperativa, não preempção do processo.
