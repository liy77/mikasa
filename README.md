# Mikasa

<img src="./assets/mikasa.png" width="112" alt="Mikasa logo" />

Mikasa is a programming language with concise, Rust-inspired syntax. Use
**`mikasa`** to compile and run native machine code by default, choose VM or Rust explicitly, and use built-in command-line utilities. Astra powers the compiler and VM.

[Language guide](https://liy77.github.io/mikasa/docs/language/) · [Guia em português](https://liy77.github.io/mikasa/docs/pt-br/) · [Benchmarks](#benchmarks) · [Agent skills](./skills/)

Repository documentation: [English](./docs/en/) · [Português (Brasil)](./docs/pt-br/).

[Contracts, invariants and verification](https://liy77.github.io/mikasa/docs/contracts/) · [Contratos e verificação (PT-BR)](https://liy77.github.io/mikasa/docs/pt-br/contracts/).

References: [Mikasa and Astra commands](./docs/en/cli-reference.md) ·
[Individual library catalogue](https://liy77.github.io/mikasa/docs/library-index/) · [Standard-library functions](./docs/en/stdlib-reference.md) ·
[Comandos em PT-BR](./docs/pt-br/cli-reference.md) ·
[Catálogo de bibliotecas em PT-BR](https://liy77.github.io/mikasa/docs/pt-br/library-index/) · [Funções em PT-BR](./docs/pt-br/stdlib-reference.md).

**Native concurrency:** direct x86-64 AOT supports real OS threads and
scalar sync imports, scoped Mutex/RwLock guards, typed immutable Arc
values and up to 64 OS workers with on-demand stacks. The generic Rust
backend remains distinct.
[Guide](./docs/en/concurrency.md) / [PT-BR](./docs/pt-br/concurrency.md) /
[Native example](./examples/native/sync.mika).

**Shared native services:** one checked runtime for TCP/UDP, TLS, MQTT, QUIC, HTTP(S), binary I/O, crypto, codecs and system APIs across VM, Cranelift JIT and brokered AOT machine code. [Guide](./docs/en/native-services.md) / [PT-BR](./docs/pt-br/native-services.md).

## Install

Start with [INSTALL.md](./INSTALL.md), or open the website in
[English](https://liy77.github.io/mikasa/docs/install/) or
[Português](https://liy77.github.io/mikasa/docs/pt-br/install/).
Choose the curl installer or copy the setup request for your coding agent.
The curl installer builds the current source with Git and Rust/Cargo; an
installed Astra can interpret supported Mikasa or compile its native
subset without invoking Rust or Cargo.

## Quickstart

```sh
mkdir hello-mikasa
cd hello-mikasa
mikasa init
```

Replace the generated `main.mika` with:

```mika
#[needs()]
func int answer() {
    return comptime(6 * 7)
}

#[needs(io)]
func main() {
    println(answer())
}
```

```sh
mikasa run main.mika                      # Native AOT (default, Linux/Windows x86-64)
mikasa run --backend vm main.mika         # Interpreter
mikasa run --backend rust main.mika       # Rust/Cargo
mikasa build --backend vm main.mika -o hello.ast
mikasa run hello.ast                      # Replay the VM artifact
```

Each run prints `42`. Unsupported native targets and features fail rather than silently switching backends.

To build and run a standalone executable on Linux x86-64:

```sh
mikasa build main.mika --target linux-x86_64 -o hello
./hello
```

On Windows x86-64, use PowerShell:

```powershell
mikasa build main.mika --target windows-x86_64 -o hello.exe
.\hello.exe
```

To cross-compile, select the target and run the output on a matching
system. Choose a fresh output path: native builds do not overwrite
existing files.

For reproducible native builds, use [`astra lock`](./docs/astra-native-lock.md)
to record the exact active sources, then build with `--locked`.

## Built-in CLI utilities

Use Mikasa as a native command-line toolbox for JSON, text and filesystem queries. See [CLI utilities](https://liy77.github.io/mikasa/docs/native-cli/) and [measured results](https://liy77.github.io/mikasa/docs/benchmarks/#cli-tools).

## Project defaults

Keep the entry point, output directory and target in an optional `mikasa.toml`
instead of repeating flags. See the [project CLI and configuration guide](./docs/project-cli.md).

## Choose a backend

| Path | What it does | Use it for |
| --- | --- | --- |
| **Rust transpiler** (`--backend rust`) | Generates a Rust project. For command-line programs, `mikasa build --backend rust main.mika` normally emits that project under `dist/rust`; `mikasa run --backend rust` with Cargo builds and runs it. | Broad language coverage, Rust/Cargo library integration, and Rust toolchain checks. |
| **Astra VM** (`astra run`) | Interprets Mikasa directly. `astra build` without `--native` packages the selected program as an `.ast`, which still requires Astra to run. | Quick editing and scripting, VM utilities, deterministic tests, and supported Rust/Wasm bridges. |
| **Astra native AOT (default)** (`mikasa build`) | Writes an x86-64 Linux ELF or Windows PE executable directly. It uses no Rust/Cargo subprocess, system linker, or embedded VM. | Standalone executables for the supported subset. |
| **Astra JIT** (`astra jit` or `mikasa jit`, with the optional `jit` feature) | Compiles verified Mikasa to machine code in process using WebAssembly and Wasmtime/Cranelift. | Explicit JIT execution of the supported subset; repeat runs can reuse the compiled module. |

The native backend handles checked `int` arithmetic, booleans, UTF-8
string literals, direct calls, common control flow, and text output. On
Linux x86-64 it also provides bounded byte-stream operations for programs
like the freestanding [literal grep](./examples/native/grep.mika). It
rejects unsupported programs rather than falling back to Rust. It is not
a full Rust borrow checker or a replacement for
the transpiler's library coverage. Direct AOT supports documented floating-point operations and native collections. Managed network and data services require an explicit broker; arbitrary Rust/Cargo/Wasm imports are not available. The Astra tool itself is implemented in Rust.

See [JIT installation and use](./docs/astra-jit.md),
[what each backend checks](./docs/astra-safety.md), and the reproducible
[Mikasa, Rust and C benchmark](./docs/astra-rust-c-benchmark.md).

Use `.mika` for source and `.ast` for portable VM artifacts. Older
`.crs` source and `.loy` artifacts are still accepted where supported.
The [advanced language guide](https://liy77.github.io/mikasa/docs/advanced/)
shows scope cleanup with `defer`, checked ownership, `Drop` and `Result`,
and which backends implement them.

## Testing and verification tools

- [Automatic borrows and slice lifetimes](./docs/en/astra-lifetimes.md):
  the checked VM, AOT and JIT can infer the supported shared and exclusive
  loans. A returned slice can borrow from one shared vector or select between
  two compatible shared inputs; the compiler keeps their owners live until
  the last use. This is not general reference-return inference.
- [Native integer refinements](./docs/en/blood-inspiracao.md): a compound
  condition can establish an immutable interval for a branch. Runtime
  comparisons still execute.
- [Deterministic native property tests](./docs/en/astra-dev-tools.md):
  `astra property` checks one or two bounded integer inputs, reports the
  smallest counterexample in the tested ordering, and supports replay
  with `--case`.
- [Proof files and named goals](./docs/en/mikasa-proof.md):
  `mikasa proof` checks bounded dependent proof terms. An open hole is not
  a proof. `mikasa verify --format goals` reports a separate set of scoped
  source obligations; a proof file does not discharge them yet.
- [Compact output for agents](./docs/en/agent-workflow.md) and
  [borrow diagnostics](./docs/en/borrow-explain.md): use `--format compact`
  on `mikasa inspect` or `mikasa verify`. For a supported conflict,
  `mikasa fix --explain FILE.mika` shows its source, the access that
  conflicts, and a reachable use of the borrow when identifiable. It
  never applies edits.

## Benchmarks

Astra compiled all seven workloads fastest in this Linux x86-64 suite.
At runtime, it had the lowest median on five of six workloads against Rust
and C23 with comparable checks. The dependent vector traversal was a tie
within measured variation. These results describe this suite, not all
programs or platforms.

**Runtime, checked builds.** Median wall-clock time in milliseconds for the
entire executable, including startup. The last two columns show how much time
Mikasa saved: `(baseline − Mikasa) / baseline × 100`, using unrounded medians.
Negative means Mikasa took longer.

| Workload | Mikasa AOT (ms) | Rust (ms) | C23 (ms) | Less time vs. Rust | Less time vs. C23 |
| :--- | ---: | ---: | ---: | ---: | ---: |
| Recurrence | **35.30** | 38.50 | 38.53 | 8.3% | 8.4% |
| Addition / subtraction | **5.34** | 8.99 | 8.57 | 40.6% | 37.7% |
| Branches | **67.31** | 81.32 | 81.43 | 17.2% | 17.3% |
| Function calls | **60.90** | 83.60 | 77.27 | 27.2% | 21.2% |
| Signed remainder | **32.74** | 41.80 | 41.50 | 21.7% | 21.1% |
| Dependent vector traversal | 15.97 | 15.92 | 16.21 | −0.3% | 1.5% |

**Compile time.** For the 512-function case, Astra produced the executable
in **4.18 ms**, versus 70.55 ms for Rust (**94.1% less time**) and 57.44 ms
for C23 (**92.7% less time**). This measures the installed compilers, not
the time to build the compilers themselves.

**Against ordinary C.** In a separate run on bounded inputs, checked Astra
took **34.25 ms** on signed remainder versus **41.05 ms** for C built with
`-O3` and no explicit checks (**16.6% less time**). Time savings ranged from
**8.6% to 38.3%** across the five clear wins. The vector case was effectively
tied (15.67 vs. 15.87 ms; a 1.3% gap).

**JIT.** On recurrence, guest execution fell from **46.90 to 21.71 ms**
across 20 paired trials (**53.6% median paired reduction**). In a separate
run, a fresh JIT process including compilation took **25.12 ms**, versus
**36.60 ms** for the already compiled AOT executable (**31.4% less time**).
These are recurrence results, not averages across workloads.

<details>
<summary>Reproduce on Linux</summary>

On the measured machine (AMD EPYC 9V45, rustc 1.100.1, GCC 14.2.0), the
runs were pinned to logical CPU 2. Choose an available core on your machine.
The checked three-way suite verifies output and expected arithmetic failures.
Run the first two commands with a release Astra binary; the last two
need release binaries built with the `jit` feature. See the report for
exact revisions and sample counts.

```sh
taskset -c 2 bash scripts/bench_astra_rust_c.sh ./target/release/astra
taskset -c 2 bash scripts/bench_astra_rust_c.sh --compare-bounded ./target/release/astra
taskset -c 2 bash scripts/bench_astra_revisions.sh --jit /path/to/jit-before /path/to/jit-after
taskset -c 2 bash scripts/bench_astra_jit.sh /path/to/jit-after
```

</details>

[Benchmark dashboard](https://liy77.github.io/mikasa/docs/benchmarks/) ·
[Full report and methodology](./docs/astra-benchmark-speed-follow.md) ·
[Raw timings](./docs/benchmarks/)

## Language and tools

- **Classes in Rust output.** [Classes](./docs/en/classes.md) group fields,
  constructors, and methods, including inline methods on classes with plain
  type parameters. Use the Rust transpiler with Cargo; this is not an Astra
  native feature.

- **Program syntax.** Use functions, local variables, interpolation,
  pattern matching, and optional chaining. When you only need to repeat a
  block, write [`repeat 3 { println("Oi") }`](./examples/mikasa/repeat.mika)
  instead of naming a loop index. Put a space after `repeat` and open the
  block on the same line; `repeat(n)` still calls a function. Backend support
  varies; see the [examples](./examples/mikasa) for runnable programs.
- **Conditional modules.** [`#[config(...)]`](./docs/astra-config.md)
  selects the import or top-level declaration that follows it. An
  inactive import is skipped before library lookup. In an `.ast`, these
  choices are made at build time.
- **Capability contracts.** [`#[needs(...)]`](./docs/blood-inspiracao.md)
  checks what an annotated function may use, including reachable calls.
  In the quickstart, `answer` allows no tracked effects and `main`
  allows text output. This is a static check, not a sandbox.
- **Compile-time expressions.** [`comptime(expr)`](./docs/astra-dev-tools.md#expressões-computadas-no-build)
  folds a bounded pure expression over `i64`, booleans, or plain UTF-8
  strings. It cannot call user functions or perform I/O. It works in the
  transpiler, VM, and native path.
- **Generics and ownership.** [Generic functions](./docs/mikasa-generics.md)
  support explicit type arguments across the transpiler, VM, AOT and JIT.
  [Dynamic vectors](./docs/astra-collections.md) support checked ownership
  transfer through functions, local borrows and scope cleanup in the
  checked VM, JIT and the x86-64 AOT backends (Linux ELF and Windows PE).
  The checked VM accepts [portable source packages](./docs/astra-owned-artifact.md)
  and rechecks them on replay. The transpiler emits Rust vectors and uses
  Rust's ownership checks. This is not full Rust ownership parity.
- **Resources and references.** The checked paths cover bounded nested
  vectors, [named input lifetimes](./docs/astra-lifetimes.md), and
  [deterministic `Drop`](./docs/astra-resource-drop.md) for supported local
  scalar-field structs. Each guide describes the checked subset.
- **Parsing and data.** The [scene header example](./examples/mikasa/scene-header.mika)
  combines [nested structs and scalar payload enums](./docs/astra-named-adt.md),
  [zero-copy read-only slices with dynamic bounds](./docs/astra-slices.md),
  [`Result` with compound `?` expressions](./docs/astra-result.md), and
  [bounded maps and UTF‑8 helpers](./docs/portable-utf8-map.md). Its input is an
  embedded scene buffer, not an OS file; the same example is exercised in
  the checked VM, AOT, JIT, and generated Rust.
- **Standard library.** The [`std/` sources](./std) include the `mika`
  module. Astra VM also provides
  [`grep`, `awk`, `fd`, `du`, and `jq`](./docs/astra-utilities.md) modules.
  Astra also has compiled host commands `astra jq`, `astra fd`, and
  `astra du`, separate from the VM. They implement documented subsets.
- **Embedded data and binary formats.** [`kv`](./docs/mikasa-kv.md) is a
  persistent key/value database shared by the VM and generated Rust.
  [CSV](./docs/astra-csv.md), [zlib](./docs/astra-native-zlib.md), and
  [binary Base64](./docs/mikasa-native-base64.md) are written in Mikasa and
  compile into standalone Linux x86-64 executables. The separate
  [`zlib_bytes`](./docs/astra-portable-zlib.md) module exposes an in-memory
  codec in the VM and generated Rust. The guides specify
  their APIs, limits, and reproducible tests.
- **C and C++ interop.** [`mikasa c-lib`](./docs/mikasa-c-interop.md)
  builds a static library and header for explicit scalar exports. It
  uses rustc at build time and does not require Cargo or the VM to run
  the linked C program.
- **Rust interop.** The transpiler links supported Rust modules and Cargo
  dependencies. The VM uses WebAssembly for the supported Rust bridge;
  [explicit Cargo-package imports](./docs/astra-cargo-bridge.md) have a
  separate ABI and build requirements. An `.ast` with embedded Wasm
  can run without the original Rust files or Rust toolchain.
- **Editing and UI.** `mikasa-lsp` provides editor diagnostics, completion,
  and code navigation. See the [VS Code extension](./editors/vscode) and
  [MocidaUI guide](./docs/mui.md) for declarative `.mui` documents or
  `.mika` files with a UI definition.

### Checks and tests

```sh
mikasa check main.mika         # Source diagnostics
astra check main.mika --native # Check the native subset without writing a binary
astra watch main.mika          # Recheck the native subset on source changes
astra watch main.mika --once   # Check once and exit
```

In an interactive terminal, the CLIs highlight status and show source
excerpts for diagnostics when available. Redirected output remains plain;
set `NO_COLOR` or `TERM=dumb` to turn off color on a terminal. Program output
and data commands such as `astra jq` are separate from CLI diagnostics.

[`astra test`](./docs/astra-dev-tools.md#arquivos-e-relógio-de-teste)
runs in the VM with a deterministic clock and virtual files. From the
repository root, try:

```sh
astra test examples/mikasa/dev-tools/services.mika --time-ms 1700000000000 --file input.txt=examples/mikasa/dev-tools/input.txt
```

See [the performance notes](./docs/performance-mikasa.md) for reproducible
benchmarks of parsing, native code generation, LSP edits, and Wasm calls.
They measure separate stages, not a single end-to-end speed claim.

## Function contracts

Use `requires`, `ensures`, `ghost` and `old(parameter)` for runtime contracts in Mikasa and the Astra VM. See [the contract guide](./docs/contracts.md) for syntax, examples and limits.

## Repository map

See the [architecture guide](./docs/architecture.md) for subsystem boundaries.

| Path | Role |
| --- | --- |
| `src/main.rs`, `src/transpiler/` | `mikasa` CLI and transpilation pipeline |
| `crates/mikasa-syntax/` | Lexer, AST, and shared language checks |
| `crates/mikasa-parser/` | Parser and code emission for the Rust transpiler |
| `crates/astra-vm/` | `astra` CLI, interpreter, native backend, and Wasm bridge |
| `crates/mikasa-lsp/`, `editors/` | Language server and editor integrations |
| `crates/mui-*/`, `astra-gui/`, `installer-gui/` | MocidaUI tooling and GUI frontends |
| `std/`, `examples/`, `docs/` | Bundled libraries, runnable samples, and guides |

## Agent skills

From a checkout, run the installer with Node.js 20 or later:

```sh
node scripts/install-skills.mjs --agent codex
```

Choose another agent, list the available skills, or install them for your user
account using the options in the [skills guide](./skills/README.md).

## Contributing

The project is credited to Liy and the Mikasa Authors. Pull requests are
welcome; open an issue first for larger changes. From a checkout with
submodules initialized, run the workspace tests:

```sh
cargo test --locked --workspace --no-fail-fast
```

For unfinished work, see the [roadmap](./docs/TODO.md).
