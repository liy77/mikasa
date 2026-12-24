# Sintaxe async nativa

O runtime nativo de tarefas do Astra inicia workers reais e limitados, sem transpilação do programa para Rust. A sintaxe faz **delegação de tarefas iniciadas imediatamente**, não compilação de corrotinas arbitrárias: ao chamar a forma suportada de `async func`, uma tarefa independente começa e seu handle é retornado. Várias chamadas podem se sobrepor antes de qualquer await.

```mika
import { Task, TaskResult, await_task } from @async

async func TaskResult delay(ms: int, value: int) {
    return await Task::sleep(ms,value)
}

func main() {
    first = delay(500,11)
    second = delay(500,22)
    a = await first
    b = second.await
    println(a.status == 1 && a.value == 11)
    println(b.status == 1 && b.value == 22)
    first.close()
    second.close()
}
```

`await task` e `task.await` avaliam a expressão Task uma única vez e fazem a mesma operação verificada de `await_task(task)` / `task.wait(60000)`. Retornam `TaskResult { status: int, value: int }`, não apenas o inteiro obtido. A thread atual aguarda; os outros workers continuam de forma independente. Para outro prazo, use `task.wait(timeout_ms)`. Status `0` significa pendente/tempo esgotado, `1` concluído, `2` cancelado, `3` rejeitado (erro negativo da aplicação em `value`); status negativo representa handle inválido ou erro do runtime. Após tempo esgotado, é possível aguardar de novo. Sempre feche os handles depois do uso. Promessas expõem uma Task através de `.task()`.

A forma nativa de `async func` aceita somente função de nível superior, não genérica, com retorno declarado `TaskResult` e um único `return await Task::sleep(...)`, `Task::sum(...)` ou `Task::hash(...)` (também aceita await pós-fixo). Os argumentos do construtor podem ser parâmetros, literais inteiros ou aritmética escalar pura; chamadas arbitrárias, instruções adicionais, closures, métodos async, suspensão/retomada de corrotinas arbitrárias e main async não são suportados. O compilador altera o tipo de retorno real para `Task` e encaminha o construtor sem esperar, preservando a sobreposição real das tarefas. Para composição mais elaborada, use fábricas explícitas de `Task` ou `Task::all`/`Task::race`. O `await` em declarações verificadas de capacidades é rejeitado de forma conservadora até que o verificador suporte seus efeitos. O backend Tokio que transpila para Rust é um modelo separado; estes handles Task nativos não são futures do Rust.

Veja o [exemplo testado de sobreposição, rejeição e cancelamento](https://github.com/liy77/mikasa/blob/main/examples/native/task_await_syntax.mika).

[English](../en/native-async-syntax.md)
