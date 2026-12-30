---
name: mikasa-toolchain
description: Contribute to the Mikasa/Astra compiler, transpiler, VM, CLI, editor tooling, or backend. Use for implementation changes and focused regression tests, not for ordinary app or UI development.
---

# Maintain the Mikasa toolchain

Use the smallest fixture that reproduces the affected entry point. Check the checkout's `AGENTS.md` when present. Keep Astra VM, direct native, JIT and the Rust transpiler distinct. `mikasa run` and `mikasa build` default to direct native. Use `--backend rust` for Rust emission tests and `--backend vm` for VM tests.

| Layer | Start here |
| --- | --- |
| Shared syntax, source selection, comptime, effect analysis | `crates/mikasa-syntax/` |
| Rust lowering and CLI | `crates/mikasa-parser/`, `src/main.rs`, `src/transpiler/` |
| Astra VM, CLI, bytecode, JIT and direct native | `crates/astra-vm/` |
| Editor diagnostics | `crates/mikasa-lsp/` |
| MocidaUI parsing and lowering | `crates/mui-syntax/`, `crates/mui-codegen/` |

Preserve locations when masking source, resolve active targets before imports, and retain public command/format compatibility unless migration is in scope. Don't add a Cargo or VM fallback to the direct native path. Keep generated outputs out of source changes.

Built-in library names come from hosted `std/native_*.mika` modules and the Astra `SERVICE_MODULES` table, generated in `crates/mikasa-syntax/build.rs`. Do not add a separate LSP allowlist for each new `@` library. Keep only alias spellings that differ from the file or service name in `builtin_imports.rs`. Format Mikasa sources with `mikasa format`. Project defaults belong in `mikasa.toml` and `properties.kson`; check them with `mikasa config`.

## Verify the affected route

With Rust and the repository submodule initialized, use the focused test for the changed behavior and then the actual CLI. Examples:

```sh
cargo test --locked -p mikasa-syntax -p mikasa-lsp
cargo test --locked -p mikasa --test mikasa_verify_cli
cargo test --locked -p astra-vm --test native_contract --test cli_native
cargo test --locked -p astra-vm --test test_services
```

Use `cargo test --locked --workspace --no-fail-fast` for cross-cutting changes. State which cases were skipped. For Rust/Wasm bridge changes, use the `wasm32-unknown-unknown` target where applicable. For benchmarks, compare shipped build modes and equivalent inputs and outputs; separate compiler time, artifact size and runtime. A microbenchmark is not end-to-end evidence.

Write examples and fixtures in Mikasa's own order: `func int add(a: int, b: int) { ... }`, never `func add(...) -> int`, and `total: int = 0`, never `let total: int = 0`. The compiler refuses the others; the rule is in `crates/mikasa-syntax/src/spelling.rs` of the Mikasa repository.
