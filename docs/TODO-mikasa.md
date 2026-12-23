# Mikasa backlog

> Covers the `mikasa` transpiler, syntax, LSP, and Rust bridge.
> Updated: 2026-11-23.
>
> See the [roadmap](TODO.md) and [Astra backlog](TODO-astra.md).

## High priority

- [x] **Generic function parameters:** `func<T> name(x: T)` → `fn name<T>(…)`
  (tokenizer and parser; tests in `tests/func_generics.rs`).
- [x] **MUI code generation for reactive `if`, `for`, and `match`:** rebuild
  `__seed` and `__dirty`, and subscribe (in `mui-codegen`; spec dated 2026-06-17).
- [x] **Live handlers and reactivity (M3/M4):** handlers and effects for
  integers, strings, and lists; more complex conditional effects remain.
- [ ] **`?:` ternary inside `${expr}`:** the ternary rewrite does not handle it.

## Medium priority

- [ ] **Type aliases:** `type Foo = Bar<T>` does not lower correctly in
  `static` or `as`.
- [ ] **`obj?.field`:** returns `Option<&T>`. Explain or simplify `.clone()`
  when needed.
- [ ] **mikasa-lsp:** `inlayHints`, auto-import `codeAction`, and `rename`.
  Formatting already exists, as does unused and undefined local analysis
  via `analyze` (since 2026-11-30).
- [ ] **mui-lsp:** `inlayHints` for `signal`, import `codeAction`, view rename,
  and invalid property diagnostics.
- [x] **Scope and unused-variable analysis:** `mikasa-syntax::analyze` and LSP hints.
- [ ] **Polish `mika_import!`:** generalize newline-as-comma handling in
  streaming transpilation (currently a heuristic in `transpile_as_module`)
  and align the parser output.
- [ ] **Turbofish in expressions:** `foo::<T>()` (separate specification).
- [ ] **`mika` vs. `cstd` standard library:** finish migrating docs and
  examples to `from mika`.

## Lower priority

- [ ] **User docs:** Mikasa quick start in `docs/INSTALL.md` and `README.md`
  (`mikasa init|run|vm|install|upgrade`, `import("…")`, and `mika_import!`).
- [ ] **Windows installer GUI:** update PATH via `winreg` and
  `WM_SETTINGCHANGE` end to end.
- [ ] **CI and hooks:** keep formatting and Clippy passing; reduce legacy
  `#![allow(...)]` attributes in `src/main.rs`.

## Recently completed

| Item | Notes |
| --- | --- |
| `.mika`, `.ast`, `.mklib`, and `.mipkg` extensions | Legacy `.crs` and `.loy` files still load |
| `mikasa init`, `install`, and `upgrade` | Does not require Cargo |
| `import("file.mika")` | Dynamic file inclusion |
| `mika_import!("file.mika")` | `crates/mika-import` for Rust hosts |
| Mikasa branding (`mikasa` binary) | `cforge` remains a legacy alias |
| `tests/mikasa/` suite and `tests/run_all.py` | Language, standard library, file imports, and Rust Wasm |
