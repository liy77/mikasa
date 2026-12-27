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
    js = JavaScript::with_executable("node")
    if !js.valid() {
        println(js.status())
        return
    }
    result = js.run_file("node-example.cjs", "", 5000)
    if result.valid() && result.status() == 0 {
        println(result.stdout_text())
    } else {
        println(result.status())
        println(result.stderr_text())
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
    js = JavaScript::with_executable("bun")
    if !js.valid() {
        println(js.status())
        return
    }
    result = js.run_file("bun-example.ts", "", 5000)
    if result.valid() && result.status() == 0 {
        println(result.stdout_text())
    } else {
        println(result.status())
        println(result.stderr_text())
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
    js = JavaScript::with_executable("deno")
    if !js.valid() {
        println(js.status())
        return
    }
    result = js.run_file("deno-example.ts", "", 5000)
    if result.valid() && result.status() == 0 {
        println(result.stdout_text())
    } else {
        println(result.status())
        println(result.stderr_text())
    }
    result.close()
    js.close()
    return
}
```

The first line prints the actual version of Deno, followed by `42`.

<!-- js-runtime-tabs:end -->

Use `runtime_name()` and `executable_path()` to inspect the engine and resolved executable.


The three names are resolved from absolute entries in PATH, with no shell,
alias evaluation, current-directory search, package install or executable
download. On Windows only actual .exe files are accepted, never batch
wrappers. You can also pass an absolute executable path with a recognized
basename, or `JavaScript::with_runtime("node", "/absolute/custom-name")` to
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
    first = module.call_int("increment", "[40]", 5000)
    second = module.call_int("increment", "[2]", 5000)
    if first.valid() && second.valid() {
        println(first.as_int().unwrap()) // 40
        println(second.as_int().unwrap()) // 42
    }
    first.close()
    second.close()
    module.close()
    return
}
```

`require(path)` chooses the first installed runtime in Node → Bun → Deno order
for JavaScript files, and Bun → Deno → Node for TypeScript. It does not retry a
module with another engine after executing it. Use `require_with_timeout(path,
timeout_ms)` or `runtime.require(path, timeout_ms)` to override the startup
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
    answer = mod.call_int("multiply", "[6,7]", 5000)
    if answer.valid() { println(answer.as_int().unwrap()) }
    greeting = mod.call_string("default", "[\"Mikasa\"]", 5000)
    if greeting.valid() { println(greeting.as_string()) }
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
| `valid()`, `status()`, `error()`, `runtime_name()` | Module availability, status, diagnostics, engine. |
| `call(name, args_json, timeout_ms)` | Invoke an exported function; args must be a JSON array. Await promises. |
| `call_int(name,args_json,timeout_ms)` | Require a safe JS integer or an i64-representable BigInt result. |
| `call_number(name,args_json,timeout_ms)` | Require a finite JS Number. |
| `call_bool(name,args_json,timeout_ms)` | Require a boolean. |
| `call_string(name,args_json,timeout_ms)` | Require a string. |
| `get(name,timeout_ms)` | Read an own export, with `default` supported. |
| `exports(timeout_ms)` | JSON array of export names and types; getters are identified without invoking them. |
| `set_json(name,value_json,timeout_ms)` | Set an existing writable CommonJS export; ESM namespace exports are read-only. |
| `close()` | Close the session and direct runtime child. |

Every call returns a `JsValue`. Inspect `valid()/status()/error()` first.
The declared type checks apply to the **returned** value; a JS function may
have mutated module state before a type mismatch is reported.

| Value method | Meaning |
| --- | --- |
| `status()`, `valid()`, `error()` | 0 for success; negative error or exception status and diagnostic. |
| `kind()` | 0 undefined, 1 null, 2 bool, 3 safe integer, 4 finite number, 5 string, 6 array, 7 object, 8 BigInt, 9 Uint8Array/Buffer. |
| `as_int()` | `Result<int,str>`, checked signed i64 from safe Number or representable BigInt. |
| `as_bool()` | `Result<bool,str>`, checked boolean. |
| `as_float()` | f64 for a numeric value; NaN for a non-number. |
| `as_string()` | String or decimal BigInt text, empty for other kinds. |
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
    js = JavaScript::with_executable("node")
    addon = js.require("/absolute/path/my_addon.node", 5000)
    if addon.valid() {
        value = addon.call_int("add", "[20,22]", 5000)
        if value.valid() { println(value.as_int().unwrap()) }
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

## Export Mikasa functions to JavaScript (real Node-API addon)

The reverse direction is a native addon: write the function once in Mikasa
and load it from JavaScript, TypeScript, Node, Bun or a compatible Deno host.
Save the following as `math.mika`:

```mikasa
#[js.export]
#[needs()]
func int add(a: int, b: int) {
    return a + b
}

#[js.export("greet")]
#[needs()]
func string say_hello(name: string) {
    return "Hello ${name}"
}
```

Build a real `.node` shared library using the CLI:

```sh
mikasa js-lib math.mika
```

The annotation selects exports directly in the source. Use `#[js.export]`
for the original function name or `#[js.export("greet")]` for a JavaScript
alias. Unannotated helpers stay private. A checked `--export add,say_hello`
list remains available for manual/AI-generated commands; it adds unannotated
functions and preserves any annotated aliases. Duplicate public names are errors.

An annotated file without `main` also builds automatically:

```sh
mikasa build math.mika
mikasa build math.mika --target napi
```

The output is `dist/js/math/math.node`, `math.mjs` (ES module bridge)
and `math.d.mts` (TypeScript types). `--name` chooses the addon name and
`-o DIR` chooses its output directory. No Node SDK, npm package, node-gyp
or JavaScript runtime is downloaded by this command; the installed host Rust
toolchain and linker are required to build it.

CommonJS (save as `app.cjs` alongside math.mika):

```javascript
const { add, greet } = require("./dist/js/math/math.node");
console.log(add(20, 22)); // 42
console.log(greet("Mikasa")); // Hello Mikasa
```

ES modules and TypeScript (save as `app.ts`):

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

Node 22.18+ can run the erasable TypeScript example directly; older Node
versions can use the CommonJS example or the equivalent ES module JavaScript.
Deno's native addon loader requires explicit FFI and filesystem permission;
use trusted files and narrow permissions for your actual application.

The produced file implements **the real Node-API v6 registration ABI**. Its
callbacks call Mikasa function machine code **inside the JavaScript runtime's
own process**. There is no IPC, JS subprocess, CLI invocation, interpreter or
JS reimplementation of your functions at runtime. For this export command,
Mikasa uses its checked Rust-transpiler backend and rustc's native shared
library target, not Astra's direct standalone PE/ELF executable backend.
The same module is loaded by the host's Node-API implementation.

| Mikasa parameter/result | JavaScript representation |
| --- | --- |
| Signed/unsigned 8-, 16-, 32-, 64-bit integers, including int/uint | Exact safe Number or lossless BigInt input, checked against the declared width. 64-bit outputs outside the safe Number range become BigInt. |
| f32 / f64 | Finite Number; f32 rounds to single precision. |
| bool | Boolean only. |
| string / String | Owned UTF-8 Rust string copied to/from JS. |
| void | No result, JS undefined. |

Functions require explicit `#[needs(...)]` contracts, one file with safe
top-level functions, and explicit export names. Imports, generic interfaces,
references, arbitrary pointers, async callbacks and
collections are not accepted by this initial ABI. Each call verifies argument
count and type; out-of-range numbers throw RangeError and type mismatches
throw TypeError. Integer overflow and other checked Rust panics are caught
and thrown as JavaScript Error rather than unwinding across the C boundary.
The existing Rust panic hook may still log a diagnostic to stderr. A library
can export up to 128 functions with a maximum of 32 arguments each.
The host process can still be terminated by fatal resource failures or arbitrary
trusted native code; this is not a sandbox. String inputs must be well-formed
UTF-16 and are bounded to 1 Mi code units; outputs to 4 MiB UTF-8. The module
does not share native pointers or JS handles with user functions.

## One-shot programs and binary I/O

| Runtime method | Behavior |
| --- | --- |
| `eval(script,timeout_ms)` | Execute trusted JS and capture output. |
| `eval_with_arg(script,arg,timeout_ms)` | One opaque argument at `process.argv[1]` for eval. |
| `run_file(path,arg,timeout_ms)` | Run a local JS/TS program with one opaque argv value. |
| `eval_json(expression,input_json,timeout_ms)` | Parse JSON stdin into `input` and serialize the result to stdout. |
| `eval_bytes(script,bytes,timeout_ms)` | Supply bytes as stdin. |
| `close()` | Release the runtime configuration; already-created module sessions remain independent. |

For Deno eval the adapter provides Node-compatible `require` and normalizes
`process.argv`; Deno eval follows the runtime eval permissions; local file/module execution is launched with read permission, no interactive prompts, cached-only/no-remote resolution and no added write, network or FFI permission. Bun and Node use their runtime CommonJS eval convention.

One-shot `JsResult` methods: `valid()`, `status()`, `stdout_len()`,
`stderr_len()`, `stdout_text()`, `stderr_text()`, `stdout_text_status()`,
`stderr_text_status()`, `stdout_bytes(offset,max)`, `stderr_bytes(offset,max)`,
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


## Runtime and value convenience methods

`JavaScript::node()`, `JavaScript::bun()` and `JavaScript::deno()` use the
explicitly named runtime from PATH; they do not install software or silently
select another runtime. `JsResult.ok()` means a valid captured execution
with exit status zero. `JsModule.call0(name,timeout)` and
`call0_int(name,timeout)` pass an empty argument array through the existing
checked persistent-module protocol.

Use `JsValue.is_undefined()`, `is_null()`, `is_bool()`, `is_number()`,
`is_string()`, `is_array()`, `is_object()`, `is_big_int()`, `is_bytes()`
to distinguish results without memorizing the kind codes. All predicates
return false for failed or closed values. `fits_int()` verifies the exact
signed 64-bit representation, including representable BigInts; it is distinct
from JavaScript's Number type. No interpolation of a caller string into a
JavaScript program is introduced by these helpers.

```mika
import { JavaScript } from @js
func main() {
    js = JavaScript::node()
    if !js.valid() { return }
    result = js.eval("console.log(42)",5000)
    println(result.ok())
    println(result.stdout_text())
    _r = result.close()
    _j = js.close()
}
```
