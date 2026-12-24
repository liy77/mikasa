# Async / await — Rust e Tokio

[English](../en/async-rust.md)

O backend Rust do Mikasa compila funções assíncronas para futures reais do
Rust e as executa no runtime multithread do Tokio. Não as transforma em
threads bloqueantes nem exige uma entrada Rust escrita à mão. Um programa
assíncrono recebe automaticamente a dependência Cargo do Tokio (com runtime,
macros, timers, sync, rede, filesystem e I/O) e uma única entrada de runtime.
Programas síncronos que não usam async não recebem essa dependência.

Este guia descreve o **backend Rust**. Astra VM, JIT e compilador nativo
possuem suporte a async e restrições próprios.

## Declare uma future e aguarde seu resultado

Uma função assíncrona começa com `async func`; seu tipo de retorno é o valor
produzido ao aguardar a future. Chamar a função constrói uma future, que só
executa quando é consultada pelo runtime, como no Rust.

```mika
async func int calculate(n: int) {
    await sleep(20)
    return n * 2
}

async func main() {
    result = await calculate(21)
    println!("${result}")

    other = calculate(10).await
    println!("${other}")
}
```

É possível usar tanto `await expressão` quanto `expressão.await`.
O await prefixado abrange a future e suas chamadas, caminhos de namespace,
índices e acesso a membros; a aritmética seguinte fica fora da future.
Para acessar uma propriedade ou método no **resultado** aguardado,
use parênteses: `(await request()).unwrap()` ou `request().await.unwrap()`.
Um bloco `async { ... }` ou `async move { ... }` também constrói uma future.
Prefira `return` explícito quando um bloco async precisa produzir um valor.

Use `async func int main()` para retornar o código de saída. Instruções
assíncronas no nível superior podem usar a entrada implícita; não combine
uma main própria com instruções executáveis no nível superior. Uma função
síncrona normal não pode aguardar uma future do Rust; marque-a como async.

## Operações do runtime

Os seguintes nomes livres são operações assíncronas implícitas. Qualifique
funções ou métodos próprios quando tiverem o mesmo nome.

| Mikasa | Comportamento |
| --- | --- |
| `sleep(ms)` / `await sleep(ms)` | Suspende até expirar o timer do Tokio. |
| `yield_now()` / `await yield_now()` | Cede a execução ao escalonador sem bloquear uma thread. |
| `spawn(future)` | Agenda uma tarefa e retorna um join handle do Tokio. |
| `spawn({ ... })` | Agenda um bloco async move. |
| `timeout(ms, future)` | Aguarda uma future com prazo; retorna um `Result` do Rust. |
| `join!(a, b, ...)` | Consulta futures concorrentemente na tarefa e retorna os valores em uma tupla. |
| `select!(...)` | Macro select do Tokio; consulta as alternativas e conclui a selecionada. Use os parênteses do exemplo. |

As formas históricas sem await de sleep, yield e timeout aguardam
implicitamente. O await prefixado explícito ou o `.await` diretamente
nessas mesmas chamadas também aguarda apenas uma vez. Os milissegundos
são convertidos para `u64` com verificação; valores negativos ou fora do
intervalo são rejeitados em execução, em vez de virar um atraso enorme.

Tarefas agendadas com spawn precisam satisfazer os requisitos
`Send + 'static` do Rust. Aguardar o join handle retorna um `Result`,
não apenas o valor da tarefa; cancelamento ou panic são erros. Quando
um timeout expira, a future interna é descartada; se for um join handle,
descartá-lo não cancela a tarefa agendada. Use a API de abort do handle
do Tokio quando precisar cancelar a tarefa. Funções síncronas intensivas
em CPU, chamadas de arquivos e outras APIs bloqueantes não se tornam
assíncronas automaticamente.

## Tarefas realmente concorrentes

O exemplo abaixo usa uma barreira para verificar concorrência de verdade.
Cada worker precisa aguardar o outro, portanto a execução sequencial não
consegue passar. O prazo de cinco segundos limita o teste.

```mika
async func int worker(gate: &tokio::sync::Barrier, n: int) {
    await gate.wait()
    await sleep(5)
    return n
}

async func int delayed(ms: int, value: int) {
    await sleep(ms)
    return value
}

async func int main() {
    gate = tokio::sync::Barrier::new(2)
    result = timeout(5000, async {
        (left, right) = join!(worker(&gate, 20), worker(&gate, 22))
        return left + right
    })
    if result.unwrap() != 42 { return 1 }

    task = spawn({
        value = 40
        await yield_now()
        await sleep(5)
        return value + 2
    })
    answer = (await task).unwrap()
    if answer != 42 { return 2 }

    winner = select!(
        first = delayed(0, 42) => first,
        second = delayed(30000, 0) => second,
    )
    if winner != 42 { return 3 }

    await sleep(0)
    sleep(0).await
    println!("async Tokio: 42")
    return 0
}
```

Compile o exemplo pelo backend Rust:

```sh
mikasa build examples/mikasa/async_tokio_concurrent.mika
cd dist/rust
cargo run
```

Saída esperada: `async Tokio: 42`. O Tokio é incluído no manifesto gerado;
uma versão/origem escolhida pelo usuário é mantida e as funcionalidades
necessárias são habilitadas. O Cargo precisa ter acesso a uma dependência
compatível do Tokio. Este exemplo é específico para Rust porque usa
diretamente uma barreira do Tokio.

## Classes Task e Promise

Importe `Task`, `TaskResult`, `Promise` e `await_task` de `@async`
(também `@task` ou `@tasks`). O backend Rust inclui uma crate local
`mikasa_native_tasks` usando um pool real de runtime e timers Tokio.
A interface escalar de tarefas é compartilhada com Astra; Task ou
Promise é um handle local do processo que pode ser copiado, não uma
propriedade exclusiva. Fechar invalida todos os aliases. Feche os
handles quando terminar de utilizá-los.

| Método | Comportamento |
| --- | --- |
| `Task::sleep(ms,value)` | Agenda um timer que produz um inteiro. |
| `Task::sum(first,last)` | Soma inclusiva verificada (máximo de 10 milhões de itens). |
| `Task::hash(data)` | Hash FNV-1a de 64 bits com sinal de uma cópia dos dados. Rust aceita slices, vetores de bytes ou texto UTF-8, até 16 MiB. Astra aceita sua classe Buffer. |
| `Task::race(first,second,ms)` | Aguarda a primeira tarefa terminal observada; retorna 1 ou 2, 0 no prazo. |
| `Task::all(first,second,ms)` | Aguarda ambas as tarefas terminais; retorna 1, ou 0 no prazo. |
| `Task::setWorkerLimit(n)` | Limite de 1–16 jobs ativos (padrão 8); 1 no sucesso, -7 se inferior ao total ativo. |
| `Task::activeWorkers()`, `workerLimit()`, `liveCount()` | Jobs ativos, limite atual e handles vivos. |
| `Promise::pending()` | Cria promise de resolução manual, sem worker. |
| `promise.task()` | Copia um alias Task apontando para a mesma promise. |
| `promise.resolve(value)`, `promise.reject(code)` | Finaliza uma vez (código de rejeição negativo); 1 se alterou, 0 se terminal. |
| `task.status()`, `promise.status()` | 0 pendente, 1 concluída, 2 cancelada, 3 rejeitada; erros negativos. |
| `task.valid()`, `promise.valid()` | Verifica se o handle existe. |
| `task.wait(ms)`, `promise.wait(ms)` | Espera bloqueante portátil; retorna TaskResult. |
| `await_task(task)` | Espera bloqueante portátil de até 60 segundos. |
| `task.cancel()`, `promise.cancel()` | Cancela se pendente; 1 mudou, 0 já terminal. |
| `task.close()`, `promise.close()` | Cancela se necessário e invalida aliases; retorna 1 ou erro negativo. |
| `await task`, `task.await`, `await task.waitAsync(ms)` | Await não bloqueante em Rust por notificações Tokio. `waitAsync` é específico de Rust; o await direto tem prazo de 60 s. |

`TaskResult` contém os campos inteiros `status` e `value`. Uma tarefa
resolvida tem status 1 e seu resultado; uma rejeitada tem status 3 e
o código negativo de rejeição. Pendência/prazo, cancelamento e handle
inválido têm valor 0. Códigos negativos: -1 falha de runtime/worker,
-2 handle invalidado, -3 argumento inválido, -7 estado incorreto,
-11 limite de recursos. Máximo de 64 handles vivos; atrasos e prazos
de 0–60.000 ms. Overflow em soma rejeita com -3. O pool Tokio usa duas
threads de background; o limite de jobs ativos é um limite de
recursos separado, não o número de threads.

Em código async Rust novo, prefira await a wait/race/all bloqueantes,
especialmente quando uma promise será resolvida no mesmo executor
Tokio. Use `join!` e `select!` com futures reais ou blocos async para
compor sem bloquear. Fechar worker cancelado aguarda apenas até o
cancelamento de seu timer ou trecho limitado de processamento.
São operações escalares; esta camada Task/Promise compartilhada não
fornece callbacks nativos arbitrários nem tipos de retorno genéricos.
Para futures genéricas em Rust, use funções async normais e spawn/join
do Tokio.

O exemplo Rust abaixo usa uma promise real resolvida por uma tarefa
separada, além de cancelamento, race/all e resultados assíncronos.

```mika
import { Task, Promise, await_task } from @async

async func int main() {
    if Task::setWorkerLimit(2) != 1 { return 1 }
    slow = Task::sleep(30000, 9)
    fast = Task::sleep(10, 42)
    extra = Task::sleep(1, 0)
    if extra.status() != -11 { return 2 }
    if Task::race(slow, fast, 5000) != 2 { return 3 }
    done = await fast
    if done.status != 1 || done.value != 42 { return 4 }
    if await_task(fast).value != 42 { return 16 }
    if slow.cancel() != 1 { return 5 }
    if Task::all(slow, fast, 5000) != 1 { return 6 }
    if slow.close() != 1 || fast.close() != 1 { return 7 }

    p = Promise::pending()
    alias = p.task()
    if p.wait(0).status != 0 || p.reject(0) != -3 { return 17 }
    job = spawn({
        await sleep(10)
        return p.resolve(81)
    })
    result = await alias
    if result.status != 1 || result.value != 81 { return 8 }
    resolved = (await job).unwrap()
    if resolved != 1 || p.resolve(0) != 0 { return 9 }
    if p.close() != 1 || alias.status() != -2 { return 10 }

    rejected = Promise::pending()
    if rejected.reject(-71) != 1 { return 11 }
    failure = await rejected.task()
    if failure.status != 3 || failure.value != -71 { return 12 }
    rejected.close()

    work = Task::sum(1, 100)
    total = await work
    if total.value != 5050 || total.status != 1 { return 13 }
    work.close()

    hash = Task::hash("abc")
    hashed = await hash.waitAsync(5000)
    if hashed.status != 1 || hashed.value != -1792535898324117685 { return 14 }
    hash.close()
    if Task::activeWorkers() != 0 || Task::liveCount() != 0 { return 15 }
    println!("Tokio Task and Promise: 42")
    return 0
}
```
