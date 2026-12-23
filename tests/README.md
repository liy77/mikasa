# Mikasa and Astra tests

## Run the tests without Python

```sh
cargo test --locked --workspace --no-fail-fast
cargo test --locked -p mikasa --test transpiler_config --test transpiler_interop --test transpiler_perf
cargo test --locked -p astra-vm --test mikasa_suite
```

The `mikasa_suite` test uses the Cargo-built binary to run the language-suite
files. Rust-to-Wasm interop tests use the `wasm32-unknown-unknown` target; install
it with `rustup target add wasm32-unknown-unknown`.

## Native AOT on x86-64

These tests execute the PE on Windows and the ELF on Linux from machine code
emitted by Astra. Generating a binary for another target by itself only
confirms the image format.

```sh
cargo test --locked -p astra-vm --test native_text_data_cli --test native_utf8_arena_cli
cargo test --locked -p astra-vm --test portable_csv_table_cli --test portable_json_document_cli
cargo test --locked -p astra-vm --test hosted_native_csv_cli --test hosted_native_access_cli --test hosted_native_ordinary_fs_cli
```

The UTF-8 tests verify the starting byte of an invalid sequence, the arena size
limit, and that a string does not depend on its vector's backing memory. The
CSV test compares returned bytes without stripping CRLF and includes an LF
inside a quoted cell. Hosted profiles do not fall back to the VM: the native
executable controls execution and the Astra process only handles authorized
operations.

## Language suite (`tests/mikasa/`)

Each `NN_*.mika` file imports `harness.mika` (`check`, `check_eq`, and
`summary`) and exits with status 1 if an assertion fails.

| File | Coverage |
| --- | --- |
| `01_basics` | Arithmetic, booleans, strings, assignments |
| `02_operators` | Comparisons, unary and ternary operations, `++` and `--` |
| `03_control` | `if`/`else`, `while`, `for`, `loop`/`break`/`continue` |
| `04_functions` | Calls, multiple arguments, recursion |
| `05_collections` | Arrays and tuples |
| `06_strings` | Length, uppercase conversion, interpolation |
| `07_match_option` | `match`, `Option`, `Result` |
| `08_structs` | Struct fields |
| `09_closures` | Map and filter |
| `10_mika_stdlib` | Each headless `mika`/`cstd` function |
| `11_file_import` | `import("…")` and nested imports |
| `12_rust_interop` | `import { fib } from` an `.rs` file via Wasm |
| `13_reflect` | Native reflection on Astra structs |
| `14_rust_values` | Rust `Option`, `Result`, and vectors via Wasm |

Fixtures are in `tests/mikasa/fixtures/`.

Interactive stdin functions `input`, `readln`, `read_int`, and `read_float` are
not covered here. The harness only calls `die`, `panic_if`, or `exit` on failure.

## Rust crates

- `mikasa-syntax`: parsing and `file_import` expansion
- `mikasa-parser`: code generation
- `astra-vm`: CLI and `tests/mikasa_suite.rs`, which runs the `.mika` suite
- `mika-import`: macro tests
