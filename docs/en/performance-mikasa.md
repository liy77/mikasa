# Measuring Mikasa performance

[Português (Brasil)](../pt-br/performance-mikasa.md)

Measure startup, compilation, disk writes, and execution separately. ELF execution time, core code generation over an existing AST, and `astra check --native` time are different measurements. In the Rust path, `mikasa build --backend rust` without an explicit Cargo build measures project generation; the initial compilation of Rust dependencies has its own cost.

## Astra: resolving bundled library imports

For each program and target, the loader parses each bundled module once and moves each needed definition into the final AST once. There is no disk cache or reuse across targets or processes. A later named import can still select another function, and an unknown name remains an error even if the module is cached.

```sh
cargo run --release --locked -p astra-vm --example vm_imports_bench -- \
    /caminho/astra-anterior /caminho/astra-novo
```

The benchmark requires identical output, alternates binary order, and times CLI invocation including process startup. It compares one `jq` import with 500 identical imports, a deliberate stress test. On Linux the medians were ~2.6 ms for one import (no measured gain) and 287 → 6.9 ms for 500. The .ast artifacts for 500 imports were byte-for-byte identical.

## Recommended checks

```sh
cargo test --locked --workspace --no-fail-fast
cargo test --locked -p astra-vm -p mikasa-syntax -p mikasa-lsp
```

Test conditional imports, local paths, type and capability errors, source-free artifacts, aliases, and module precedence. For Cargo interoperability, compare VM and transpiler output and confirm the .ast still runs without Cargo on PATH once the module is built. For x86-64, compare bytes and output across versions and retain integer boundary and trap tests. For editing, also test a JSON-RPC LSP session with version changes and UTF-16 positions, not only parser unit tests.

## Results for this round (Linux release builds)

| Operation | Benchmark case | Old → new median |
| --- | --- | --- |
| Full native build including ELF write | ~1,800 functions, ~129 KB | 49.6 → 22.0 ms |
| Full native build | ~824 KB, functions with many locals | 456 → 214 ms |
| Native codegen with prebuilt AST | ~1,800 simple functions | 1.10 → 0.67 ms |
| Isolated program parser | ~128 KB | 29.08 → 10.71 ms |
| Lexer, long line | stress fixture | 25.31 → 4.00 ms |
| Transpiler `mikasa check` | 1,800 functions, full CLI | 645 → 159 ms |
| Transpiler `mikasa run` | small program, dependencies already built | 42.8 → 25.9 ms |
| LSP, single-edit diagnostics | 900 functions, JSON-RPC over stdio | 21.59 → 9.07 ms |
| LSP, semantic tokens without edits | same document, warm cache | 18.69 → 1.34 ms |
| LSP, burst of 51 edits | same document, through final diagnostics | 1,342 → 26.7 ms (51 → 1 publication) |
| Wasm, repeated scalar call | existing instance, excluding Cargo build | ~160 → 82 ns |
| Wasm, 64-integer vector round trip | Rust/Wasm, without reinstantiation | ~1.60 → 0.84 µs |

These are specific workloads, not latency guarantees for all programs. LSP burst time is not the cost of analyzing 51 versions: the editor publishes the analysis of the latest version without applying stale intermediate versions. The Wasm benchmark measures the runtime boundary, not Cargo compilation or a JIT speedup. Strings showed no consistent improvement in this test.

The transpiler now counts linearly for linting, limits parallelism across independent modules, and uses one `cargo run` in normal mode rather than running `cargo build` first. The check result does not measure Cargo time. Gains do not always appear in a single-file build; measure cold and warm package builds too. In the integrated rerun, the cold package went from 334 to 314 ms with substantial sample variation, and editing one of 40 modules was nearly unchanged. Generated Rust and diagnostics used in the comparison were byte-for-byte identical.

New benchmarks: `node crates/mikasa-lsp/benches/stdio.cjs /caminho/mikasa-lsp 900 24`, `cargo run --release --locked -p mikasa-syntax --example syntax_bench`, and `cargo run --release --locked -p astra-vm --example wasm_bridge_bench -- crates/astra-vm/examples/fixtures/wasm_bridge_rich.rs 60000`. For the last one, prepare the Rust target `wasm32-unknown-unknown` to compile the fixture outside the timing window.

## Astra VM: calls without copying the function tree

The VM shares immutable definitions rather than copying each function body per call. Scopes, parameters, and locals remain separate for each call. The microbenchmark measures only VM execution: parsing and loading happen before timing.

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo run --locked -p astra-vm --example vm_calls_bench
```

Linux x86-64, AMD EPYC 9V74, pinned to one core, unoptimized Cargo dev profile, 20,000 calls per sample, and 21 warmed samples:

| Function body | Before (median) | After (median) | Reduction |
| --- | ---: | ---: | ---: |
| One statement | 99.86 ms | 85.23 ms | 14.7% |
| 24 statements | 710.13 ms | 579.66 ms | 18.4% |

The p95 fell from 117.14 to 115.86 ms in the first case and 801.42 to 630.93 ms in the second. This does not measure native compilation, total startup, or total compilation time.

## LSP: hover documentation without scanning the file

The server reads comments adjacent to the declaration from the document structure instead of rescanning preceding lines on each hover. Protocol tests still validate UTF-16 positions and incremental edits.

```sh
cargo build --locked --release -p mikasa-lsp
node crates/mikasa-lsp/benches/stdio.cjs target/release/mikasa-lsp 2400 24
```

In a local benchmark over the real stdio protocol (release build), documented hover at the end of a 166 KB file with 2,400 functions improved from 0.662 to 0.090 ms warmed median. The first measured hover went from 1.034 to 0.348 ms. With 900 functions, the warmed median went from approximately 0.338 to 0.125 ms. This is that hover request, not compilation or all server requests.

## Astra VM: formatting collections

Vectors, tuples, structs, and enums write directly to the formatting destination instead of creating an intermediate string for each item. Cyclic references display as `<cycle>`; sharing a value without forming a cycle does not change the output.

```sh
cargo run --locked --release -p astra-vm --example vm_value_display_bench
```

Linux x86-64, AMD EPYC 9V74, logical CPU 8, same fixture on commit `64074bb` and the optimized version (release builds, before/after/after/before order, 21 warmed samples per run):

| Workload | Before (range of medians) | After (range of medians) |
| --- | ---: | ---: |
| 128 formats of a 4,096-integer vector | 27.30–27.71 ms | 10.31–10.33 ms |
| 128 formats of an enum with 64 tuples and shared vectors | 28.65–28.75 ms | 10.49–10.70 ms |

Size and checksum matched. This measures formatting already-built values, without parsing, I/O, or command execution.
