# mikasa-lsp

> Language server for the [Mikasa](../../README.md) language (`.crs`).

A [Language Server Protocol](https://microsoft.github.io/language-server-protocol/)
implementation (JSON-RPC over stdio) that gives editors live feedback on Mikasa
source. Built on [`mikasa-syntax`](../mikasa-syntax)'s **AST** — the same parser
the interpreter uses — so the editor never drifts from the compiler.

## Features

- **Diagnostics** — reports versioned parse, local analysis and import
  diagnostics. Intermediate edits are coalesced without a fixed debounce.
- **Completion** — locals in scope, keywords, types, symbols from library and
  local-module imports, stdlib methods.
- **Hover** — docs for builtins, stdlib classes and their members, declarations
  and locals.
- **Go-to-definition** for locals, declarations and imports.
- **Semantic highlighting and folding** — cached per immutable document
  revision; all editor positions use UTF-16 as required by the LSP.

## Layout

```
src/
├── main.rs              stdio JSON-RPC entrypoint (tower-lsp + tokio)
├── server.rs            the Backend (request handlers)
├── docs.rs              revisioned Rope snapshots and lazy feature caches
├── imports.rs           import resolution
├── library_info.rs      library class members, notes and sources
├── locals.rs            scoped bindings and type inference
├── lexicon.rs           keyword/type catalog for completion
├── rust_prelude.rs      Rust prelude symbols surfaced to Mikasa
└── stdlib_methods.rs    builtin method catalog
```

## Running

The binary is `mikasa-lsp`. The installer ships it into `$MIKASA_PATH/bin`, where
editor integrations (e.g. Mocidad) resolve it. Point your LSP client at the
`mikasa-lsp` executable for `.crs` files.

## Performance checks

```sh
cargo test --locked -p mikasa-lsp
cargo build --release --locked -p mikasa-lsp
node crates/mikasa-lsp/benches/stdio.cjs target/release/mikasa-lsp 900 24
```

The stdio benchmark reports milliseconds for the first diagnostics, isolated
edits, warm semantic/folding/signature requests, late-document hover and
symbol requests, and a burst of 51 changes. Run it with each release
executable on the same machine to compare versions. Late-document hover
finds adjacent doc comments from the declaration's location without scanning
the earlier source; the benchmark verifies the returned comment.
The server still reparses the latest revision for diagnostics; this is not
incremental parsing across edits. Filesystem resolution is reused only within
each diagnostic pass so subsequent requests can see filesystem changes.
