# Integração com JavaScript

[English](../en/native-js.md)

Importe a integração com Node.js usando `@js`. O mesmo código Mikasa funciona na
VM Astra, VM verificada, AOT de código nativo com serviços e transpiler Rust.
O JavaScript roda no Node.js real, instalado separadamente; não se trata de uma
engine JavaScript embutida, sandbox ou conversão para Rust.

## Primeiros passos

Informe o **caminho absoluto do executável Node.js instalado**. No Windows use
um caminho com unidade, como `C:/Program Files/nodejs/node.exe`; em Unix use um
caminho absoluto como `/usr/bin/node`. A biblioteca não procura o executável no
PATH. Você pode criar várias instâncias independentes e fechá-las ao terminar.

```mikasa
import { JavaScript, JsResult } from @js

func main() {
    js = JavaScript::withExecutable("/usr/bin/node")
    result = js.evalJson(
        "({ total: input.price * input.quantity })",
        "{\"price\":15,\"quantity\":3}",
        5000
    )
    if result.valid() && result.status() == 0 && result.stdoutTextStatus() == 0 {
        println(result.stdoutText()) // {"total":45}
    } else {
        println(result.status())
    }
    result.close()
    js.close()
}
```

Execute o mesmo programa com o backend escolhido:

```sh
mikasa run --services main.mika
mikasa run --backend vm main.mika
mikasa run --backend vm --owned main.mika
mikasa run --backend rust main.mika
```

O caminho nativo utiliza o serviço Process verificado. Executáveis PE/ELF
isolados não executam o serviço sem seu host. O JIT opcional também pode usar
serviços de host onde habilitado. O Node precisa estar instalado no sistema
host que executa o subprocesso, não necessariamente dentro do guest.

## API da classe

| Método | Comportamento |
| --- | --- |
| `JavaScript::withExecutable(path)` | Cria a configuração de runtime. Exige caminho absoluto e valida comprimento e sintaxe. |
| `valid()` | Configuração válida e aberta (não verifica existência do arquivo). |
| `eval(script, timeoutMs)` | Executa um programa JavaScript CommonJS confiável com stdin vazio. |
| `evalWithArg(script, arg, timeoutMs)` | Executa com um argumento opaco, disponível em `process.argv[1]`. |
| `runFile(path, arg, timeoutMs)` | Executa um arquivo .js, .cjs ou .mjs confiável, com argumento opaco em `process.argv[2]`. |
| `evalJson(expression, inputJson, timeoutMs)` | Analisa JSON vindo de stdin na variável `input`, avalia a expressão confiável e serializa o resultado para stdout. |
| `evalBytes(script, bytes, timeoutMs)` | Envia um vetor de bytes (0..255) para stdin. |
| `close()` | Libera a configuração. Retorna 0 em caso de sucesso. |

Um programa ou expressão JavaScript é **código executável**, não dados. Use
somente código confiável. Os dados JSON e binários passam por stdin e nunca
são concatenados ao código. Os argumentos de subprocesso são separados;
nenhum shell os interpreta. Caminhos explícitos podem conter espaços, e
opções após o script não se tornam flags do Node.

```mikasa
import { JavaScript, JsResult } from @js

func main() {
    js = JavaScript::withExecutable("/usr/bin/node")
    result = js.evalBytes(
        "process.stdout.write(require('node:fs').readFileSync(0))",
        [0, 255, 42],
        5000
    )
    if result.valid() && result.status() == 0 {
        bytes = result.stdoutBytes(0, 3).unwrap()
        println(bytes[1]) // 255
    }
    result.close()
    js.close()
}
```

## API do resultado

Cada execução cria um `JsResult` concluído. Um identificador positivo significa
que o processo terminou; um código de saída diferente de zero ainda é uma
execução concluída. Use `valid()` e `status()` em conjunto.

| Método | Comportamento |
| --- | --- |
| `valid()` | Verdadeiro se o resultado está aberto e o processo concluiu. |
| `status()` | Código de saída, erro negativo do host ou -256 para término sem código normal. |
| `stdoutLen()`, `stderrLen()` | Quantidade de bytes capturados ou erro negativo. |
| `stdoutText()`, `stderrText()` | Texto UTF-8 exato com até 32.768 bytes; vazio se inválido ou indisponível. |
| `stdoutTextStatus()`, `stderrTextStatus()` | 0 para texto válido, -9 para limite de tamanho, -10 para UTF-8 inválido; demais erros negativos conforme o caso. |
| `stdoutBytes(offset,max)`, `stderrBytes(offset,max)` | `Result<Vec<int>,str>`; trecho binário com até 32.768 bytes por leitura. |
| `close()` | Libera as saídas capturadas. Retorna 0 em caso de sucesso. |

Para dados binários ou textos maiores, leia blocos com a API de bytes.
Intervalos inválidos retornam erro de Result. Confira o status textual para distinguir texto vazio de conteúdo indisponível, grande demais ou UTF-8 inválido; o texto nunca é truncado ou decodificado com perdas.

Códigos comuns: -1 (entrada inválida), -2 (arquivo inexistente), -3 (permissão
negada), -5 (erro de I/O), -7 (identificador fechado/inválido), -8 (timeout),
-9 (limite de recursos) e -10 (codificação). Outras condições de erro do
sistema são expostas pelo serviço Process. O timeout termina e aguarda o
subprocesso direto; não cria sandbox nem controla todos os processos
descendentes que um script confiável pode criar.

Limites: 1..60.000 ms por execução, caminho do executável até 4.096 bytes,
script e argumento até 32.768 bytes (expressão JSON até 32.000 bytes), manifesto
de argumentos e stdin até 65.536 bytes. O serviço Process captura até 8 MiB
de stdout/stderr combinados por execução e limita capturas abertas no Astra.
Caminhos e argumentos não aceitam bytes NUL. Texto UTF-8 e conteúdo binário
permanecem separados.

