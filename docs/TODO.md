# Backlog and roadmap

> Updated: 2026-11-23. Backlogs are organized by product.

| Backlog | Scope |
| --- | --- |
| [Mikasa](TODO-mikasa.md) | The `mikasa` transpiler, syntax, LSP, MUI code generation, and `mika_import!` |
| [Astra](TODO-astra.md) | The `astra` VM, Wasm interoperability, and `astra-gui` |

See the [Astra VM README](../crates/astra-vm/README.md), [MUI guide](mui.md), and
[Astra GUI README](../astra-gui/README.md).

## High-priority summary

### Mikasa

- ~~Generic function parameters (`func<T> name(x: T)`).~~
- ~~Reactive MUI structure for `if`, `for`, and `match`.~~
- ~~Handlers and basic effects (M3/M4).~~
- The `?:` ternary inside `${expr}`, and LSP inlay hints, rename, and code actions.

### Astra

- ~~Wasm ABI for strings and `Vec<i64>` (pointer and length).~~
- ~~Short-circuit evaluation for `&&` and `||`.~~
- Wasm phase 3 (structs and `Option`), WASI, GUI output streaming, and packaging.

See the linked backlogs for details and checklists.

## Completed work

| Item | Area |
| --- | --- |
| `.mika` and `.ast` extensions and Mikasa/Astra branding | Both |
| `mikasa init\|install\|upgrade` without Cargo | Mikasa |
| `import("file.mika")` and `mika_import!` | Mikasa |
| Rust via Wasm, automatic wrapping of `pub fn`, and `f64` | Astra |
| `cstd`/`mika` interpreted from `std/cstd.mika` | Astra |
| Portable `.ast`/`.loy` artifact and `astra check` | Astra |
| Astra GUI (Mikasa UI and backend) | Astra |
