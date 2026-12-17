# Astra — TODO

> Backlog da **VM** (`astra` / `crates/astra-vm`), wasm interop e GUI (`astra-gui`).
> Atualizado: 2026-12-03.
>
> Índice geral: [`TODO.md`](./TODO.md) · Mikasa: [`TODO-mikasa.md`](./TODO-mikasa.md)
> README da VM: [`crates/astra-vm/README.md`](../crates/astra-vm/README.md)

---

## Alta

- [x] **Wasm ABI rica** — `String` / `&str` / `Vec<i64>` via guest bump alloc + ptr+len
  (`wasm.rs` wrapper + host Memory). WASI I/O ainda não.
- [ ] **Wasm Fase 3** — structs, outras combinações de `Option`/`Result`,
  traits e crates Cargo (Component Model / `wit-bindgen`).
- [ ] **Ciclos de closures** — bindings que guardam uma closure no próprio
  `Env` capturado formam um ciclo de `Rc`. Reestruturar captura sem quebrar
  closures que escapam do escopo.
- [x] **`&&` / `||` short-circuit** — `interp.rs` (rhs só avalia quando necessário).

---

## Média

- [ ] **`astra repl`** — loop interativo (design da VM lista como próximo passo).
- [ ] **Generics / traits no interpreter** — hoje type-erased / lenient; alinhar com
  o transpiler quando genéricos de parâmetro existirem.
- [ ] **Astra GUI** (`astra-gui/`):
  - [ ] Output streaming (linha a linha).
  - [ ] Histórico de arquivos recentes.
  - [ ] Painel de erros estruturado.
  - [ ] Packaging `.app` / `.exe` com ícone (`packaging/`, `make-app.sh`).
- [ ] **`astra check` UX** — filtrar/formatar saída crua do Miri.
- [x] **Cache wasm** — inclui versão do rustc, flags e versão da ABI na chave.

---

## Baixa / polish

- [x] **Cranelift JIT escalar** — backend opcional, separado da VM tree-walk.
- [ ] **Ampliar o JIT** — tipos compostos, bibliotecas e infraestrutura de testes
  para novas formas de IR e alvos.
- [ ] **Docs de usuário** — quick start Astra (`astra run|build|check`, `mikasa vm`).
- [ ] **Release** — `scripts/release-astra.py`: notarização macOS / assets de update
  alinhados ao updater da GUI.

---

## Feito recentemente (referência)

| Item | Notas |
| --- | --- |
| Rust `.rs` via wasm (`i64`/`i32`/`bool`/`f64`) | `crates/astra-vm/src/wasm.rs` |
| Auto-wrap de `pub fn` (sem `extern "C"`) | ergonomia do spec wasm |
| `import *` / `from "./foo.rs"` | loader |
| `import("file.mika")` no interpreter | merge AST |
| Artefato `.ast` / `.loy` + wasm embutido | `astra build` |
| GUI 100% Mikasa (`astra.mika` + `backend.mika`) | host Rust fino |
| Binário CLI `astra` | alias histórico `astra` onde ainda existir |
| Suite `tests/mikasa/` + `astra-vm` `mikasa_suite` | linguagem + stdlib + file import + rust wasm |
| Docs MUI + HIG | `docs/mui.md` |
| GUI headless + `--shot` | `MOCIDA_WINDOW_HIDDEN` / `MOCIDA_SHOT_*` |
| GUI HIG dark + ícones template | `astra.mika`, `assets/icons/` |
| Paths absolutos mocida no host | `register_assets` |
