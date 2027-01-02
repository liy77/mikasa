# What each backend checks

[Portuguese edition](pt-br/astra-safety.md)

**Native Astra, the Astra VM, and the transpiler do not provide the same guarantees.** Use `astra check --native` to validate the subset accepted by the native backend. The [Mikasa × Rust × C benchmark](astra-rust-c-benchmark.md) compares programs with identical overflow semantics; it neither measures memory safety nor proves the type systems equivalent.

| Path | Verifiable guarantees | Limit |
| --- | --- | --- |
| Native AOT | Checked `i64` operations, scalar types, interval refinements, and [local borrows through the last reachable use](astra-ownership.md), including reborrows. Also runs `defer`, `guard`, `auto`, scalar and field contracts, `int`/`bool` invariants, records, enums, tuples, class methods, `Option` returns, `Option` of records, `if let`, vector `for`, and simple `map`/`filter`. Rejects unsupported code. The x86-64 static compiler allows an `unsafe` block, which adds raw memory: `mem_alloc(bytes)`, `mem_free(address, bytes)`, `mem_read(address)`, `mem_write(address, value)` and their `_byte` forms. An address is an `int` and nothing about it is checked. `mikasa build FILE.mika -o NAME.obj` (or `.o`, with `--target linux-x86_64` for ELF) writes a relocatable object whose symbols are the functions, for C to link: up to four `int` or `bool` parameters, no text, output or collections, and a failed check traps. `Pure<T>` checks the call graph for tracked effects, including sealed atomic, sync, clocks, process and I/O operations. Direct x86-64 AOT supports real OS threads, scoped owners and checked bounded synchronization; see [concurrency](concurrency.md). | No general model of arbitrary shared heap ownership, generic Rust traits/guards, pointers, or FFI. Direct AOT supports scalar IEEE f32/f64 arithmetic, comparisons, numeric casts and basic math methods; see [numeric helpers](stdlib-numeric.md). General float aggregates and contracts remain restricted. Some bounded file and JSON operations work in direct AOT; shared file/stream state is rejected in native worker programs, numeric IPv4 clients and OS process/environment use named native byte-bank operations; other networking/host libraries require their supported profiles. See [native I/O](astra-native-streams.md). Proofs apply to supported operations and targets. |
| Astra VM | Runtime-managed values; integer arithmetic and index accesses are checked. Errors in `abs` and `sum` do not yield truncated release results or host panics in development. Formatting terminates even on cyclic references. | Shared VM objects do not implement Rust's borrow checker. Formatting a cycle does not free its memory. VM code and modules can use host services; the VM is not a sandbox. |
| Astra JIT | Validates and compiles the accepted subset into a WebAssembly module executed by Wasmtime. Arithmetic remains checked and the fuel allowance resets on every call. The same source lowering as native AOT covers records, `Option`, methods, contracts, and the other checked forms above. JIT also accepts floats. | Fuel does not measure wall-clock time. This does not imply Rust parity for every type or authorize running untrusted sources or dependencies. |
| Transpiler | Cargo compilation applies Rust's checks to generated code. Explicit `#[needs(...)]` contracts check tracked operations in annotated callers. | Generating Rust alone does not run Cargo's checks. The transpiler still supports interop and `unsafe` constructs; calling an external library from Mikasa does not make it safe. |

Astra's source paths also check `#[needs(...)]`. It is a static contract for effects known to the checker, not an operating-system permission. To verify each backend's result, exercise its actual entry point, not just the parser:

```sh
cargo test --locked -p astra-vm --test native_contract --test native_codegen
cargo test --locked -p astra-vm --test cli_run --test capability_cli
cargo test --locked --release -p astra-vm --test cli_run
```

<a id="antes-de-declarar-paridade-com-rust"></a>

## Before claiming parity with Rust

- For native code, extend the subset with a typed representation of aggregates and heap values and check moves, borrows, and destruction throughout control flow. For each feature, test both accepted programs and those that should be rejected before emission.
- For interoperability, specify the boundary between checked code and external dependencies. Importing Cargo via the Wasm bridge or transpiler does not provide a native Rust ABI.
- To extend the [JIT](astra-jit.md) beyond scalars, test each new type and operation against AOT and the VM, including the error path. AOT produces an executable; JIT pays a setup cost before the first call.
