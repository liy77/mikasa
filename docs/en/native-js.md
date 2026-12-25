# JavaScript integration

[Português (Brasil)](../pt-br/native-js.md)

Import the Node.js integration with `@js`. The same Mikasa source works with the
Astra VM, checked VM, service-backed native machine code and Rust transpilation.
JavaScript executes in the real, separately installed Node.js runtime; this is
not an embedded JavaScript engine, a sandbox, or conversion to Rust.

## Getting started

Give the class the **absolute path of your installed Node.js executable**. On
Windows use a drive-qualified path such as
`C:/Program Files/nodejs/node.exe`; on Unix use an absolute path such as
`/usr/bin/node`. The executable is not looked up via PATH. You can independently
create multiple runtime objects and close them when done.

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

Run the same program with the selected backend:

```sh
mikasa run --services main.mika
mikasa run --backend vm main.mika
mikasa run --backend vm --owned main.mika
mikasa run --backend rust main.mika
```

The native service route uses the checked Process companion. Direct standalone
PE/ELF files cannot execute this service without its host. Optional JIT can
also use host services where enabled. Node must be installed on the host that
executes the subprocess, not necessarily inside the guest.

## Runtime API

| Method | Behavior |
| --- | --- |
| `JavaScript::withExecutable(path)` | Create a runtime configuration. An absolute path is required; syntax/length are checked. |
| `valid()` | Configuration is usable and not closed (does not check file existence). |
| `eval(script, timeoutMs)` | Execute a trusted CommonJS JavaScript program with empty stdin. |
| `evalWithArg(script, arg, timeoutMs)` | Execute with one opaque argv value, available as `process.argv[1]`. |
| `runFile(path, arg, timeoutMs)` | Execute a trusted .js, .cjs or .mjs file with one opaque argv value, available as `process.argv[2]`. |
| `evalJson(expression, inputJson, timeoutMs)` | Parse JSON data from stdin into `input`, evaluate the trusted expression, and serialize the result as JSON to stdout. |
| `evalBytes(script, bytes, timeoutMs)` | Send a vector of byte values (0..255) to stdin. |
| `close()` | Release the runtime configuration. Returns 0 on success. |

A JavaScript program or expression is executable code, not data. Treat it as
trusted source. JSON and byte inputs are provided separately over stdin instead
of interpolating them into the source. All subprocess arguments are distinct;
a shell never parses them. An explicit file path may contain spaces, and
options after the script do not become Node flags.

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

## Result API

Each invocation creates a completed `JsResult`. A positive result handle means
the process finished; a nonzero exit code is still a completed process. Use
`valid()` and `status()` together.

| Method | Behavior |
| --- | --- |
| `valid()` | True when the result is live and a process completed. |
| `status()` | Child exit code, negative host error, or -256 for termination without an ordinary exit code. |
| `stdoutLen()`, `stderrLen()` | Captured byte count, or negative error. |
| `stdoutText()`, `stderrText()` | Exact UTF-8 text up to 32,768 bytes; empty on invalid/unavailable input. |
| `stdoutTextStatus()`, `stderrTextStatus()` | 0 for valid text, -9 for size limit, -10 for invalid UTF-8; other negative errors as applicable. |
| `stdoutBytes(offset,max)`, `stderrBytes(offset,max)` | `Result<Vec<int>,str>`; binary slice, up to 32,768 bytes per read. |
| `close()` | Release captured output. Returns 0 on success. |

For binary streams or larger text, read chunks using the byte API. Invalid ranges yield a Result error. Check the text status to distinguish empty text from unavailable, oversized or invalid UTF-8; text is never truncated or lossy-decoded.

Typical host status codes are -1 (invalid input), -2 (file not found), -3
(permission denied), -5 (I/O error), -7 (closed/invalid handle), -8 (timeout),
-9 (resource limit), and -10 (encoding). Other platform-specific error
conditions are surfaced by the process service. Timeout kills and reaps the
direct child; this does not sandbox or control every descendant a trusted JS
script might spawn.

Limits: 1..60,000 ms per execution, 4,096-byte executable path, 32,768-byte
script and argument (32,000-byte JSON expression), 65,536-byte aggregate argv
manifest and stdin. The process service captures at most 8 MiB combined
stdout/stderr per invocation, with bounded live captures on Astra. Paths and
argv cannot contain NUL bytes. UTF-8 and binary output remain separate.

