# JavaScript, TypeScript e módulos nativos Node-API

[English](../en/native-js.md)

Use `@js` para executar JavaScript/TypeScript confiável em Node.js, Bun ou Deno
instalados, ou carregar um módulo local uma vez e chamar seus exports repetidas
vezes. A mesma API Mikasa funciona na VM, VM verificada, AOT nativo com serviços,
JIT opcional e transpiler Rust. A engine JavaScript roda em um subprocesso real:
a fronteira é IPC/JSON com tipos verificados, não uma engine JS embutida nem
uma ABI de ponteiros compartilhados.

## Escolha o runtime

<!-- js-runtime-tabs:start -->
### Node.js

Salve como `node-example.cjs`:

```javascript
const total = 20 + 22;
console.log(`Node.js ${process.versions.node}`);
console.log(total);
```

No mesmo diretório, salve como `main.mika`:

```mikasa
import { JavaScript } from @js

func main() {
    js = JavaScript::withExecutable("node")
    if !js.valid() {
        println(js.status())
        return
    }
    result = js.runFile("node-example.cjs", "", 5000)
    if result.valid() && result.status() == 0 {
        println(result.stdoutText())
    } else {
        println(result.status())
        println(result.stderrText())
    }
    result.close()
    js.close()
    return
}
```

A primeira linha mostra a versão real de Node.js, seguida de `42`.

### Bun

Salve como `bun-example.ts`:

```typescript
const total: number = 20 + 22;
console.log(`Bun ${Bun.version}`);
console.log(total);
```

No mesmo diretório, salve como `main.mika`:

```mikasa
import { JavaScript } from @js

func main() {
    js = JavaScript::withExecutable("bun")
    if !js.valid() {
        println(js.status())
        return
    }
    result = js.runFile("bun-example.ts", "", 5000)
    if result.valid() && result.status() == 0 {
        println(result.stdoutText())
    } else {
        println(result.status())
        println(result.stderrText())
    }
    result.close()
    js.close()
    return
}
```

A primeira linha mostra a versão real de Bun, seguida de `42`.

### Deno

Salve como `deno-example.ts`:

```typescript
const total: number = 20 + 22;
console.log(`Deno ${Deno.version.deno}`);
console.log(total);
```

No mesmo diretório, salve como `main.mika`:

```mikasa
import { JavaScript } from @js

func main() {
    js = JavaScript::withExecutable("deno")
    if !js.valid() {
        println(js.status())
        return
    }
    result = js.runFile("deno-example.ts", "", 5000)
    if result.valid() && result.status() == 0 {
        println(result.stdoutText())
    } else {
        println(result.status())
        println(result.stderrText())
    }
    result.close()
    js.close()
    return
}
```

A primeira linha mostra a versão real de Deno, seguida de `42`.

<!-- js-runtime-tabs:end -->

Use `runtimeName()` e `executablePath()` para consultar a engine e o executável resolvido.


Os três nomes são procurados nas entradas absolutas do PATH: sem shell, aliases
de terminal, busca automática no diretório atual, instalação ou download de
executáveis. No Windows são aceitos executáveis .exe reais, não arquivos batch.
Também é possível passar um caminho absoluto com nome reconhecido ou usar
`JavaScript::withRuntime("node", "/caminho/executavel-renomeado")` para informar
a engine. `valid()` verifica o executável; runtime ausente retorna -2.

```sh
mikasa run --services main.mika
mikasa run --backend vm main.mika
mikasa run --backend vm --owned main.mika
mikasa run --backend rust main.mika
```

O caminho nativo utiliza código de máquina AOT verificado e o host de serviços.
Um PE/ELF isolado não executa o serviço sozinho.

## Importação de módulos e estado persistente

```js
// counter.js (CommonJS)
let count = 0;
module.exports = {
  increment(n) { count += n; return count; },
  current() { return count; },
  async double(n) { return n * 2; }
};
```

```mikasa
import { require as JsRequire, JsModule, JsValue } from @js

func main() {
    module = JsRequire("counter.js")
    if !module.valid() {
        println(module.status())
        println(module.error())
        return
    }
    first = module.callInt("increment", "[40]", 5000)
    second = module.callInt("increment", "[2]", 5000)
    if first.valid() && second.valid() {
        println(first.asInt().unwrap()) // 40
        println(second.asInt().unwrap()) // 42
    }
    first.close()
    second.close()
    module.close()
    return
}
```

`require(path)` escolhe o primeiro runtime instalado na ordem Node → Bun →
Deno para JavaScript e Bun → Deno → Node para TypeScript. Não tenta executar
novamente o módulo com outra engine após uma falha. Use
`requireWithTimeout(path, timeoutMs)` ou `runtime.require(path, timeoutMs)` para
ajustar o prazo de inicialização ou escolher a engine. Cada require cria uma
sessão persistente e independente: o estado dos exports é preservado durante
múltiplas chamadas na mesma sessão.

Use exports normais em módulos ESM e TypeScript:

```typescript
// calc.ts
export function multiply(a: number, b: number): number {
  return a * b;
}
export default (name: string) => "Hello " + name;
```

```mikasa
import { require as JsRequire } from @js

func main() {
    mod = JsRequire("calc.ts")
    answer = mod.callInt("multiply", "[6,7]", 5000)
    if answer.valid() { println(answer.asInt().unwrap()) }
    greeting = mod.callString("default", "[\"Mikasa\"]", 5000)
    if greeting.valid() { println(greeting.asString()) }
    answer.close()
    greeting.close()
    mod.close()
    return
}
```

Módulos CommonJS, ESM, JSON e TypeScript seguem o runtime selecionado. Bun e
Deno implementam TypeScript diretamente; Node exige versão e sintaxe suportadas
pelo type stripping nativo (Node 22+ moderno, sintaxe de tipos apagável). Use Bun ou Deno para transformações TypeScript além do type stripping do Node. O require do Mikasa aguarda a inicialização do módulo, incluindo top-level await em ESM; não é a ABI síncrona do require do Node. ESM usa import quando a engine não consegue usar require, sem repetir exceções da aplicação. Caminhos podem conter espaços;
caminhos relativos são resolvidos a partir do diretório de trabalho do host, incluindo o diretório original do projeto quando Mikasa executa Rust gerado via Cargo.
Não há instalação implícita de dependências: Bun usa instalação automática
desabilitada, e Deno usa resolução cached-only/no-remote. Use dependências
locais confiáveis.

## API de módulo, semelhante a FFI

| Método | Comportamento |
| --- | --- |
| `valid()`, `status()`, `error()`, `runtimeName()` | Disponibilidade, status, erro e engine. |
| `call(name,argsJson,timeoutMs)` | Invoca função exportada; argumentos são um array JSON. Aguarda promises. |
| `callInt(name,argsJson,timeoutMs)` | Exige inteiro JS seguro ou BigInt representável em i64. |
| `callNumber(name,argsJson,timeoutMs)` | Exige Number JS finito. |
| `callBool(name,argsJson,timeoutMs)` | Exige booleano. |
| `callString(name,argsJson,timeoutMs)` | Exige string. |
| `get(name,timeoutMs)` | Lê export próprio, incluindo `default`. |
| `exports(timeoutMs)` | Array JSON de nomes e tipos; identifica getters sem invocá-los. |
| `setJson(name,valueJson,timeoutMs)` | Altera export CommonJS existente que aceita escrita; exports ESM são somente leitura. |
| `close()` | Fecha a sessão e o subprocesso direto. |

Cada chamada retorna um `JsValue`. Consulte `valid()/status()/error()` antes
de usar o resultado. A conferência do tipo ocorre sobre o valor **retornado**:
uma função JS pode alterar estado antes de retornar um resultado incompatível.

| Método do valor | Comportamento |
| --- | --- |
| `status()`, `valid()`, `error()` | 0 em caso de sucesso, erro negativo ou diagnóstico de exceção. |
| `kind()` | 0 undefined, 1 null, 2 bool, 3 inteiro seguro, 4 número finito, 5 string, 6 array, 7 objeto, 8 BigInt, 9 Uint8Array/Buffer. |
| `asInt()` | `Result<int,str>`, i64 verificado de Number seguro ou BigInt representável. |
| `asBool()` | `Result<bool,str>`, booleano verificado. |
| `asFloat()` | f64 se numérico; NaN se não for um número. |
| `asString()` | String ou texto decimal de BigInt; vazio para outros tipos. |
| `json()` | JSON serializado; BigInt é string decimal, undefined é null com kind 0 e Uint8Array/Buffer de topo é array de bytes. |
| `close()` | Libera o identificador do valor capturado. |

JSON é a fronteira portátil. Funções, symbols, ciclos, valores aninhados sem
suporte e números não finitos retornam erro, em vez de conversão silenciosa.
Não há ponteiros FFI implícitos ou valores arbitrários da VM. Guarde o retorno
em variável local antes de selecionar o método tipado.

## Módulos nativos Node-API reais

O runtime Node instalado pode carregar um addon compilado `.node` por seu loader
nativo normal. Bun também carrega addons Node-API compatíveis. A compatibilidade
depende do engine e ABI do addon; em Deno ela depende das permissões e
compatibilidade do runtime, e não é garantida pela integração.

```mikasa
import { JavaScript } from @js

func main() {
    js = JavaScript::withExecutable("node")
    addon = js.require("/absolute/path/my_addon.node", 5000)
    if addon.valid() {
        value = addon.callInt("add", "[20,22]", 5000)
        if value.valid() { println(value.asInt().unwrap()) }
        value.close()
    }
    addon.close()
    js.close()
    return
}
```

O addon usa a implementação Node-API real do runtime. Mikasa não reimplementa
`napi_env`, não expõe ponteiros da memória do addon e não fornece uma ABI N-API
binária dentro do guest Astra. Os valores atravessam a fronteira IPC/JSON
verificada. O addon é código de máquina confiável executado com os privilégios
do subprocesso.

## Exporte funções Mikasa para JavaScript (addon Node-API real)

O caminho inverso é um addon nativo: escreva a função em Mikasa e carregue
o mesmo módulo no JavaScript ou TypeScript, pelo Node, Bun ou um runtime Deno
compatível. Salve como `math.mika`:

```mikasa
#[js.export]
#[needs()]
func int add(a: int, b: int) {
    return a + b
}

#[js.export("greet")]
#[needs()]
func string sayHello(name: string) {
    return "Hello ${name}"
}
```

Gere uma biblioteca compartilhada `.node` real com a CLI:

```sh
mikasa js-lib math.mika
```

A anotação seleciona as exportações no próprio código. Use `#[js.export]`
para manter o nome da função ou `#[js.export("greet")]` para dar um nome
no JavaScript. Funções auxiliares sem anotação ficam privadas. A lista
`--export add,sayHello` continua disponível para comandos manuais ou feitos por
IA; acrescenta funções sem anotação e preserva os aliases já declarados.
Nomes públicos duplicados são erros.

Um arquivo anotado sem `main` também gera o addon automaticamente:

```sh
mikasa build math.mika
mikasa build math.mika --target napi
```

A saída contém `dist/js/math/math.node`, `math.mjs` (interface ES)
e `math.d.mts` (tipos TypeScript). `--name` escolhe o nome do addon e
`-o DIR` o diretório de saída. O comando não baixa SDK Node, pacotes npm,
node-gyp ou runtime JavaScript: requer toolchain Rust e linker locais.

CommonJS (salve `app.cjs` junto de math.mika):

```javascript
const { add, greet } = require("./dist/js/math/math.node");
console.log(add(20, 22)); // 42
console.log(greet("Mikasa")); // Hello Mikasa
```

ES modules e TypeScript (salve como `app.ts`):

```typescript
import { add, greet } from "./dist/js/math/math.mjs";

const result: number | bigint = add(20, 22);
console.log(result); // 42
console.log(greet("Mikasa"));
```

```sh
node app.cjs
node app.ts
bun app.ts
deno run --allow-read --allow-ffi --no-prompt app.ts
```

Node 22.18+ executa diretamente o TypeScript com tipos apagáveis desse
exemplo; versões anteriores podem usar CommonJS ou o ES module em JavaScript.
O carregador nativo do Deno requer permissão explícita de FFI e leitura;
use arquivos confiáveis e restrinja as permissões no aplicativo real.

O arquivo gerado implementa **a ABI real de registro Node-API v6**. Os
callbacks invocam o código de máquina compilado de Mikasa **no próprio
processo do runtime JavaScript**, sem IPC, subprocesso JS, chamada à CLI,
interpretador ou reimplementação da sua função em JavaScript. Para esta
exportação, o Mikasa utiliza seu transpiler Rust verificado e o alvo
nativo de biblioteca compartilhada do rustc, não o backend AOT direto
Astra que produz executáveis PE/ELF independentes. O mesmo módulo é
carregado pela implementação Node-API do runtime.

| Parâmetro/resultado Mikasa | Representação JavaScript |
| --- | --- |
| Inteiros com sinal ou sem sinal de 8, 16, 32 e 64 bits, incluindo int/uint | Number inteiro exato e seguro ou BigInt sem perda, verificado conforme a largura declarada. Resultado de 64 bits fora da faixa segura de Number vira BigInt. |
| f32 / f64 | Number finito; f32 arredonda para precisão simples. |
| bool | Apenas Boolean. |
| string / String | String UTF-8 própria, copiada de/para JS. |
| void | Sem resultado, undefined no JS. |

As funções exigem contratos explícitos `#[needs(...)]`, arquivo único com
funções seguras no nível superior e nomes de exportação explícitos. Imports,
interfaces genéricas, referências, ponteiros
arbitrários, callbacks assíncronos e coleções não são aceitos nesta ABI inicial.
Cada chamada valida quantidade e tipo dos argumentos; números fora de intervalo
lançam RangeError e tipos incorretos lançam TypeError. Overflow inteiro e
outros panics Rust verificados são capturados e lançados como Error de
JavaScript, sem atravessar a ABI C e sem abortar por esse panic. O hook Rust
ainda pode registrar um diagnóstico em stderr. Uma biblioteca pode exportar
até 128 funções com no máximo 32 argumentos cada. Falhas
fatais de recursos ou código nativo arbitrário ainda podem terminar o processo:
não é uma sandbox. Entradas string precisam ser UTF-16 bem formado e possuem
limite de 1 Mi de unidades UTF-16; saídas até 4 MiB UTF-8. Não há ponteiros
nativos ou handles JS compartilhados com as funções do usuário.

## Programas avulsos e I/O binário

| Método do runtime | Comportamento |
| --- | --- |
| `eval(script,timeoutMs)` | Executa JS confiável e captura saída. |
| `evalWithArg(script,arg,timeoutMs)` | Um argumento opaco em `process.argv[1]` durante eval. |
| `runFile(path,arg,timeoutMs)` | Executa arquivo JS/TS local com um argumento opaco. |
| `evalJson(expression,inputJson,timeoutMs)` | Lê JSON de stdin em `input` e serializa resultado para stdout. |
| `evalBytes(script,bytes,timeoutMs)` | Envia bytes para stdin. |
| `close()` | Libera configuração; módulos já criados permanecem independentes. |

Em Deno eval o adaptador disponibiliza `require` compatível com Node e normaliza
`process.argv`; execução de arquivos segue a CLI e permissões do Deno: eval segue as permissões da própria engine, enquanto arquivos/módulos locais são executados com permissão de leitura, sem prompts, resolução cached-only/no-remote e sem permissões extras de escrita, rede ou FFI. Node e Bun usam suas convenções CommonJS de eval.

Métodos de `JsResult`: `valid()`, `status()`, `stdoutLen()`, `stderrLen()`,
`stdoutText()`, `stderrText()`, `stdoutTextStatus()`, `stderrTextStatus()`,
`stdoutBytes(offset,max)`, `stderrBytes(offset,max)` e `close()`. Métodos
binários retornam `Result<Vec<int>,str>`. Texto é UTF-8 estrito de até 32 KiB;
status textual diferencia saída vazia de conteúdo inválido ou excessivo.
Um processo concluído pode apresentar código de saída diferente de zero.

## Limites, erros e confiança

A integração aceita código e módulos confiáveis; não é sandbox. Os campos
argv são enviados diretamente ao executável, nunca interpretados por shell.
Dados são serializados separadamente do código executável. Logs JavaScript
comuns são redirecionados para stderr durante sessão persistente, cujo protocolo
usa stdin/stdout (módulos devem evitar manipular estes streams diretamente).
Timeout invalida a sessão e termina o subprocesso direto, mas não controla
todos os descendentes de código confiável arbitrário.

Inicialização padrão: 5 segundos. Timeout por chamada: 1..60.000 ms. Caminho de
módulo: 4 KiB; frames JSON: 64 KiB; até 32 sessões e 1.024 handles por registro
host. Programa/argumento avulso: 32 KiB; stdin JSON/binário: 64 KiB; captura:
8 MiB combinados por execução. A memória acumulada de resultados é limitada.

Códigos: -1 entrada inválida; -2 caminho/runtime indisponível; -5 I/O ou
protocolo; -7 handle fechado; -8 timeout; -9 capacidade/limite; -10 codificação;
-12 exceção JavaScript; -13 divergência de tipo. Execuções avulsas também
preservam o código de saída real do subprocesso.


## Métodos de conveniência para runtime e valores

`JavaScript::node()`, `JavaScript::bun()` e `JavaScript::deno()` usam o
runtime explicitamente indicado no PATH; não instalam software nem selecionam
outro runtime silenciosamente. `JsResult.ok()` indica uma execução capturada
válida com status de saída zero. `JsModule.call0(name,timeout)` e
`call0Int(name,timeout)` passam uma lista vazia de argumentos pelo protocolo
verificado de módulos persistentes.

Use `JsValue.isUndefined()`, `isNull()`, `isBool()`, `isNumber()`,
`isString()`, `isArray()`, `isObject()`, `isBigInt()`, `isBytes()`
para distinguir resultados sem memorizar os códigos dos tipos. Todos os
predicados retornam false para valores fechados ou com falha. `fitsInt()`
verifica a representação signed exata de 64 bits, inclusive BigInts
representáveis; é distinto do tipo Number do JavaScript. Esses helpers não
interpolam texto do chamador num programa JavaScript.

```mika
import { JavaScript } from @js
func main() {
    js = JavaScript::node()
    if !js.valid() { return }
    result = js.eval("console.log(42)",5000)
    println(result.ok())
    println(result.stdoutText())
    _r = result.close()
    _j = js.close()
}
```
