<div align="center">
  <a href="https://liy77.github.io/mikasa/">
    <img src="./assets/mikasa.png" width="128" height="128" alt="Mikasa logo" />
  </a>
  <h1>Mikasa</h1>
  <p><strong>Small syntax. Native machine code.</strong></p>
  <p>A programming language, native compiler, VM and developer toolbox.<br />
  Write in Mikasa and compile directly to native machine code.</p>

  <p>
    <a href="https://github.com/liy77/mikasa/actions/workflows/ci.yml"><img src="https://github.com/liy77/mikasa/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status" /></a>
    <a href="https://github.com/liy77/mikasa/actions/workflows/build.yml"><img src="https://github.com/liy77/mikasa/actions/workflows/build.yml/badge.svg?branch=main" alt="Build and Release status" /></a>
    <a href="https://github.com/liy77/mikasa/actions/workflows/pages.yml"><img src="https://github.com/liy77/mikasa/actions/workflows/pages.yml/badge.svg?branch=main" alt="Documentation deployment status" /></a>
  </p>
  <p><a href="https://liy77.github.io/mikasa/docs/">Documentation</a> · <a href="./INSTALL.md">Install</a> · <a href="./examples/">Examples</a> · <a href="https://liy77.github.io/mikasa/docs/benchmarks/">Benchmarks</a> · <a href="https://liy77.github.io/mikasa/docs/pt-br/">Português (Brasil)</a></p>
</div>

---

Mikasa is designed for concise native programs, automation and systems-oriented development. Its primary compiler, **Astra AOT**, emits Linux ELF and Windows PE machine code directly, with no generated Rust, Cargo subprocess, external linker or embedded VM in supported standalone programs. For richer OS operations, request [hosted AOT services](./docs/en/native-services.md) explicitly: they run native code with a companion runtime. The VM, optional JIT and Rust/Cargo interoperability are additional routes, not the default.

Use the [native package manager](./docs/en/native-packages.md) to install pinned Mikasa source from GitHub, fetch Cargo crates into a shared cache, and call reviewed native ABI adapters from Astra AOT without using the Rust app backend.

On Windows x64, programs with classes, closures, collections, threads and UI can also be built through **LLVM** with `mikasa-managed build-llvm` ([managed AOT](./docs/managed-aot.md#building-through-llvm), experimental).

The toolchain is under active development. A supported program can run on multiple backends, but their language and library coverage is not identical. Unsupported native code reports an error rather than silently switching to Rust or the VM.

## Install

See [REQUIREMENTS.md](./REQUIREMENTS.md) for what each part needs.

With Git, curl, Rust/Cargo and your platform's build tools installed, download the SDK installer:

```bash
curl -fLSs --proto '=https' https://raw.githubusercontent.com/liy77/mikasa/main/scripts/install-sdk.sh -o install-mikasa.sh
# Review the downloaded script before running it.
bash install-mikasa.sh
```

The installer builds the current source and installs `mikasa` and `astra` in your user bin directory (normally `$HOME/.local/bin`). On Windows, use Git Bash with the MSVC Rust toolchain and build tools. See the [complete installation guide](./INSTALL.md) for prerequisites, the optional language server, and manual installation.

**Upgrading from an older checkout?** Named imports of project-local modules now require explicit visibility. Add `pub` to the functions or types you intend other modules to import; keep implementation helpers private.

```mika
// calculations.mika
pub func int calculate() { return helper() }
func int helper() { return 42 }
```

```mika
// main.mika (in the same directory)
import { calculate } from calculations
func main() { println(calculate()) }
```

Use `pub(crate)` only for supported same-crate profiles; frozen owned artifacts and source locks have additional restrictions. See the [visibility guide](./docs/en/module-visibility.md) ([Portuguese](./docs/pt-br/module-visibility.md)) for the migration rules.

## Quickstart

```sh
mkdir hello-mikasa
cd hello-mikasa
mikasa init
```

Replace `main.mika` with:

```mikasa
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
mikasa check
mikasa run
```

Output: `42`. The first attribute permits no tracked effects; the second permits text I/O. They are checked contracts, not an operating-system sandbox.

| I want to… | Command |
| :--- | :--- |
| Run native machine code (default) | `mikasa run` |
| Build an executable | `mikasa build` |
| Run native with trusted host services | `mikasa run --services main.mika` |
| Interpret source | `mikasa run --backend vm main.mika` |
| Compile using Rust and Cargo | `mikasa run --backend rust main.mika` |
| Run with optional JIT support | `mikasa run --backend jit main.mika` |
| Generate a VM artifact | `mikasa build --backend vm main.mika -o hello.ast` |
| Check the native subset | `mikasa check --backend native main.mika` |

Native AOT emits standalone executables for supported source. Cross-compile by choosing the explicit target:

```sh
mikasa build main.mika --target linux-x86_64 -o hello
mikasa build main.mika --target windows-x86_64 -o hello.exe
```

Run the result on its matching platform. A rebuild replaces an earlier executable at the output path; other existing files are never overwritten. Explore the [AOT library coverage](./docs/en/aot-stdlib-coverage.md), [measured executable sizes](./docs/en/native-size.md) and [reproducible benchmarks](./scripts/benchmarks/). [Full CLI reference](./docs/en/cli-reference.md) · [Project configuration](./docs/en/project-cli.md)

## Language and tools

Use the reserved `@` namespace to select built-in libraries. Imports can give individual exports different local names:

```mikasa
import { min as smaller, max } from @cmp

func main() {
    println(smaller(7, 2))
    println(max(7, 2))
}
```

Output: `2`, then `7`. No Cargo dependency is needed for this portable comparison library.

| Language feature | What to explore |
| :--- | :--- |
| Expressive syntax | Functions, interpolation, pattern matching, `repeat`, guard and defer in the [language guide](https://liy77.github.io/mikasa/docs/language/) |
| Classes and interfaces | [Constructors, methods, implements, extends and override](./docs/en/classes.md) with checked value-class dispatch |
| Ownership and lifetimes | [Checked ownership](./docs/en/astra-ownership.md), [named lifetimes and slices](./docs/en/astra-lifetimes.md), supported resource cleanup and [Drop](./docs/en/astra-resource-drop.md) |
| Generics and metaprogramming | [Generic functions](./docs/en/mikasa-generics.md), [compile-time metadata, constants and macros](./docs/en/metaprogramming.md), [repr](./docs/en/repr.md) and [reflection](./docs/en/native_reflect.md) |
| Concurrency | [Native threads and synchronization](./docs/en/concurrency.md), [async/await, tasks and promises](./docs/en/native_services_tasks.md) |
| Correctness tools | [Contracts](./docs/en/contracts.md), [verification](./docs/en/mikasa-verify.md), [proofs](./docs/en/mikasa-proof.md), and [borrow diagnostics](./docs/en/borrow-explain.md) |

## Built-in libraries

Explore the [individual library catalogue](https://liy77.github.io/mikasa/docs/library-index/) for public signatures, runnable examples, backend support and limits. Some APIs use the shared native service runtime and require an explicit `--services` run; support for one class is not a claim of full library parity.

| Area | Libraries and interfaces |
| :--- | :--- |
| Core and computation | [`@std`](./docs/en/stdlib-reference.md#mika), [`@cmp`](./docs/en/stdlib-reference.md#cmp), [`@num`](./docs/en/stdlib-reference.md#num), [`@math`](./docs/en/native-math.md), [`@collections`](./docs/en/native-collections.md), [`@slice`](./docs/en/stdlib-reference.md#slice), [`@reflect`](./docs/en/native_reflect.md) |
| System and I/O | [`@fs`](./docs/en/native-fs-classes.md), [`@io`](./docs/en/native_services_io.md), [`@time`](./docs/en/native-time.md), [`@process`](./docs/en/native-process.md), [`@system`](./docs/en/native_services_system.md), [`@cpu`](./docs/en/native-cpu.md), [`@gpu`](./docs/en/native_services_gpu.md) |
| Networking and messaging | [`@tcp`](./docs/en/native_services_tcp.md), [`@udp`](./docs/en/native_services_udp.md), [`@tls`](./docs/en/native_services_tls.md), [`@http`](./docs/en/native_services_http.md), [`@ws`](./docs/en/native_services_ws.md), [`@quic`](./docs/en/native_services_quic.md), [`@mqtt`](./docs/en/native_services_mqtt.md), [`@pubsub`](./docs/en/native_services_pubsub.md), [`@events`](./docs/en/native-events.md) |
| Data and storage | [`@buffer`](./docs/en/native_services_buffer.md), [`@json`](./docs/en/native-json-documents.md), [`@xml`](./docs/en/native-xml-documents.md), [`@kson`](./docs/en/native-kson-documents.md), [`@toml`](./docs/en/native-toml-documents.md), [`@kv`](./docs/en/stdlib-reference.md#kv), [`@zip`](./docs/en/native_services_zip.md), [`@zlib_fast`](./docs/en/native_services_zlib_fast.md), [`@crypto`](./docs/en/stdlib-reference.md#crypto) |
| Outcomes and validation | [`@effect`](./docs/en/native-effect.md), [`@schema`](./docs/en/native-schema.md) / [`@zod`](./docs/en/native-schema.md), [`@sync`](./docs/en/stdlib-reference.md#sync), [`@atomic`](./docs/en/stdlib-reference.md#atomic), [`@async`](./docs/en/native_services_tasks.md) |
| Applications and interop | [`@image`](./docs/en/native-image.md), [`@pdf`](./docs/en/native-pdf.md), [`@uikit`](./docs/en/native-uikit.md), [`@c`](./docs/en/native-c-ffi.md), [`@js`](./docs/en/native-js.md), [`@container`](./docs/en/native-container.md), [`@ai`](./docs/en/native-ai.md), [`@browser`](./docs/en/native-browser.md) |

### From outcomes to recovery

```mikasa
import { Effect } from @effect

func main() {
    failed = Effect::fail(7)
    recovered = failed.recover(Effect::succeed(42))
    println(recovered.value)
}
```

Run with `mikasa run --services main.mika`. Output: `42`. The [Effect API](./docs/en/native-effect.md) includes [generic Fx plans with captured Mikasa closures](./examples/native/effect_generic.mika). Return [owned FxFn closures and FxPlan values](./examples/native/effect_escaping.mika) from factories and match structured results. Use EffectRuntime for stateful tasks, queues and services.

### Real network messaging

```mikasa
import { Publisher, Subscriber } from @pubsub

func main() {
    publisher = Publisher::bind("127.0.0.1:0")
    subscriber = Subscriber::connect(publisher.address(), 2000)
    if subscriber.subscribe("news/", 2000) == 0 {
        if publisher.publish("news/local", "hello") == 1 {
            println(subscriber.next_text(2000))
        }
    }
    subscriber.close()
    publisher.close();
}
```

Run with `mikasa run --services main.mika`. Output: `hello`. This uses real loopback TCP sockets and a confirmed subscription; `next_text` manages its temporary message buffers. For status-bearing results, binary data and timeout handling, see [PubSub](./docs/en/native_services_pubsub.md) and [Events](./docs/en/native-events.md).

### Applications and interfaces

<div align="center">
  <a href="https://liy77.github.io/mikasa/docs/native-uikit/">
    <img src="./site/assets/uikit-dashboard.png" width="520" alt="Mikasa UIKit dashboard rendered by Mocida's native UI controls: checkboxes, inputs, slider, tabs and scrollable content" />
  </a>
  <p><em>The programmatic UIKit example, rendered with Mocida.</em></p>
</div>

Build declarative `.mui` views with [MocidaUI](./docs/en/mui.md) or use [`@uikit` classes](./docs/en/native-uikit.md) from ordinary Mikasa source (the native renderer must be installed). Work with real pixels using [`@image`](./docs/en/native-image.md), or explore the interactive [image](https://liy77.github.io/mikasa/docs/native-image/) and [Effect](https://liy77.github.io/mikasa/docs/native-effect/) guides.

Interop is explicit: [trusted C scalar FFI](./docs/en/native-c-ffi.md) loads real libraries with a declared ABI, [`@js`](./docs/en/native-js.md) executes trusted local JavaScript/TypeScript through installed runtimes, and the Rust backend supports [Cargo integration](./docs/en/astra-cargo-bridge.md). These host integrations are not sandboxes.

## Built-in CLI utilities

Mikasa also includes compiled command-line tools. Compose them with ordinary shell pipes, without launching a separate jq, ripgrep or AWK executable.

```sh
mikasa jq -r '.name' users.jsonl
mikasa grep -F 'WARN' application.log
mikasa sed 's/WARN/WARNING/g' application.log
mikasa awk -F ',' '{print $2}' users.csv
mikasa fd -i --max-depth 2 log ./data
mikasa du ./data
```

The utilities implement documented subsets, not full drop-in replacements. [CLI guide](./docs/en/native-cli.md) · [Reproducible measurements](./docs/en/native-cli-benchmarks.md)

## Choose a backend

There are three primary execution paths; Astra also offers optional JIT.

| Backend | Execution model | When to use it |
| :--- | :--- | :--- |
| **Native AOT · default** | Direct Linux ELF / Windows PE x86-64 emission, without invoking Rust/Cargo or an embedded VM for the supported native subset | Standalone executables and low-overhead native programs |
| **Astra VM** | Interprets source or serialized `.ast` artifacts; checked ownership is an explicit mode | Scripting, portable VM artifacts and deterministic tests |
| **Rust** | Emits Rust source and a Cargo project | Rust ecosystem integration, supported features and Rust's ownership/toolchain checks |
| **Astra JIT · optional** | Verified in-process compilation through Wasmtime/Cranelift | Explicit JIT runs of the supported subset |

Native host integrations use real AOT machine code plus a broker; those programs are not freestanding. VM artifacts still require the Astra runtime. Rust output needs its toolchain for compilation. The SDK itself is implemented in Rust. See [backend safety](./docs/en/astra-safety.md), [shared native services](./docs/en/native-services.md) and [JIT](./docs/en/astra-jit.md).

## Benchmarks

Performance is measured by workload, backend, input and revision. The historical checked Linux x86-64 suite (Astra revision `798b673`, AMD EPYC 9V45, Rust 1.100.1, GCC 14.2.0) reported the following process-level runtime medians, including startup, with comparable checks:

| Workload | Mikasa native AOT | Rust | C23 |
| :--- | ---: | ---: | ---: |
| Recurrence | **35.30 ms** | 38.50 ms | 38.53 ms |
| Addition / subtraction | **5.34 ms** | 8.99 ms | 8.57 ms |
| Function calls | **60.90 ms** | 83.60 ms | 77.27 ms |
| Dependent vector traversal | 15.97 ms | 15.92 ms | 16.21 ms |

In the same historical suite, compiling the 512-function case took **4.18 ms** in Astra, **70.55 ms** in Rust and **57.44 ms** in C23. Build time excludes building the compilers themselves. These are selected results, not a universal ranking; the vector case is effectively a tie within measurement variation.

[Native compiler report and methodology](./docs/astra-benchmark-speed-follow.md) · [Latest CLI comparisons against jq, ripgrep, GNU awk and Blood utilities](https://liy77.github.io/mikasa/docs/benchmarks/#cli-tools) · [Raw receipts](./docs/benchmarks/)

## Project defaults

Use `mikasa config init` to generate an optional `mikasa.toml` with project and backend defaults. It does not replace `properties.kson`, which carries the Rust backend's project and dependency configuration. Use [`mikasa doctor`](./docs/en/cli-reference.md#mikasa-doctor) to inspect your environment and [native source locks](./docs/en/astra-native-lock.md) for reproducible builds. [Configuration guide](./docs/en/project-cli.md)

## Editors, testing and agents

- **Editor tooling:** [Mikasa LSP](./crates/mikasa-lsp/) and the [VS Code extension](./editors/vscode) provide language diagnostics, completion and navigation.
- **Checks:** `mikasa check`, `mikasa inspect --help`, `mikasa verify --help`, `mikasa proof --help`, and [Astra's development tools](./docs/en/astra-dev-tools.md).
- **AI coding agents:** install the [official Mikasa skills](./skills/README.md) with Node.js 20 or later, then follow the [agent workflow](./docs/en/agent-workflow.md) to verify the intended backend and actual output.

```sh
node scripts/install-skills.mjs --agent codex
```

For more useful examples, see the [language guide](https://liy77.github.io/mikasa/docs/language/) and [repository examples](./examples/). Full documentation is available in [English](./docs/en/) and [Português (Brasil)](./docs/pt-br/).

## Repository map

| Location | Responsibility |
| :--- | :--- |
| [`src/`](./src/) | Mikasa CLI, project orchestration and Rust transpilation |
| [`crates/mikasa-syntax/`](./crates/mikasa-syntax/) | Shared syntax, compile-time expressions and language checks |
| [`crates/mikasa-parser/`](./crates/mikasa-parser/) | Rust source lowering |
| [`crates/astra-vm/`](./crates/astra-vm/) | VM, native emitter, JIT and service runtime |
| [`crates/mikasa-lsp/`](./crates/mikasa-lsp/) · [`editors/`](./editors/) | Language server and editor integrations |
| [`std/`](./std/) · [`examples/`](./examples/) · [`docs/`](./docs/) | Libraries, runnable fixtures and guides |
| [`crates/mui-syntax/`](./crates/mui-syntax/) · [`crates/mui-codegen/`](./crates/mui-codegen/) · [`site/`](./site/) | MocidaUI tooling and documentation website |

[Architecture and subsystem boundaries](./docs/en/architecture.md)

## Contributing

The project is maintained by Liy and the Mikasa Authors. Open an issue for larger changes, then send a focused pull request with examples and tests for the intended backends.

```sh
git clone --recurse-submodules https://github.com/liy77/mikasa.git
cd mikasa
cargo test --locked --workspace --no-fail-fast
```

Use the [roadmap](./docs/TODO.md) and [changelog](./CHANGELOG.md) to follow ongoing work.

**Licensing:** This revision does not contain a repository-wide license declaration. Obtain permission before redistributing project code; third-party dependencies and assets retain their own terms (see the [site notices](./site/assets/third-party-notices.txt) for bundled artwork and media).

<div align="center">
  <sub>Mikasa · Astra · MocidaUI</sub>
</div>
