# Command e Child nativos (@process, @command)

[English](../en/native-process.md)

Uma API no estilo Rust para criar processos reais do sistema operacional. O mesmo código usa a VM, a VM verificada, JIT opcional, AOT nativo hospedado e Rust gerado. Os argumentos são enviados como argv, sem concatenação ou interpretação automática de shell, aspas, curingas e redirecionamentos.

```mikasa
import { Command } from @process
func main() {
    cmd = Command::new("git").arg("--version")
    child = cmd.output(5000)
    if child.valid() && child.status() == 0 {
        println(child.stdout())
    }
    if child.valid() { child.close() }
    cmd.close()
    return
}
```

Execute `mikasa run --services main.mika` no AOT nativo hospedado, `mikasa run --backend vm main.mika` na VM ou `mikasa run --backend rust main.mika` com Rust. O JIT opcional usa `--backend jit`. O AOT independente não fornece esse runtime de processos host.

## Argumentos, ambiente e stdin

```mikasa
import { Command } from @command
func main() {
    cmd = Command::new("git").arg("--version")
    cmd.env("GIT_OPTIONAL_LOCKS","0")
    cmd.current_dir(".")
    cmd.stdin("")
    result = cmd.output(5000)
    println(result.status())
    if result.valid() { result.close() }
    cmd.close()
    return
}
```

Cada arg é um argumento literal, inclusive com espaços ou metacaracteres. O ambiente pertence ao filho: env_clear remove variáveis herdadas e preserva overrides explícitos do builder. Informe um caminho literal ou nome de executável, procurado somente em entradas absolutas do PATH efetivo. No Windows são aceitos .exe/.com reais (nomes sem extensão podem ganhar esses sufixos); scripts .bat/.cmd não são executados implicitamente. No Unix o arquivo deve ser executável. Caminhos relativos explícitos são resolvidos no diretório do chamador antes de current_dir. Se remover ou limpar PATH, use caminho explícito ou configure PATH no builder.

## Ciclo de vida assíncrono

```mikasa
import { Command } from @process
func main() {
    cmd = Command::new("git").arg("--version")
    child = cmd.spawn(5000)
    if child.valid() {
        println(child.pid())
        status = child.wait(100)
        if !child.done() {
            child.kill()
            child.wait(3000)
        }
        println(child.status())
        child.close()
    }
    cmd.close()
    return
}
```

spawn cria o processo imediatamente e o monitora num worker host. Seu timeout obrigatório é prazo de vida: ao expirar, encerra e coleta o próprio filho direto. Um timeout menor de wait encerra apenas a espera, sem matar o processo. kill solicita cancelamento apenas do filho desse handle, não de PIDs arbitrários nem descendentes. close libera o handle e coleta seu filho em execução. output usa o mesmo engine, espera o término e retorna Child com saída capturada.

| Método Command | Resultado |
| --- | --- |
| `new(program)` (estático) | Builder independente. |
| `arg(value)` | Adiciona um argumento literal; retorna builder encadeável. |
| `current_dir(path)` | Diretório de trabalho do filho. |
| `env(key,value), env_remove(key), env_clear()` | Altera ambiente somente do filho. |
| `stdin(text), stdin_bytes(Vec<int>)` | Texto UTF-8 ou bytes 0–255, até 64 KiB; stdin fechado por padrão. |
| `valid(), status()` | Validade, 0 em sucesso; erro de mutação fica registrado. |
| `spawn(timeout_ms), output(timeout_ms)` | Processo monitorado ou captura concluída; 1–60000 ms. |
| `close()` | Libera builder, independentemente dos filhos. |

| Método Child | Resultado |
| --- | --- |
| `valid(), pid(), done()` | Validade, PID de exibição e estado concluído. |
| `status()` | Código de saída ou erro/status negativo; -7 pendente. |
| `wait(ms)` | Código de saída, erro negativo ou -8 timeout de espera (0–60000 ms); não cancela. |
| `kill()` | Solicita encerramento apenas do próprio filho direto. |
| `stdout_len(), stderr_len()` | Tamanho capturado em bytes após término. |
| `stdout(), stderr()` | Texto UTF-8 completo de até 64 KiB; vazio se indisponível, inválido ou maior. |
| `stdout_chunk(offset,count), stderr_chunk(offset,count)` | Vetor de bytes binários, até 64 KiB por bloco. |
| `close()` | Libera saída e coleta o filho. |

Códigos: -1 entrada inválida, -2 executável/caminho ausente, -3 permissão, -4 colisão de pasta de captura, -5 I/O/sistema, -6 handle inválido, -7 rodando, -8 timeout, -9 limite de capacidade/saída, -10 caminho de executável não UTF-8 e -256 sinal sem código numérico. Um código de saída normal (mesmo não zero) não é erro de lançamento. Consulte done() para distinguir timeout de espera de prazo de vida expirado.

Limites: 32 builders, 16 filhos, 256 argumentos e overrides, 64 KiB de metadados, 64 KiB de stdin, 8 MiB de saída total por filho. A saída fica em arquivos privados do host, com monitoramento de tamanho e leitura final limitada em memória; um produtor muito rápido pode exceder brevemente o limite em disco antes do encerramento. Descendentes que herdam handles estão fora do contrato de vida do filho direto. No Rust, handles pertencem à thread de criação; copiar um handle cria um alias do recurso. Execute somente executáveis confiáveis.

Não é uma sandbox nem shell. A API anterior de manifesto separado por NUL continua em [@io](native_services_io.md).

### Captura binária completa com limite explícito

`child.stdout_capture(limit)` e `child.stderr_capture(limit)` devolvem um
`ProcessCapture` independente do filho. O limite solicitado aceita de zero
até 8 MiB, respeitando o limite combinado existente de captura do processo.
`status` vale zero se a captura está disponível, −9 se exceder o limite,
ou outro código de erro; saída vazia válida não é confundida com falha.
Use `valid()`, `length()`, `bytes()` (cópia em Vec<int>) e `close()`.
O resultado sobrevive ao fechamento do filho, mas fechar a própria captura
invalida aliases. `child.running()` identifica um filho ativo e
`child.success()` exige término com código zero. Nenhum shell é adicionado.
