# @async e @task - Tarefas e promessas nativas

[English](../en/native_services_tasks.md)

Workers nativos executam trabalhos reais e limitados em threads do sistema operacional, em paralelo ao programa Mikasa. Use `@async`, `@task` ou `@tasks` (nome canônico `native_tasks`). Uma tarefa tem identificador verificado e um resultado terminal. Uma promessa tem resultado resolvido ou rejeitado manualmente e não aloca thread do sistema.

Esta biblioteca **não** é executor genérico de funções, closures, futures, goroutines ou pool reutilizável de workers. Os trabalhos suportados são timers assíncronos independentes, somas inteiras limitadas e hash FNV-1a. Diferente de fallback síncrono ou concorrência simulada, cada trabalho de fundo executa em uma thread real e limitada, criada dinamicamente. Resolver uma promessa é síncrono; a promessa representa um sinal de conclusão, não criação de thread.

Para futures e promises no transpiler Rust, veja [Async no Rust com Tokio](async-rust.md). Para a sintaxe nativa, veja [Async/await nativo](native-async-syntax.md).

## Execute o exemplo

O [exemplo completo executável](../../examples/native/task_workers.mika) cria workers de timer reais simultâneos, comprova cancelamento independente e limite de capacidade, calcula soma e hash de Buffer copiado, resolve duas promessas independentes, aguarda tarefas e fecha recursos.

```sh
astra run examples/native/task_workers.mika
astra run --owned examples/native/task_workers.mika
astra jit examples/native/task_workers.mika
astra native-services examples/native/task_workers.mika
mikasa vm native-services examples/native/task_workers.mika
```

Disponível na VM Astra, VM owned, JIT Cranelift (quando habilitado) e AOT x86-64 PE/ELF real com host de serviços verificados. AOT executa código de máquina que envia tarefas ao host nativo, sem fallback para interpretação ou transpilação Rust. No ELF via WSL os workers pertencem ao host Windows. Veja [serviços nativos](native-services.md).

## Objetos Task

| Método | Descrição |
| --- | --- |
| `Task::sleep(ms: int, value: int) -> Task` | Envia timer sem bloquear (0..60000 ms), retorna valor fornecido ao concluir |
| `Task::sum(first: int, last: int) -> Task` | Soma inteira inclusiva, até 10.000.000 itens; rejeita overflow com -3 |
| `Task::hash(data: Buffer) -> Task` | Hash FNV-1a de 64 bits de cópia dos bytes, retorna padrão de bits em i64 com sinal; não criptográfico |
| `Task::race(first: Task, second: Task, timeout_ms: int) -> int` | 1 ou 2 para entrada terminal observada, 0 timeout; empate escolhe menor índice |
| `Task::all(first: Task, second: Task, timeout_ms: int) -> int` | 1 se ambas terminais, 0 timeout; cancelamento e rejeição também são terminais |
| `Task::setWorkerLimit(limit: int) -> int` | 1 no sucesso, limite 1..16; -7 ao reduzir abaixo da quantidade atual de threads vivas |
| `Task::workerLimit() -> int` | Limite atual de threads, padrão 8 |
| `Task::activeWorkers() -> int` | Threads do sistema ainda ativas, não quantidade de identificadores |
| `Task::liveCount() -> int` | Identificadores registrados, inclusive tarefas terminais e promessas pendentes |
| `status() -> int` | Estado da tarefa (veja tabela) ou erro |
| `valid() -> bool` | True para identificador registrado, mesmo terminal |
| `wait(timeout_ms: int) -> TaskResult` | Aguarda até terminar ou timeout; resultado traz estado e valor inteiro |
| `cancel() -> int` | 1 se mudou de pendente para cancelada; 0 se já terminal |
| `close() -> int` | 1: cancela quando pendente, aguarda thread e libera identificador |
| `await_task(task: Task) -> TaskResult` | Espera verificada com prazo limitado de 60000 ms |

`TaskResult { status: int, value: int }` utiliza:

| Status | Valor |
| ---: | --- |
| 0 | Pendente ou timeout; valor 0 |
| 1 | Concluída; valor inteiro exato |
| 2 | Cancelada; valor 0 |
| 3 | Rejeitada; código de erro negativo em value |
| Negativo | Erro de entrada, identificador ou recurso; valor 0 |

```mika
import { Task, TaskResult, Promise, await_task } from @task
func main() {
    timer = Task::sleep(100,99)
    sum = Task::sum(1,100)
    result = sum.wait(3000)
    println(result.status == 1 && result.value == 5050)
    elapsed = await_task(timer)
    println(elapsed.status == 1 && elapsed.value == 99)
    println(Task::all(timer,sum,0) == 1)
    timer.close()
    sum.close()

    promise = Promise::pending()
    future = promise.task()
    println(promise.resolve(42) == 1)
    settled = future.wait(0)
    println(settled.status == 1 && settled.value == 42)
    future.close()
}
```

## Objetos Promise

| Método | Descrição |
| --- | --- |
| `Promise::pending() -> Promise` | Promessa para resolver manualmente, sem thread de fundo |
| `task() -> Task` | Alias para ler/aguardar/cancelar/fechar o mesmo identificador |
| `resolve(value: int) -> int` | 1 se concluiu promessa pendente; 0 se já terminal |
| `reject(code: int) -> int` | 1 se rejeitada; código deve ser negativo; 0 se já terminal |
| `status() -> int` / `valid() -> bool` | Igual a Task |
| `wait(timeout_ms: int) -> TaskResult` | Igual a Task |
| `cancel() -> int` / `close() -> int` | Igual a Task |

O resultado é definido exatamente uma vez sob uma trava compartilhada. O resultado terminal (concluído, rejeitado ou cancelado) não muda até fechar. Copiar tarefa/promessa cria alias do mesmo identificador; fechar qualquer alias invalida todos, mas não outros recursos independentes. `race` não cancela implicitamente quem perdeu. `all` observa estados terminais mas não garante sucesso: confira resultados. Feche explicitamente para liberar identificadores; ao encerrar, o runtime cancela todos e aguarda workers. Não há RAII por objeto, detach implícito, execução arbitrária de callbacks nem agendamento de E/S assíncrona por esta biblioteca.

## API bruta e ABI de descritores

Todos argumentos e retornos são int com sinal (i64). `task_wait` escreve um i64 little-endian no offset do banco apenas em conclusão ou rejeição; timeout/cancelamento mantêm a saída intacta. `task_select` e `task_all` aceitam 1..64 identificadores codificados como i64 little-endian consecutivos; validam todos antes de esperar. Uma única espera usa prazo absoluto monotônico, não um timeout separado por identificador.

| Op | Função | Retorno |
| ---: | --- | --- |
| 960 | `task_sleep(ms: int, value: int)` | Identificador positivo |
| 961 | `task_sum(first: int, last: int)` | Identificador positivo |
| 962 | `task_hash(offset: int, length: int)` | Identificador positivo; copia intervalo do banco |
| 963 | `task_status(handle: int)` | Estado |
| 964 | `task_wait(handle: int, timeout_ms: int, out_offset: int)` | Estado; escreve valor em 1 ou 3 |
| 965 | `task_cancel(handle: int)` | 1 mudou estado, 0 terminal |
| 966 | `task_close(handle: int)` | 1 fechado |
| 967 | `task_select(offset: int, count: int, timeout_ms: int)` | Índice terminal a partir de 1, 0 timeout |
| 968 | `task_all(offset: int, count: int, timeout_ms: int)` | 1 todos terminais, 0 timeout |
| 969 | `task_promise()` | Identificador positivo |
| 970 | `task_resolve(handle: int, value: int)` | 1 mudou estado, 0 terminal |
| 971 | `task_set_worker_limit(limit: int)` | 1 sucesso |
| 972 | `task_active_workers()` | Threads vivas |
| 973 | `task_worker_limit()` | Limite atual |
| 974 | `task_live_count()` | Identificadores registrados |
| 975 | `task_reject(handle: int, code: int)` | 1 mudou estado, 0 terminal |

## Limites, cancelamento e erros

Cada execução possui até 64 identificadores registrados (tarefas + promessas) e 16 threads workers ativas, padrão 8. Workers são criados no envio, aguardados ao fechar ou recolhidos ao terminar. Saturação retorna -11 imediatamente: sem fila oculta ilimitada. Cada thread usa pilha solicitada de 256 KiB; workers nunca recebem ponteiros brutos nem acesso ao banco de bytes ativo. O hash copia a entrada (banco de no máximo 1 MiB) antes de enviar, portanto modificar/liberar Buffer original não muda resultado em progresso. Workers de timer dormem em variável de condição e acordam imediatamente com cancelamento; trabalhos de CPU verificam cancelamento a cada 4096 iterações. Cancelar altera estado terminal imediatamente; fechar também aguarda a thread. Sem matar à força, executar processos ou acessar memória compartilhada insegura.

| Erro | Significado |
| ---: | --- |
| -1 | Falha ao criar thread ou executar worker (panic do worker é rejeição) |
| -2 | Identificador desconhecido ou fechado |
| -3 | Timeout inválido (fora de 0..60000), intervalo, limite, código de rejeição ou overflow da soma |
| -7 | Operação inválida para identificador/estado (ex.: resolver worker ou reduzir abaixo de threads vivas) |
| -11 | Limite de identificadores/threads atingido |

Intervalos inválidos do banco causam trap antes do acesso. Todo timeout é 0..60000 ms; 0 é observação sem bloquear. Espera de promessa pode atingir timeout quando nenhum código a resolve. O runtime de tarefas nunca chama função de usuário; a biblioteca nativa [sync](concurrency.md) possui APIs separadas de workers nomeados onde há suporte.
