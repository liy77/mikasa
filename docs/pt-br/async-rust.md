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
