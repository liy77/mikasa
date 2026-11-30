# Mikasa — TODO

> Backlog do **transpilador** (`mikasa` / `cforge`), sintaxe, LSP e bridge Rust.
> Atualizado: 2026-11-23.
>
> Índice geral: [`TODO.md`](./TODO.md) · Astra: [`TODO-astra.md`](./TODO-astra.md)

---

## Alta

- [x] **Genéricos em parâmetros de função** — `func<T> name(x: T)` → `fn name<T>(…)`
  (tokenizer + parser; testes em `tests/func_generics.rs`).
- [x] **MUI codegen — `if` / `for` / `match` estruturais reativos** — rebuild `__seed`/`__dirty`
  + subscribe (já em `mui-codegen`; spec 2026-06-17).
- [x] **Handlers + reatividade live (M3/M4)** — handlers + effects int/str/list; gaps menores
  (effects condicionais complexos) ficam em média.
- [ ] **`?:` ternary dentro de `${expr}`** — não passa pelo rewrite de ternário.

---

## Média

- [ ] **Aliases de tipo** — `type Foo = Bar<T>` não lowera bem em `static` / `as`.
- [ ] **`obj?.field`** — devolve `Option<&T>`; documentar / facilitar `.clone()` quando preciso.
- [ ] **mikasa-lsp** — `inlayHints`, `codeAction` (auto-import), `rename` (formatting já
  existe; unused/undefined locals via `analyze` desde 2026-11-30).
- [ ] **mui-lsp** — `inlayHints` de `signal`, `codeAction` de import, `rename` de view,
  props inválidas.
- [x] **scope / unused-var analysis** — `mikasa-syntax::analyze` + LSP hints.
- [ ] **`mika_import!` polish** — newline-as-`,` no transpile streaming ainda precisa de
  polish genérico (hoje há heurística em `transpile_as_module`); alinhar emit do parser.
- [ ] **Turbofish em expressões** — `foo::<T>()` (spec próprio).
- [ ] **Stdlib `mika` vs `cstd`** — completar migração de docs/exemplos para `from mika`.

---

## Baixa / polish

- [ ] **Docs de usuário** — `docs/INSTALL.md` / `README.md`: quick start Mikasa
  (`mikasa init|run|vm|install|upgrade`), `import("…")`, `mika_import!`.
- [ ] **installer-gui Windows** — PATH via `winreg` + `WM_SETTINGCHANGE` end-to-end.
- [ ] **CI / hooks** — manter fmt+clippy verdes; reduzir `#![allow(...)]` legado em `src/main.rs`.

---

## Feito recentemente (referência)

| Item | Notas |
| --- | --- |
| Extensões `.mika` / `.ast` / `.mklib` / `.mipkg` | legado `.crs`/`.loy` ainda carrega |
| `mikasa init` / `install` / `upgrade` sem cargo | CLI cargo-free |
| `import("arquivo.mika")` | include dinâmico de arquivo |
| `mika_import!("arquivo.mika")` | crate `crates/mika-import` para hosts Rust |
| Branding Mikasa (bin `mikasa`) | `cforge` permanece como alias/histórico |
| Suite `tests/mikasa/` + `tests/run_all.py` | linguagem, stdlib, file import, rust wasm |
