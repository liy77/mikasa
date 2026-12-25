# Efeitos explícitos: @effect

[English](../en/native-effect.md)

Inspirada nos conceitos de erros explícitos, retentativas e ciclo de vida do [Effect](https://effect.website/docs/). Esta primeira biblioteca Mikasa representa resultados inteiros e políticas explícitas, não o runtime de fibers do Effect TypeScript.

```mikasa
import { Effect, RetryPolicy, Deadline } from @effect

func main() {
    attempt = Effect::fail(7)
    policy = RetryPolicy::exponential(4,10,250)
    deadline = Deadline::after(500)
    if policy.shouldRetry(1,attempt) && !deadline.expired() {
        println(policy.delayMs(1))
    }
    recovered = attempt.recover(Effect::succeed(42))
    println(recovered.ok())
}
```

## API

- `Effect::succeed(value)`, `Effect::fail(status)`, `Effect::fromStatus(status,value)` criam `EffectResult`. Sucesso tem status zero; falha solicitada com status zero vira -1. Os campos inteiros do resultado são status, value e cleanupStatus.
- `EffectResult.ok()` verifica operação e limpeza. `andThen(next)` conserva a falha anterior; `recover(fallback)` recupera a operação, mas nunca esconde falha de limpeza. Combinam resultados já avaliados, não callbacks.
- `withCleanup(status)` registra o primeiro status de limpeza não zero sem substituir o status original. Chame close/release explicitamente no sucesso e na falha. Não há finalização automática de escopo ou exceções.
- `RetryPolicy::exponential(attempts,initial_ms,max_ms)` valida limites (1–64 tentativas, atraso 0–60000 ms). `shouldRetry(attempt,result)` indica falha antes da última tentativa, exceto falhas de limpeza. `delayMs(attempt)` retorna o backoff exponencial limitado ou -1 para tentativa inválida/esgotada. O chamador repete a operação, decide quais erros permitem repetição e dorme se necessário; repetir uma operação não idempotente pode causar efeitos duplicados.
- `Deadline::after(ms)` usa um relógio monotônico real (0–60000 ms); `remainingMs()` retorna tempo restante ou -1 se inválido; `expired()` e `valid()` consultam estado. Passe o tempo restante à operação com timeout, como espera de tarefa ou captura de processo. Esse deadline não cancela nem interrompe código arbitrário.

VM Astra, nativo com serviço host e Rust seguem a mesma semântica; no Astra somente o relógio utiliza serviço host. Tarefas assíncronas existem separadamente em `@async`. Esta primeira API não oferece tipo Effect genérico, injeção de dependências, pipelines lazy, finalização automática de recursos ou callbacks de corrotina arbitrários.