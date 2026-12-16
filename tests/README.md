# Testes Mikasa / Astra

## Rodar sem Python

```sh
cargo test --locked --workspace --no-fail-fast
cargo test --locked -p mikasa --test transpiler_config --test transpiler_interop --test transpiler_perf
cargo test --locked -p astra-vm --test mikasa_suite
```

O teste `mikasa_suite` usa o binário compilado pelo Cargo e executa os arquivos
da suíte de linguagem. Os testes com interop Rust para Wasm usam o target
`wasm32-unknown-unknown` (instale com `rustup target add wasm32-unknown-unknown`).

## Suite de linguagem (`tests/mikasa/`)

Cada arquivo `NN_*.mika` importa `harness.mika` (`check` / `check_eq` / `summary`)
e termina com `exit(1)` se algum assert falhar.

| Arquivo | Cobertura |
| --- | --- |
| `01_basics` | aritmética, bool, string, assign |
| `02_operators` | comparação, unary, ternary, `++`/`--` |
| `03_control` | if/else, while, for, loop/break/continue |
| `04_functions` | call, multi-arg, recursão |
| `05_collections` | arrays, tuples |
| `06_strings` | len, upper, interpolação |
| `07_match_option` | match, Option, Result |
| `08_structs` | struct fields |
| `09_closures` | map/filter |
| `10_mika_stdlib` | **cada** fn headless de `mika`/`cstd` |
| `11_file_import` | `import("…")` + nested |
| `12_rust_interop` | `import { fib } from` `.rs` via wasm |
| `13_reflect` | reflexão nativa sobre structs Astra |
| `14_rust_values` | `Option`, `Result` e vetores Rust via wasm |

Fixtures: `tests/mikasa/fixtures/`.

Stdlib **não** coberta aqui (stdin interativo): `input`, `readln`, `read_int`,
`read_float`. `die` / `panic_if` / `exit` entram só via harness na falha.

## Crates (Rust)

- `mikasa-syntax` — parse + `file_import` expand
- `mikasa-parser` — codegen
- `astra-vm` — CLI + `tests/mikasa_suite.rs` (reexecuta a suite `.mika`)
- `mika-import` — testes da macro / polish
