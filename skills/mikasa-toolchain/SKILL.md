---
name: mikasa-toolchain
description: Maintain the Mikasa/Astra source repository: change compiler, transpiler, VM, language server, or CLI behavior and verify it with focused tests and benchmarks. Use for source-level toolchain contributions, not for merely writing Mikasa apps or building native user programs.
---

# Maintain the Mikasa toolchain

Work in the user's checkout. Identify the failing entry point, reproduce it
with a minimal fixture, and find the responsible layer before changing shared
code. Mikasa is the language; Astra VM, Astra native, and the Rust transpiler
are distinct backends.

| Change | Start in the checkout |
| --- | --- |
| Shared lexical/AST semantics, config, comptime, capability checks | `crates/mikasa-syntax/` |
| Rust lowering | `crates/mikasa-parser/` |
| Rust transpilation CLI, dependency resolution, project output | `src/main.rs`, `src/transpiler/` |
| Astra CLI, interpreter, artifact, Wasm or direct native | `crates/astra-vm/` |
| Mikasa editor diagnostics or incremental LSP edits | `crates/mikasa-lsp/` |
| MocidaUI parsing/lowering | `crates/mui-syntax/`, `crates/mui-codegen/` |

Keep target selection before import resolution. Preserve source locations
when masking inactive source or lowering compile-time expressions. Native
emission must not gain a Cargo/linker fallback or new unsafe code; do not
conflate its direct machine output with the optional Wasm bridge. Preserve
historical aliases, public flags, and compatibility environment settings unless
their migration is part of the request. Keep generated `dist/` and `target/`
files out of source changes.

## Verify at the affected boundary

These commands assume the repository's submodules are initialized and a Rust
toolchain is available. Use the smallest relevant suite first:

```sh
cargo test --locked -p mikasa-syntax -p mikasa-lsp
cargo test --locked -p mikasa --test transpiler_config --test transpiler_interop --test transpiler_perf
cargo test --locked -p astra-vm --test native_contract --test native_codegen --test cli_native
cargo test --locked -p astra-vm --test config_cli --test capability_cli --test developer_tools_cli --test test_services
```

For Rust-bridge changes, install the toolchain's
`wasm32-unknown-unknown` target if needed and run `cargo_bridge` / `wasm_runtime`
as applicable. Do not claim a green cross-runtime test when a test skipped for
missing tooling. Finish cross-cutting changes with
`cargo test --locked --workspace --no-fail-fast` and run the actual affected CLI.

For performance changes, compare release builds before/after with identical
inputs and targets. Separate cold/warm CLI wall time, compiler phases, output
size and generated runtime. Use interleaved runs, medians/tails, and an output
or diagnostics equivalence check; never present a microbenchmark as an
end-to-end speedup. For native checked arithmetic include overflow, zero
division and `i64::MIN / -1` in parity regressions. No Python is needed for the
commands above.
