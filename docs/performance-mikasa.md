# Measuring Mikasa performance

Measure startup, compilation, file writes, and execution separately. ELF execution time, code generation on an existing AST, and the full `astra check --native` command are not the same measurement. On the Rust path, `mikasa build --backend rust` without an explicit Cargo build measures project generation; compiling Rust dependencies for the first time has a separate cost.

## Astra: resolving bundled library imports

For each program and target, the loader parses each bundled module once and moves each required definition to the final AST once. There is no disk cache or reuse between targets or processes. A later named import can still select another function, and a missing name remains an error even if the module is already cached.

```sh
cargo run --release --locked -p astra-vm --example vm_imports_bench -- \
    /caminho/astra-anterior /caminho/astra-novo
```

The benchmark requires matching output, alternates binary execution order, and measures the CLI including process startup. It compares one `jq` import with 500 identical imports, the latter deliberately a stress case. On Linux, the medians were About 2.6 ms for one import (no measured gain) and 287 ms to 6.9 ms for 500. The `.ast` artifacts in the 500-import case were identical byte for byte.

## Recommended checks

```sh
cargo test --locked --workspace --no-fail-fast
cargo test --locked -p astra-vm -p mikasa-syntax -p mikasa-lsp
```

Test conditional imports, local paths, type and capability errors, artifacts without source, aliases, and module precedence. For Cargo interop, compare VM output to transpiler output and verify the `.ast` can still run with Cargo off `PATH` once the module has been built. For x86-64, compare bytes and output across revisions, and retain tests for integer limits and traps. For editor checks, use a JSON-RPC LSP session with changing document versions and UTF-16 positions, not just parser unit tests.

## Results for this round (Linux, release builds)

| Operation | Measured case | Previous → new median |
| --- | --- | --- |
| Complete native build, including writing the ELF | About 1,800 functions, about 129 KB | 49.6 → 22.0 ms |
| Complete native build | About 824 KB, functions with many locals | 456 → 214 ms |
| Native code generation with an existing AST | About 1,800 simple functions | 1.10 → 0.67 ms |
| Program parser in isolation | About 128 KB | 29.08 → 10.71 ms |
| Lexer on a long line | Stress fixture | 25.31 → 4.00 ms |
| Transpiler `mikasa check` | 1,800 functions, full CLI | 645 → 159 ms |
| Transpiler `mikasa run` | Small program, dependencies already built | 42.8 → 25.9 ms |
| LSP diagnostics for a single edit | 900 functions, JSON-RPC over stdio | 21.59 → 9.07 ms |
| LSP semantic tokens without editing | Same document, populated cache | 18.69 → 1.34 ms |
| LSP burst of 51 edits | Same document, through the final diagnostic | 1,342 → 26.7 ms (51 → 1 publication) |
| Wasm repeated scalar calls | Existing instance; excludes Cargo build | About 160 → 82 ns |
| Wasm round trip for a 64-integer vector | Rust/Wasm, no reinstantiation | About 1.60 → 0.84 µs |

These timings are for specific workloads, not latency guarantees for every program. An LSP edit burst does not represent the cost of analyzing 51 versions: the editor now publishes analysis for the newest version, omitting obsolete intermediate results. The Wasm benchmark measures the runtime boundary, not Cargo compile time or gains from JIT. The string variant showed no consistent improvement in this test.

The transpiler now makes a linear lint pass, limits parallelism among independent modules, and calls `cargo run` once in normal mode without first calling `cargo build`. The check measurement excludes Cargo time. Gains may not show up in a single-file build; measure packages with cold and warm caches as well. In the integrated repeat run, the cold package changed from 334 to 314 ms with substantial variation among samples, and an edit to one of its 40 modules was effectively unchanged. Generated Rust and diagnostic text were identical byte for byte.

New benchmarks:
`node crates/mikasa-lsp/benches/stdio.cjs /caminho/mikasa-lsp 900 24`,
`cargo run --release --locked -p mikasa-syntax --example syntax_bench`,
and `cargo run --release --locked -p astra-vm --example wasm_bridge_bench -- crates/astra-vm/examples/fixtures/wasm_bridge_rich.rs 60000`.
For the last one, prepare Rust's `wasm32-unknown-unknown` target so the fixture compiles outside the measured window.

## Astra VM: calls without copying the function tree

The VM shares immutable definitions rather than copying the body on every call. Scopes, parameters, and local values remain separate for each call. The microbenchmark below measures VM execution only: parsing and loading happen before timing starts.

```sh
CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo run --locked -p astra-vm --example vm_calls_bench
```

Linux x86-64, AMD EPYC 9V74, pinned to one core, unoptimized Cargo dev profile, 20,000 calls per sample and 21 samples after warm-up:

| Function body | Previous median | New median | Reduction |
| --- | ---: | ---: | ---: |
| One statement | 99.86 ms | 85.23 ms | 14.7% |
| 24 statements | 710.13 ms | 579.66 ms | 18.4% |

The p95 fell from 117.14 to 115.86 ms in the first case and from 801.42 to 630.93 ms in the second. This is not a measure of the native compiler or total startup or compilation time.

## LSP: hover documentation without scanning the file

The server reads comments adjacent to a declaration directly from the document structure instead of scanning earlier lines on each hover. Protocol tests still validate UTF-16 positions and incremental edits.

```sh
cargo build --locked --release -p mikasa-lsp
node crates/mikasa-lsp/benches/stdio.cjs target/release/mikasa-lsp 2400 24
```

In the local benchmark over the real stdio protocol (release build), the median after warm-up for a documented hover near the end of a 166 KB file with 2,400 functions fell from 0.662 ms to 0.090 ms. The first measured hover fell from 1.034 ms to 0.348 ms. With 900 functions, the median after warm-up fell from around 0.338 ms to 0.125 ms. These figures apply to that hover, not compilation or every server request.

## Astra VM: collection formatting

Vectors, tuples, structs, and enums write directly to the formatting destination instead of allocating a separate string for every item. Cyclic references appear as `<cycle>`. Sharing a value without forming a cycle does not change the output.

```sh
cargo run --locked --release -p astra-vm --example vm_value_display_bench
```

Linux x86-64, AMD EPYC 9V74, logical CPU 8: same fixture at commit `64074bb` and the optimized revision (release builds, before/after/after/before order, 21 samples after warm-up per run):

| Workload | Previous median range | New median range |
| --- | ---: | ---: |
| Formatting a vector of 4,096 integers 128 times | 27.30–27.71 ms | 10.31–10.33 ms |
| Formatting an enum with 64 tuples and shared vectors 128 times | 28.65–28.75 ms | 10.49–10.70 ms |

Size and checksum matched. This measures formatting of already constructed values, not parsing, I/O, or command execution.
