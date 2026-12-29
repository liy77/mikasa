<p align="center">
  <img src="../../assets/astra-logo.png" alt="Astra" width="180">
</p>

<h1 align="center">Astra</h1>
<p align="center">
  <em>Mikasa's interpreter and experimental native compiler.</em>
</p>

> **Alloy → Astra** (branding). The VM binary is **`astra`**. The
> `astra-vm` crate name and `ASTRABC` artifact magic remain unchanged.
>
> Backlog: [Astra backlog](../../docs/TODO-astra.md)

---

## What Astra does

**Astra** runs `.mika` directly, without transpilation or Cargo. It uses the
same `mikasa-syntax` AST as the Mikasa transpiler (formerly `cforge`).

| Tool | Path | Use |
| --- | --- | --- |
| `mikasa` / `cforge` | `.mika` → Rust → `cargo build` | Native release |
| **`astra`** | `.mika` → AST → interpreter | Scripts, playground, lightweight CI |
| `mikasa vm run` | Same interpreter | Mikasa CLI |
| `astra build --native` | `.mika` → shared AST → machine code | Experimental standalone executable |

## Commands

```sh
astra run program.mika                # interpret source
astra run program.mika -- detect foo  # argv → import { args } from @std
astra build program.mika -o out.ast   # portable .ast / .loy artifact
astra run out.ast                     # run an artifact (ASTRABC magic)
astra check program.mika              # rustc + Miri via mikasa/cforge
mikasa vm run program.mika            # same engine
```

Files with `view` or `App()` are MocidaUI. Astra tries to pass them to the
GUI host (`ASTRA_GUI_BIN` or `astra-gui`) with `ASTRA_MUI_PATH` pointing to
the file. If the Mocida host is unavailable, Astra prints the command.

Example:

```mika
func int sum_to(n: int) {
    mut total = 0
    for i in 1..n {
        total += i
    }
    return total
}

func main() {
    println("Astra VM")
    println("sum 1..5 = ${sum_to(5)}")
}
```

```sh
$ astra run examples/mikasa/astra-hello.mika
Astra VM
sum 1..5 = 10
```

## Experimental native compilation

Astra uses the same Mikasa parser as the VM. It does not use the cforge
transpiler or invoke Rust, Cargo, a linker, or other external tools.
The executable does not need a separate Astra process. The VM and the `.ast`
format remain available, and the default command is unchanged.

```sh
astra check --native examples/mikasa/astra-hello.mika
astra build --native examples/mikasa/astra-hello.mika -o hello.native
./hello.native
astra build --native --target windows-x86_64 examples/mikasa/astra-hello.mika -o hello.exe
mikasa vm build --native --target linux-x86_64 examples/mikasa/astra-hello.mika -o hello-copy
```

The default target is the host on Linux or Windows x86-64. Without `-o`,
the default extension is `.native` on Linux and `.exe` on Windows. The output
path must not exist: the command refuses to truncate files.

The native backend supports a separate subset. It rejects features it cannot
yet lower to machine code instead of silently interpreting them. It does
not accept Rust or Wasm imports, compile arbitrary Rust, or expose a Rust
ABI. The newer backend modules forbid `unsafe` Rust; that does not make
the generated executables a sandbox.

The native checker validates calls and returns with inclusive ranges, I/O
effects across the call graph, and local borrows up to their last reachable
use. For example:

```mika
func Pure<IntRange<1,11>> next(x: IntRange<0,10>) {
    return x + 1
}

func IO<void> main() {
    mut result = next(4)
    alias = &mut result;
    *alias = *alias + 1
    println(result)
}
```

`Pure<T>` rules out I/O effects, including indirect calls. `IO<T>` declares
that a function can perform I/O. If the annotation is omitted, the checker
propagates the effects of calls. Local borrows cannot escape and are not
represented as pointers. These local rules do not implement general heap
ownership or lifetimes across functions. See
[local borrows and reborrows](../../docs/astra-ownership.md).

Building the full compiler binary in this repository still uses Rust and
Cargo. A compiled Astra and its emitted executables do not have that
dependency. `astra native` generates an AOT executable. `astra jit`
compiles in-process with the optional `jit` feature. See the
[JIT setup and limitations](../../docs/astra-jit.md).

## Mikasa utilities

Built-in modules work with `astra run` and VM `.ast` artifacts. They do not
invoke external utilities. See the [utility guide](../../docs/astra-utilities.md)
for exact support by backend.

| Import | Operation |
| --- | --- |
| `import { grep, grep_select } from @grep` | Literal line filtering, with case-insensitive and inverted matching. |
| `import { awk, awk_field } from @awk` | Select fields by index and separator. Does not interpret AWK scripts. |
| `import { fd, fd_all } from @fd` | Literal filename search in a tree. `fd_all` includes hidden names. |
| `import { du } from @du` | Sum the logical size of regular files. Does not count allocated blocks. |
| `import { jq, jq_raw } from @jq` | Select JSON with fields, indexes, and `[]`. Does not interpret the full jq language. |

## VM support

- Literals, `"${…}"` interpolation, `println`, and `print`
- Control flow, functions, structs/classes/`impl`, enums, `match`, closures, and tuples
- Return type checks in the interpreter
- Standard library (`mika`/`cstd`, `fs`, `time`, `json`, `http`, and more) and `reflect`
- Local `.mika` imports (merged into the AST) and `import("file.mika")`
- **`.rs` via Wasm** without Miri (`wasmi`, cache at `~/.astra/cache`):
  `i8`–`i64`, `u8`–`u64`, `isize`, `usize`, `bool`, `f32`, `f64`,
  `String`, `&str`, `&String`, vectors of integers, floats, booleans, or
  strings and references to those vectors, `Option<i64>`, and
  `Result<i64, String>`. Public functions are wrapped automatically.
- `.ast` or `.loy` artifacts with embedded Wasm (`astra build`)
- Runtime errors show a source line and call stack; breakpoints provide
  line text to the hook.

Rust imports require `rustc` with the `wasm32-unknown-unknown` target on the
build machine. The `.ast` artifact embeds the compiled Wasm.
The `.rs` bridge does not represent structs, traits, or other combinations
of `Option` and `Result`. Cargo packages use a separate
[bridge](../../docs/astra-cargo-bridge.md).
`u64` values above `i64::MAX` do not fit in an Astra `int`.

`reflect::of(value)` or `value.reflect()` exposes `type_name`, `keys`,
`values`, `fields`, `get`, `has`, `len`, `is_empty`, and `show`. Astra
orders struct fields by name because the environment stores them in a
`HashMap`.

Arithmetic is checked: overflow and division by zero produce a
`RuntimeError`. The interpreter does not perform static borrow checking.
Use `mikasa` or `astra check` for legacy Rust checks, or
`astra check --native` for the guarantees of the native subset.

## Layout

```
crates/astra-vm/
├── src/
│   ├── lib.rs          re-exports
│   ├── interp.rs       Interpreter
│   ├── value.rs / env.rs / error.rs
│   ├── loader.rs       imports (.mika / .rs / import("…"))
│   ├── wasm.rs         Rust → wasm32 + wasmi
│   ├── bytecode.rs     .ast / .loy
│   ├── stdlib*.rs      native modules
│   └── bin/astra.rs    CLI
└── README.md           this file
```

The native [GUI playground](../../astra-gui/) uses Mikasa for the UI and
backend and a thin Rust host for Mocida.

## Roadmap summary

1. ✅ Core tree-walking interpreter, aggregate types, standard library, and return checks
2. ✅ Portable artifacts and `check` (Miri)
3. ✅ Scalar Wasm, automatic `pub fn` wrapping, and `import("…")`
4. ✅ Strings and vectors in Wasm; short-circuit `&&` and `||`
5. Interactive `astra repl`, plus structs and more generic types in the Wasm bridge
6. Scalar Cranelift JIT; expand typed operations and libraries

See the [Astra backlog](../../docs/TODO-astra.md) and the
[original VM design](../../docs/superpowers/specs/2026-06-22-alloy-vm-design.md).

## Build

```sh
cargo build -p astra-vm --bin astra
# → target/debug/astra
```

The crate is isolated: the original `cforge` and MUI dependency graph does not
require Astra in a way that prevents cross-platform CI.
