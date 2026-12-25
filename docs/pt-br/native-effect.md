# Efeitos explícitos: @effect

[English](../en/native-effect.md)

A biblioteca embutida `@effect` torna explícitos resultados inteiros, recuperação, falhas de liberação, políticas de retentativa e prazos monotônicos. Ela se inspira na [trilha de aprendizado do Effect](https://effect.website/docs/v4/onboarding): erros e recuperação devem aparecer claramente no programa. Esta é a API síncrona de resultados e políticas do Mikasa, não o runtime TypeScript do Effect nem uma implementação de seu tipo genérico lazy `Effect<A,E,R>`.

## 1. Criar um resultado

`EffectResult` contém três inteiros: `status`, `value` e `cleanupStatus`. Ambos os status devem ser zero para `ok()` retornar verdadeiro. Um código de falha é um dado explícito, não uma exceção; `Effect::fail(0)` normaliza o código para -1, de modo que solicitar uma falha nunca cria sucesso.

```mikasa
import { Effect } from @effect

func main() {
    success = Effect::succeed(42)
    failure = Effect::fail(7)
    from_status = Effect::fromStatus(0, 25)
    println(success.ok())
    println(failure.status)
    println(from_status.value)
}
```

Saída: `true`, `7`, `25`. Um resultado com falha tem valor zero. Essa convenção de status é própria de Effect: converta o retorno de uma outra API seguindo o contrato daquela API antes de criar o resultado.

## 2. Compor, falhar e recuperar

Use `andThen(next)` para combinar dois resultados já obtidos: se o primeiro teve sucesso, o segundo vira o resultado; caso contrário a primeira falha permanece. Use `recover(fallback)` para recuperar a falha da operação, sem descartar uma falha de liberação. Se o primeiro já teve sucesso, recover não o modifica.

```mikasa
import { Effect } from @effect

func main() {
    failed = Effect::fail(7)
    fallback = Effect::succeed(42)
    chained = failed.andThen(fallback)
    recovered = failed.recover(fallback)
    println(chained.status)
    println(recovered.ok())
    println(recovered.value)
}
```

Saída: `7`, `true`, `42`. Os argumentos são avaliados antes da chamada. Diferentemente de um pipeline lazy do Effect, `andThen` não impede a execução de um efeito colateral dentro de um argumento. Quando uma operação deve acontecer somente após sucesso, use um `if first.ok()` comum e execute a próxima operação dentro do ramo. O laboratório de **Resultados** acima executa os mesmos construtores e métodos em WebAssembly.

## 3. Preservar falhas de liberação

Chame você mesmo o método close ou release do recurso, depois registre o status com `withCleanup(status)`. Assim o status original da operação e o primeiro status de liberação não zero são preservados. A falha de liberação torna `ok()` falso mesmo quando a operação teve sucesso; `recover` não esconde essa falha.

```mikasa
import { Effect } from @effect

func main() {
    operation = Effect::succeed(42)
    cleanup = operation.withCleanup(-5)
    again = cleanup.withCleanup(-6)
    attempted = again.recover(Effect::succeed(99))
    println(attempted.status)
    println(attempted.cleanupStatus)
    println(attempted.ok())
}
```

Saída: `0`, `-5`, `false`. Os valores negativos demonstram o registro do status de liberação, não fechar de fato um arquivo ou conexão. A aba **Liberação** permite testar esse comportamento; mude o primeiro status para zero e veja o próximo não zero ser preservado. A API não instala finalizadores automáticos, desempilhamento de escopo ou tratamento de exceções.

## 4. Decidir quando repetir

`RetryPolicy::exponential(attempts, initial_ms, max_ms)` cria uma política limitada. O número de tentativas inclui a chamada inicial e começa em 1. O atraso antes de repetir dobra após cada tentativa falha, limitado pelo máximo configurado. Uma política aceita 1–64 tentativas, atrasos não negativos e `0 <= initial_ms <= max_ms <= 60000`. Parâmetros inválidos criam uma política inválida, sem ajuste silencioso dos limites.

```mikasa
import { Effect, RetryPolicy } from @effect

func main() {
    failed = Effect::fail(7)
    policy = RetryPolicy::exponential(4, 100, 250)
    for attempt in 1..5 {
        println(policy.shouldRetry(attempt, failed))
        println(policy.delayMs(attempt))
    }
}
```

Os atrasos são 100, 200, 250 e -1 ms. As decisões de repetir são verdadeiras nas tentativas 1–3 e falsas na 4. Uma operação bem-sucedida ou um resultado com erro de liberação nunca pode ser repetido pela política. `delayMs` apenas calcula o atraso; não espera nem dispara uma nova tentativa. O chamador escolhe quais erros são transitórios, executa novamente a operação e espera se necessário. Repetir gravações não idempotentes pode duplicar efeitos. A aba **Retentativas** avalia todas as linhas usando a política compilada, sem requisições de rede ou execução de retentativas.

## 5. Definir um orçamento de tempo

`Deadline::after(ms)` usa o relógio monotônico real, não o relógio civil. Aceita 0–60000 ms; `remainingMs()` retorna duração não negativa ou -1 para entrada inválida. `expired()` só retorna verdadeiro para um prazo válido cujo tempo restante é zero. Prazo de zero expira imediatamente.

```mikasa
import { Deadline } from @effect

func main() {
    now = Deadline::after(0)
    invalid = Deadline::after(-1)
    println(now.expired())
    println(invalid.valid())
    println(invalid.remainingMs())
}
```

Saída: `true`, `false`, `-1`. A aba **Prazo** utiliza o relógio monotônico real do navegador através do mesmo cálculo de Deadline empregado no Mikasa nativo. Não é um temporizador de cancelamento simulado.

Passe o orçamento restante a uma operação que suporta timeout. A API de Task em `@async`, por exemplo, oferece espera com limite de tempo e cancelamento explícito. Um Deadline, sozinho, não interrompe tarefas, código arbitrário ou inicia um escalonador.

```mikasa
import { Effect, Deadline } from @effect
import { Task } from @async

func main() {
    task = Task::sleep(10, 42)
    budget = Deadline::after(500)
    completed = task.wait(budget.remainingMs())
    if completed.status != 1 {
        _cancelled = task.cancel()
    }
    closed = task.close()
    mut cleanup = closed
    if closed == 1 { cleanup = 0 }
    if completed.status == 1 {
        reported = Effect::succeed(completed.value).withCleanup(cleanup)
        println(reported.ok())
    } else {
        reported = Effect::fail(completed.status).withCleanup(cleanup)
        println(reported.ok())
    }
}
```

O exemplo fecha explicitamente a tarefa e cancela uma operação não concluída. Quando o sistema conclui a tarefa dentro do prazo, retorna verdadeiro. O status 1 de Task significa concluído e Task.close() retorna 1 no sucesso; por isso o código de liberação é normalizado para o sucesso zero de Effect. Para o contrato completo de tarefas e concorrência real, veja [Async / await, tarefas e promises](native_services_tasks.md).

## Referência da API

| Tipo | Construtor ou método | Significado |
| --- | --- | --- |
| `Effect` | `succeed(value)` | Cria valor inteiro bem-sucedido |
| `Effect` | `fail(status)` | Cria falha; zero vira -1 |
| `Effect` | `fromStatus(status,value)` | Status zero vira sucesso, senão falha |
| `EffectResult` | `ok()` | Ambos os status iguais a zero |
| `EffectResult` | `andThen(next)` | Retorna next se o atual teve sucesso, senão atual |
| `EffectResult` | `recover(fallback)` | Recupera falha da operação, não da liberação |
| `EffectResult` | `withCleanup(status)` | Preserva primeiro status explícito de liberação não zero |
| `RetryPolicy` | `exponential(attempts,initial_ms,max_ms)` | Cria política de backoff limitada |
| `RetryPolicy` | `valid()` | Parâmetros dentro dos limites |
| `RetryPolicy` | `shouldRetry(attempt,result)` | Falha antes da última tentativa, sem erro de liberação |
| `RetryPolicy` | `delayMs(attempt)` | Atraso calculado ou -1 |
| `Deadline` | `after(ms)` | Cria prazo monotônico |
| `Deadline` | `valid()` / `expired()` | Consultas de validade e expiração |
| `Deadline` | `remainingMs()` | Orçamento restante ou -1 |

VM Astra, VM verificada, nativo com serviço host e o backend Rust gerado compartilham a semântica de resultados e políticas. No Astra, o relógio monotônico usa serviço host; o backend Rust usa seu relógio monotônico nativo. Execute nativamente com `mikasa run --services main.mika`. O laboratório interativo executa a mesma implementação Rust compilada para WebAssembly, com o navegador fornecendo o relógio monotônico. Ele gera exemplos legíveis em Mikasa, mas não executa texto arbitrário como um compilador geral. Esta API inicial não oferece tipo Effect genérico, injeção de dependências, pipelines lazy, finalizadores automáticos, concorrência estruturada nem callbacks arbitrários de corrotina. A [documentação oficial do Effect](https://effect.website/docs/) explica esses conceitos mais amplos separadamente.
