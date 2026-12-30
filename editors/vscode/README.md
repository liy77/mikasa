# mikasa-lsp

Language support for [Mikasa](https://github.com/liy77/mikasa) (`.mika`, and the
legacy `.crs`). Mikasa was formerly called Copper.

## Features

- Syntax highlighting, including `guard`, `defer`, `requires`, `ghost`, `ensures`, `invariant`, and MocidaUI markup inside a `.mika`.
- Snippets: `guard`, `guardlet`, `defer`, `func`, `struct`, `impl`, `match`, `import`.
- Diagnostics (syntax errors, unresolved imports).
- Document symbols, go to definition, hover, signature help.
- Completion: keywords, file-local symbols, `cstd::*` helpers.
- Semantic tokens, folding, and format document.
- Run and debug the current file (`astra` interprets it; `mikasa` compiles it to native code).
- File icons for `.mika`, `.kson`, `.kmodel`, `.lson` and `.ast`, with highlighting for the KSON family.

## Requirements

You need the `mikasa-lsp` binary on `PATH` (or set `mikasa.serverPath`). Build it from the mikasa repo:

```sh
cargo build --release -p mikasa-lsp
# Copy target/release/mikasa-lsp to a PATH directory, or:
# set mikasa.serverPath in VSCode settings to its absolute path.
```

## Settings

| Setting | Default | What it does |
|---------|---------|--------------|
| `mikasa.serverPath` | `mikasa-lsp` | Executable to launch as the LSP server. |
| `mikasa.diagnosticTarget` | `{}` | Preview another target for conditional diagnostics, e.g. `{"os":"windows","arch":"x86_64","backend":"native"}`. Reload the VS Code window after changes. Does not change builds. |
| `mikasa.trace.server` | `off` | LSP message tracing — `off` / `messages` / `verbose`. |
| `mikasa.runtime` | `astra` | `astra` interprets; `mikasa` runs direct native AOT (Linux/Windows x86-64); `rust` explicitly uses the Rust transpiler. |
| `mikasa.astraPath` | `astra` | Path to the Astra interpreter. |
| `mikasa.mikasaPath` | `mikasa` | Path to the Mikasa CLI. |

## Building the extension

```sh
npm install
npm run compile
```

For local testing: `F5` in VSCode opens an Extension Development Host with the extension loaded.
