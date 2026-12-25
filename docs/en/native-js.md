# JavaScript, TypeScript and native Node-API modules

[Português (Brasil)](../pt-br/native-js.md)

Use `@js` to execute trusted JavaScript/TypeScript using an installed Node.js,
Bun or Deno runtime, or to load a local module once and call its exports
repeatedly from Mikasa. The same Mikasa API is used in the VM, checked VM,
service-backed native AOT, optional JIT and Rust transpilation. The JavaScript
engine runs in a real child process; this is a typed JSON IPC boundary, not an
embedded JS VM or a shared native-pointer ABI.

## Choose a runtime

<!-- js-runtime-tabs:start -->
### Node.js

Save as `node-example.cjs`:

```javascript
const total = 20 + 22;
console.log(`Node.js ${process.versions.node}`);
console.log(total);
```

In the same directory, save as `main.mika`:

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

The first line prints the actual version of Node.js, followed by `42`.

### Bun

Save as `bun-example.ts`:

```typescript
const total: number = 20 + 22;
console.log(`Bun ${Bun.version}`);
console.log(total);
```

In the same directory, save as `main.mika`:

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

The first line prints the actual version of Bun, followed by `42`.

### Deno

Save as `deno-example.ts`:

```typescript
const total: number = 20 + 22;
console.log(`Deno ${Deno.version.deno}`);
console.log(total);
```

In the same directory, save as `main.mika`:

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

The first line prints the actual version of Deno, followed by `42`.

<!-- js-runtime-tabs:end -->

Use `runtimeName()` and `executablePath()` to inspect the engine and resolved executable.


The three names are resolved from absolute entries in PATH, with no shell,
alias evaluation, current-directory search, package install or executable
download. On Windows only actual .exe files are accepted, never batch
wrappers. You can also pass an absolute executable path with a recognized
basename, or `JavaScript::withRuntime("node", "/absolute/custom-name")` to
choose an engine explicitly for a renamed executable. `valid()` checks the
runtime executable; a missing runtime returns status -2.

```sh
mikasa run --services main.mika
mikasa run --backend vm main.mika
mikasa run --backend vm --owned main.mika
mikasa run --backend rust main.mika
```

The native route is checked AOT machine code with the host-service companion;
a freestanding executable cannot invoke the host service alone.

## Import a local module and keep its state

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

`require(path)` chooses the first installed runtime in Node → Bun → Deno order
for JavaScript files, and Bun → Deno → Node for TypeScript. It does not retry a
module with another engine after executing it. Use `requireWithTimeout(path,
timeoutMs)` or `runtime.require(path, timeoutMs)` to override the startup
deadline or select a particular engine. Each require creates its own persistent
module session; export state survives multiple calls in that session and other
sessions are isolated.

For ESM JavaScript/TypeScript, use normal exports:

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

Local CommonJS, ESM, JSON and TypeScript module behavior follows the chosen
runtime. Bun and Deno implement TypeScript directly; Node requires a version
and erasable type syntax supported by its native type-stripping loader (modern Node 22+). Use Bun or Deno for TypeScript transformations beyond Node type stripping. The Mikasa require waits for module startup, including top-level await in ESM; it is not a synchronous Node require ABI. ESM is loaded via import when the runtime cannot require it, without repeating application exceptions.
Module paths can contain spaces; relative paths are resolved against the
launcher working directory, including the original project cwd when Mikasa invokes generated Rust through Cargo. The host does not implicitly install dependencies:
Bun automatic installation is disabled and Deno uses cached-only/no-remote
module loading. Use a trusted local dependency tree.

## Module API (FFI-style checked value calls)

| Method | Behavior |
| --- | --- |
| `valid()`, `status()`, `error()`, `runtimeName()` | Module availability, status, diagnostics, engine. |
| `call(name, argsJson, timeoutMs)` | Invoke an exported function; args must be a JSON array. Await promises. |
| `callInt(name,argsJson,timeoutMs)` | Require a safe JS integer or an i64-representable BigInt result. |
| `callNumber(name,argsJson,timeoutMs)` | Require a finite JS Number. |
| `callBool(name,argsJson,timeoutMs)` | Require a boolean. |
| `callString(name,argsJson,timeoutMs)` | Require a string. |
| `get(name,timeoutMs)` | Read an own export, with `default` supported. |
| `exports(timeoutMs)` | JSON array of export names and types; getters are identified without invoking them. |
| `setJson(name,valueJson,timeoutMs)` | Set an existing writable CommonJS export; ESM namespace exports are read-only. |
| `close()` | Close the session and direct runtime child. |

Every call returns a `JsValue`. Inspect `valid()/status()/error()` first.
The declared type checks apply to the **returned** value; a JS function may
have mutated module state before a type mismatch is reported.

| Value method | Meaning |
| --- | --- |
| `status()`, `valid()`, `error()` | 0 for success; negative error or exception status and diagnostic. |
| `kind()` | 0 undefined, 1 null, 2 bool, 3 safe integer, 4 finite number, 5 string, 6 array, 7 object, 8 BigInt, 9 Uint8Array/Buffer. |
| `asInt()` | `Result<int,str>`, checked signed i64 from safe Number or representable BigInt. |
| `asBool()` | `Result<bool,str>`, checked boolean. |
| `asFloat()` | f64 for a numeric value; NaN for a non-number. |
| `asString()` | String or decimal BigInt text, empty for other kinds. |
| `json()` | Serialized JSON value; BigInt is a quoted decimal string, undefined is null with kind 0, top-level Uint8Array/Buffer is a byte array. |
| `close()` | Release the captured value handle. |

JSON is the portable boundary. Functions, symbols, cyclic values and
unsupported nested values are errors; non-finite numbers are not silently
serialized. There are no implicit foreign pointers or dynamic arbitrary
Mikasa VM values. Bind the result to a local before selecting typed methods.

## Actual Node-API native addons

An installed Node runtime can load a real compiled native `.node` addon
through its normal native addon loader. Bun can load supported Node-API addons
as well; runtime addon compatibility depends on the engine and addon ABI.
Deno native addon support depends on its permissions/compatibility and is not
guaranteed by this bridge.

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

The addon uses the chosen runtime's actual Node-API implementation. Mikasa
does not reimplement `napi_env`, expose raw handles to native addon memory or
offer a binary N-API provider inside the Astra guest. Values cross the checked
JSON IPC boundary. The addon is trusted machine code running with the child
process's privileges.

## One-shot programs and binary I/O

| Runtime method | Behavior |
| --- | --- |
| `eval(script,timeoutMs)` | Execute trusted JS and capture output. |
| `evalWithArg(script,arg,timeoutMs)` | One opaque argument at `process.argv[1]` for eval. |
| `runFile(path,arg,timeoutMs)` | Run a local JS/TS program with one opaque argv value. |
| `evalJson(expression,inputJson,timeoutMs)` | Parse JSON stdin into `input` and serialize the result to stdout. |
| `evalBytes(script,bytes,timeoutMs)` | Supply bytes as stdin. |
| `close()` | Release the runtime configuration; already-created module sessions remain independent. |

For Deno eval the adapter provides Node-compatible `require` and normalizes
`process.argv`; Deno eval follows the runtime eval permissions; local file/module execution is launched with read permission, no interactive prompts, cached-only/no-remote resolution and no added write, network or FFI permission. Bun and Node use their runtime CommonJS eval convention.

One-shot `JsResult` methods: `valid()`, `status()`, `stdoutLen()`,
`stderrLen()`, `stdoutText()`, `stderrText()`, `stdoutTextStatus()`,
`stderrTextStatus()`, `stdoutBytes(offset,max)`, `stderrBytes(offset,max)`,
and `close()`. Binary methods return `Result<Vec<int>,str>`.
Text is strict UTF-8, up to 32 KiB; text status distinguishes empty output
from invalid or excessive output. A completed process may have nonzero exit
status.

## Limits, errors, and trust

The adapter accepts trusted source and modules only; it is not a sandbox.
All argv fields are passed directly to the executable, never through shell
interpolation. Data is serialized separately from executable code. Persistent
module stdout used by ordinary JS logging is redirected to stderr; the IPC
protocol owns stdin/stdout (modules should not use those streams directly).
A timeout closes the module session; it kills and reaps the direct child, not
all descendants of arbitrary trusted code.

Default module startup deadline: 5 seconds. Per call timeout: 1..60,000 ms.
Module path: 4 KiB, JSON request/response: 64 KiB, at most 32 live sessions and
1,024 live handles per host registry. One-shot script/argument: 32 KiB,
JSON/byte stdin: 64 KiB, capture: 8 MiB combined per invocation. The registry
bounds accumulated result memory.

Status -1 invalid argument, -2 path/runtime unavailable, -5 host/protocol I/O,
-7 closed handle, -8 timeout, -9 capacity/limit, -10 encoding, -12 JavaScript
exception, -13 requested type mismatch. One-shot status also preserves the
actual child exit code.
