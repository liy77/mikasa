# Repository architecture

[Português (Brasil)](../pt-br/architecture.md)

Mikasa is the language. `mikasa` and `astra` are separate entry points with
different execution backends. A change to one backend does not automatically
change what another backend supports.

| Area | Location | Responsibility |
| --- | --- | --- |
| Mikasa CLI | `src/main.rs` | Parse CLI arguments and dispatch commands. |
| Rust backend | `src/transpiler/` | Project orchestration, Rust emission, Cargo integration, packaging and diagnostics. |
| Shared front end | `crates/mikasa-syntax/` | Tokenizer, AST, source configuration, compile-time expressions and effect declarations. |
| Rust code generation | `crates/mikasa-parser/` | Lower Mikasa syntax to Rust; used by the transpiler. |
| Astra | `crates/astra-vm/` | AST execution, bytecode, Wasm bridge and native emission. |
| Language servers | `crates/mikasa-lsp/`, `crates/mui-lsp/` | Editor features over LSP. |
| MocidaUI | `crates/mui-syntax/`, `crates/mui-codegen/` | Parse and lower `.mui` markup. |
| Libraries and examples | `std/`, `examples/` | Mikasa source modules and runnable examples. |
| Independent apps and tooling | `astra-gui/`, `installer-gui/`, `editors/`, `site/` | GUI, installer, editor extensions and site. |

## Transpiler internal layout

- `source/`: input and project discovery, module emission and Rust interop.
- `build/`: generated manifests, target selection and Cargo process handling.
- `packages/`: dependency commands, registry access and project properties.
- `diagnostics/`: source checks, formatting, terminal output and progress display.
- `ui/`: MocidaUI build and preview adapters, including preview web assets.

Project discovery and optional CLI defaults are shared by the front ends; see
[the project configuration guide](project-cli.md).

## Where changes belong

- Make shared language changes in the front end when the semantics are common.
  Test the Rust backend and Astra separately; native code generation supports
  a smaller subset than either general-purpose path.
- Keep Cargo subprocess and artifact handling in the Rust backend. Astra's
  native emitter does not invoke Cargo. Astra's optional Rust compatibility
  path is separate from native emission.
- Put target-independent language fixtures in `tests/mikasa/`, Rust backend
  CLI tests in root `tests/`, and Astra VM/native integration tests in
  `crates/astra-vm/tests/`.
- Treat `dist/` and `target/` as generated output. Do not commit emitted Rust
  projects or binaries, which may contain paths specific to the build machine.

`src/transpiler/` replaces the former `src/cforge/` directory. The public
command is `mikasa`; historical release aliases and compatibility settings
are not separate compilers. See [installation](INSTALL.md) and
[the test guide](../../tests/README.md) for runnable commands.
