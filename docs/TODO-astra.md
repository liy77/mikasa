# Astra backlog

> Covers the Astra VM (`astra` and `crates/astra-vm`), Wasm interoperability,
> and the GUI (`astra-gui`). Updated: 2026-12-03.
>
> See the [roadmap](TODO.md), [Mikasa backlog](TODO-mikasa.md), and
> [VM README](../crates/astra-vm/README.md).

## High priority

- [x] **Extended Wasm ABI:** `String`, `&str`, and `Vec<i64>` via a guest bump
  allocator and pointer/length pairs (`wasm.rs` wrapper and host memory).
  Does not yet cover WASI I/O.
- [ ] **Wasm phase 3:** structs, additional `Option`/`Result` combinations,
  traits, and Cargo crates (Component Model and `wit-bindgen`).
- [ ] **Closure cycles:** a binding that stores a closure in its own captured
  `Env` creates an `Rc` cycle. Restructure capture without breaking closures
  that escape their original scope.
- [x] **Short-circuit `&&` and `||`:** `interp.rs` evaluates the right-hand
  side only when needed.

## Medium priority

- [ ] **`astra repl`:** interactive loop (the VM design lists this as a next step).
- [ ] **Interpreter generics and traits:** currently type-erased and lenient.
  Align with the transpiler once generic parameters are available.
- [ ] **Astra GUI** (`astra-gui/`):
  - [ ] Stream output line by line.
  - [ ] Recent file history.
  - [ ] Structured error panel.
  - [ ] Package `.app` and `.exe` with icons (`packaging/` and `make-app.sh`).
- [ ] **`astra check` output:** filter and format raw Miri output.
- [x] **Wasm cache:** includes the Rust compiler version, flags, and ABI version
  in the key.

## Lower priority

- [x] **Cranelift scalar JIT:** optional backend separate from the tree-walking VM.
- [ ] **Expand the JIT:** aggregate types, libraries, and test infrastructure
  for more IR forms and targets.
- [ ] **User docs:** Astra quick start (`astra run|build|check` and `mikasa vm`).
- [ ] **Release:** add macOS notarization and updater assets to
  `scripts/release-astra.py`, aligned with the GUI updater.

## Recently completed

| Item | Notes |
| --- | --- |
| Rust `.rs` via Wasm (`i64`, `i32`, `bool`, and `f64`) | `crates/astra-vm/src/wasm.rs` |
| Automatic wrapping of `pub fn` without `extern "C"` | Wasm interoperability |
| `import *` and `from "./foo.rs"` | Loader |
| `import("file.mika")` in the interpreter | AST merge |
| `.ast` or `.loy` artifact with embedded Wasm | `astra build` |
| Astra GUI in Mikasa (`astra.mika` and `backend.mika`) | Thin Rust host |
| `astra` CLI binary | Legacy aliases where applicable |
| `tests/mikasa/` and the `astra-vm` `mikasa_suite` | Language, standard library, file imports, and Rust Wasm |
| MUI docs and HIG | `docs/mui.md` |
| Headless GUI and `--shot` | `MOCIDA_WINDOW_HIDDEN` and `MOCIDA_SHOT_*` |
| Dark HIG styling and icon templates | `astra.mika` and `assets/icons/` |
| Absolute Mocida paths in the host | `register_assets` |
