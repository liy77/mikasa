# Efeitos explícitos: @effect

[English](../en/native-effect.md)

Inspirado no guia [Effect v4: Creating Effects](https://effect.website/docs/v4/getting-started/creating-effects), Mikasa separa resultados inteiros, falhas recuperáveis e defeitos, com operações verificadas adiadas, espera real de tarefas, sleep, coleções ordenadas, retry, limpeza e prazos. Efeitos nativos usam os workers do Astra; Rust gerado usa o mesmo registro Tokio de `@async`. Não é uma cópia do tipo genérico `Effect<A,E,R>` de TypeScript nem runtime de callbacks arbitrários.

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

`sync(op,a,b)` e `try_sync(op,a,b)` criam um `EffectPlan` sem começar a executar. Operações: `0` adição verificada, `1` subtração, `2` multiplicação, `3` divisão, `4` soma inclusiva (até 10.000 termos). Overflow retorna falha -1, divisão por zero -2, intervalo inválido -3, limite da soma -11, seletor desconhecido defeito -3. `run_pure()` executa somente planos puros; `run()` suporta também planos host. `succeed_plan(value)`, `fail_plan(code)` e `die_plan(code)` são constantes adiadas. `try_sync` é um alias verificado, não captura exceção de callback arbitrário. A ABI nativa atual não suporta closures gerais de efeitos. `map(op,operand)` aceita seletores 0–3 sobre valor já bem-sucedido; `map_add`, `map_multiply` e `as_value` são atalhos. `flat_map(next)`, `and_then(next)` e `tap(next)` compõem resultados já avaliados, não callbacks lazy; `tap` conserva o primeiro valor quando o segundo tem sucesso. Use um `if` ou lista adiada para sequenciar preguiçosamente.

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

Os exemplos estão agrupados em **Concorrência**, **Agendamento**, **Erros**, **Construtores** e **Escopo**. A busca aceita `raceAll` e `Effect::race_all`. Use os nomes em snake_case no código Mikasa. Os ícones representam valores inteiros e os balões explicam as falhas.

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

## Backends e limites

APIs gerenciadas de resultado/plano funcionam em Astra VM, VM com ownership, JIT opcional, nativo PE/ELF com serviços e Rust. O laboratório executa o mesmo núcleo puro compilado para WebAssembly. `sleep` e `plan.timeout` utilizam temporizadores reais da Web; `promise` e `try_promise` resolvem ou rejeitam uma Promise real da Web e constroem o resultado final no WASM. É um adaptador para o host do navegador, não a execução do registro de tarefas do SO/Tokio. `all` reúne quatro temperaturas de exemplo em ordem e para na primeira falha. O WASM usa as mesmas listas, lotes, políticas e planos de limpeza do backend Rust. O navegador controla os intervalos de `retry` e o prazo compartilhado de `retry_within`. O navegador não é um compilador Mikasa geral. Execute o exemplo completo de 40 verificações `examples/native/effect_advanced.mika` com `mikasa run --services main.mika`, `mikasa run --backend vm main.mika` ou `mikasa build --backend rust main.mika`. Coleções host usam recursos gerenciados limitados; libere-as e tarefas pertencentes ao chamador. Para concorrência real consulte [Async / await, tarefas e promises](native_services_tasks.md). Não há ambientes genéricos de dependências, callbacks lazy arbitrários, interrupção automática de fibers ou compatibilidade com runtime TypeScript.

### Orçamento único para tentativas

`RetryPolicy::fixed(attempts,delay_ms)` usa um intervalo constante;
`RetryPolicy::immediate(attempts)` não espera entre tentativas.
`plan.retry_within(policy,budget_ms)` usa um prazo monotônico compartilhado
para tentativas e esperas, de 0 a 60000 ms. Não inicia outra tentativa quando
o prazo expira (status -8) nem uma espera que consuma o orçamento restante.
Defeitos e falhas de limpeza continuam não recuperáveis. A verificação
do tempo de operações puras é cooperativa, não preempção do processo.
