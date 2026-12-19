# Astra native-hosted-json (experimental)

This **x86-64 AOT** profile compiles the scalar instructions into a Windows
PE or Linux ELF using Astra's direct code generator. A separate trusted
Astra process brokers only the named JSON operations. The native child receives a
typed outcome and performs the arithmetic, branches and output itself.
No VM, JIT or Rust program transpiler executes the guest. The existing
freestanding `astra native` command still rejects this host library.

## Run

From the repository root, with the matching Astra CLI:

```sh
astra native-hosted-json tests/fixtures/hosted_json_main.mika --trace
```

Windows x86-64 defaults to a native PE child, and Linux x86-64 to ELF.
On Windows, append `--wsl` only to explicitly select a Linux ELF in
Ubuntu WSL.
No runnable package/foreign artifact is accepted by this command.

The source profile takes an explicit regular UTF-8 `.mika` file, one
non-generic `func main()`, and named imports from `hosted_json`. Calls must
appear directly in an exhaustive unguarded `match` with `Ok` and `Err` arms.
Both arguments are string literals: a complete JSON input and an RFC 6901
pointer (empty string selects the whole value). Straight-line scalar
expressions, branches, bindings and output are supported. There are no
extra file/package imports, user loop/recursion, process or network calls,
foreign artifacts, source-provided executable path, or untyped host handles.

```mika
import { int_at } from hosted_json

func main() {
    match int_at("{\"score\":[35,null]}", "/score/0") {
        Ok(value) => { println("{}", value * 2 + 1) },
        Err(code) => { println("JSON error {}", code) },
    }
}
```

This prints `71` after the native guest evaluates the returned value. The
trusted host uses the same checked parser and pointer implementation as the
buffered Mikasa/Astra VM JSON library; this profile does not implement its
whole document or dynamic-value API.

| Operation | Success value |
| --- | --- |
| `int_at` | A signed 64-bit integer, without float coercion. |
| `bool_at` | An actual boolean, without integer coercion. |
| `kind_at` | 0 null, 1 bool, 2 integer, 3 float, 4 string, 5 array, 6 object. |

The numeric error codes distinguish invalid JSON (-1), absent pointer (-2),
wrong type (-3), invalid array index (-4), invalid pointer syntax (-5),
limit (-6), integer range (-7), and other provider failure (-8).

## Boundaries

The 64 KiB source/4 KiB pointer limits and 16 statically identified call sites
bound admission. The closed protocol sends a one-byte operation slot and
receives a nine-byte response (status and signed little-endian i64); an
invalid or repeated slot fails the run. User output travels on a separate
pipe and is capped at 64 KiB. A 15-second child deadline bounds the hosted
run. Failed runs do not relay partial guest output. This is a trusted
compiler-generated program profile, not a sandbox for arbitrary native code.
It does not change the normal interpreter, JIT, or freestanding AOT's
library allowlist.
