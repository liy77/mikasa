# Async / await, tarefas e promises (@async)

[English](../en/native_services_tasks.md)

Use `async func`, `await` e as classes `Task` e `Promise` da biblioteca `@async`. O mesmo código Mikasa roda no Astra e no backend Rust; não é necessário importar Tokio nem trocar a sintaxe. `@task` e `@tasks` são aliases da mesma biblioteca.

## Começando

As tarefas começam imediatamente. Crie várias antes de aguardar para que executem em paralelo. A função `async func TaskResult` no exemplo delega a tarefa sem esperar; `await tarefa` e `tarefa.await` retornam `TaskResult` com estado e valor. Não é necessário importar `await_task`.

```mika
// Real tasks start immediately, so both timer workers can be pending together.
import { Task, TaskResult, Promise } from @async

async func TaskResult timer(ms: int, value: int) {
    return await Task::sleep(ms,value)
}

async func main() {
    Task::set_worker_limit(2)
    first = timer(500,11)
    second = timer(500,22)
    println(first.status() == 0 && second.status() == 0 && Task::active_workers() == 2)
    a = await first
    b = second.await
    println(a.status == 1 && a.value == 11)
    println(b.status == 1 && b.value == 22)
    first.close()
    second.close()
    promise = Promise::pending()
    promise.reject(-77)
    failed = await promise.task()
    println(failed.status == 3 && failed.value == -77)
    promise.close()
    cancelled = timer(5000,33)
    cancelled.cancel()
    result = cancelled.await
    println(result.status == 2)
    cancelled.close()
    println(Task::live_count() == 0)
}
```

O exemplo completo acima é usado nos testes das VMs, JIT, AOT com serviços e transpiler Rust. Execute o mesmo arquivo em cada backend:

```sh
mikasa run --backend vm examples/native/task_await_syntax.mika
astra run --owned examples/native/task_await_syntax.mika
mikasa run --backend jit examples/native/task_await_syntax.mika
mikasa run --services examples/native/task_await_syntax.mika
mikasa build --backend rust examples/native/task_await_syntax.mika
```

A execução imprime `true` seis vezes. `mikasa build --backend rust` gera a versão Rust com as dependências necessárias; execute o projeto gerado com Cargo. Astra usa workers do sistema operacional; o backend Rust usa Tokio automaticamente. No AOT x86-64 PE/ELF, o código de máquina acessa o host de serviços nativos. No ELF via WSL, os workers são do host Windows.

## Compatibilidade e limites

O subconjunto portátil atual permite `async func main()`, tarefas iniciadas imediatamente, `async func TaskResult` com um único `return await Task::sleep(...)`, `Task::sum(...)` ou `Task::hash(...)`, `await`, `.await`, cancelamento, `all`, `race`, promessas e gerenciamento de capacidade. Em Astra, aguardar ocupa a thread atual, mas os outros workers continuam; no Rust, o await de Task é assíncrono. O prazo padrão do await é 60 segundos; use `wait(ms)` para ajustar a espera bloqueante. O hash usa `Buffer` no Astra e bytes/texto no Rust; esse tipo de entrada ainda não tem paridade. Blocos async arbitrários, métodos async, funções assíncronas genéricas, callbacks e goroutines arbitrárias ainda precisam de suporte no Astra. O backend Rust já consegue usar futures gerais, mas isso não altera o contrato portátil. Consulte [threads e sincronização](concurrency.md) para workers nomeados e suas restrições.

## Objetos Task

| Método | Descrição |
| --- | --- |
| `Task::sleep(ms: int, value: int) -> Task` | Envia timer sem bloquear (0..60000 ms), retorna valor fornecido ao concluir |
| `Task::sum(first: int, last: int) -> Task` | Soma inteira inclusiva, até 10.000.000 itens; rejeita overflow com -3 |
| `Task::hash(data: Buffer) -> Task` | Hash FNV-1a de 64 bits de cópia dos bytes (Astra: Buffer; Rust: bytes ou texto), retorna padrão de bits em i64 com sinal; não criptográfico |
| `Task::race(first: Task, second: Task, timeout_ms: int) -> int` | 1 ou 2 para entrada terminal observada, 0 timeout; empate escolhe menor índice |
| `Task::all(first: Task, second: Task, timeout_ms: int) -> int` | 1 se ambas terminais, 0 timeout; cancelamento e rejeição também são terminais |
| `Task::set_worker_limit(limit: int) -> int` | 1 no sucesso, limite 1..16; -7 ao reduzir abaixo da quantidade atual de jobs ativos |
| `Task::worker_limit() -> int` | Limite atual de jobs ativos, padrão 8 |
| `Task::active_workers() -> int` | Jobs de fundo ainda ativos, não quantidade de identificadores |
| `Task::live_count() -> int` | Identificadores registrados, inclusive tarefas terminais e promessas pendentes |
| `status() -> int` | Estado da tarefa (veja tabela) ou erro |
| `valid() -> bool` | True para identificador registrado, mesmo terminal |
| `wait(timeout_ms: int) -> TaskResult` | Aguarda até terminar ou timeout; resultado traz estado e valor inteiro |
| `cancel() -> int` | 1 se mudou de pendente para cancelada; 0 se já terminal |
| `close() -> int` | 1: cancela quando pendente, aguarda o job parar e libera identificador |
| `await_task(task: Task) -> TaskResult` | Espera verificada com prazo limitado de 60000 ms |

`TaskResult { status: int, value: int }` utiliza:

| Status | Valor |
| ---: | --- |
| 0 | Pendente ou timeout; valor 0 |
| 1 | Concluída; valor inteiro exato |
| 2 | Cancelada; valor 0 |
| 3 | Rejeitada; código de erro negativo em value |
| Negativo | Erro de entrada, identificador ou recurso; valor 0 |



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

## API bruta e ABI de descritores (Astra)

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
| 972 | `task_active_workers()` | Jobs ativos |
| 973 | `task_worker_limit()` | Limite atual |
| 974 | `task_live_count()` | Identificadores registrados |
| 975 | `task_reject(handle: int, code: int)` | 1 mudou estado, 0 terminal |

## Limites, cancelamento e erros

Cada execução possui até 64 identificadores registrados (tarefas + promessas) e 16 jobs ativos, padrão 8. Os detalhes de threads a seguir referem-se ao Astra. Os jobs rodam em um conjunto de threads reutilizadas. Uma nova thread só é criada quando todas estão ocupadas, e um job admitido nunca espera atrás de outro. O job libera sua vaga quando o resultado é publicado. Saturação retorna -11 imediatamente: sem fila oculta ilimitada. Cada thread usa pilha solicitada de 256 KiB; workers nunca recebem ponteiros brutos nem acesso ao banco de bytes ativo. O hash copia a entrada (intervalo ativo verificado do banco) antes de enviar, portanto modificar/liberar Buffer original não muda resultado em progresso. Workers de timer dormem em variável de condição e acordam imediatamente com cancelamento; trabalhos de CPU verificam cancelamento a cada 4096 iterações. Cancelar altera estado terminal imediatamente; fechar também aguarda o job parar. Sem matar à força, executar processos ou acessar memória compartilhada insegura.

| Erro | Significado |
| ---: | --- |
| -1 | Falha ao criar thread ou executar worker (panic do worker é rejeição) |
| -2 | Identificador desconhecido ou fechado |
| -3 | Timeout inválido (fora de 0..60000), intervalo, limite, código de rejeição ou overflow da soma |
| -7 | Operação inválida para identificador/estado (ex.: resolver worker ou reduzir abaixo dos jobs ativos) |
| -11 | Limite de identificadores/threads atingido |

Intervalos inválidos do banco causam trap antes do acesso. Todo timeout é 0..60000 ms; 0 é observação sem bloquear. Espera de promessa pode atingir timeout quando nenhum código a resolve. O runtime de tarefas nunca chama função de usuário; a biblioteca nativa [sync](concurrency.md) possui APIs separadas de workers nomeados onde há suporte.

### Esperar grupos de tarefas

`Task::race_many([a.id(),b.id(),c.id()], timeout_ms)` aceita de 1 a 64 IDs de Task ou Promise convertida com `task()`. Retorna o índice de 1 a N do primeiro estado terminal observado na ordem da lista, 0 em timeout, ou código negativo de erro. `Task::all_many(ids, timeout_ms)` retorna 1 quando todos estão terminais (incluindo cancelamento/rejeição), 0 em timeout. Todos os IDs são verificados antes de selecionar um resultado. IDs são aliases, não propriedade: não há cancelamento ou fechamento implícito. [Exemplo](../../examples/native/task_groups.mika).

Em x86-64, o AOT hospedado também aceita texto em `Task::hash`, `wait_async(ms)` e um bloco em `spawn` que dorme e depois conclui uma promise. O `async` independente, sem `@async`, está descrito em [cobertura AOT](aot-stdlib-coverage.md).
