---
name: astra-native
description: Build, check, and diagnose standalone native Mikasa executables with Astra. Use for Linux x86-64 ELF, Windows x86-64 PE, checked integer refinements, lexical loans, or native incremental watch. Not for implementing the compiler or general VM apps.
---

# Use Astra's direct native backend

Use this backend when the user needs a standalone executable on Linux or Windows
x86-64. The installed Astra emits machine code without Cargo, rustc, an external
linker, or an embedded VM. Building Astra itself from source still needs Rust
and Cargo. Native emission is AOT, not JIT, and the output is not a sandbox.

```sh
astra check main.mika --native --target linux-x86_64
astra watch main.mika --once --target linux-x86_64
astra build main.mika --native --target linux-x86_64 -o app-linux
astra build main.mika --native --target windows-x86_64 -o app.exe
```

Use a fresh output path: native emission refuses to truncate existing files.
Run each binary on a matching OS and architecture; inspect cross-target output
separately if you cannot run it. A plain `astra build` creates a VM artifact, not
an executable. A plain `astra check` selects a different Rust verification path.
`astra watch` keeps native contract reuse only for its process lifetime. It does
not write an executable or provide incremental linking.

## Stay within the checked subset

- Use checked `int` arithmetic, booleans, UTF-8 string literals, direct calls,
  supported control flow, and text output. Confirm unfamiliar constructs with
  `astra check --native` instead of assuming VM or Rust support. Native rejects
  floats, VM file/network/collection utilities and Rust/Cargo/Wasm imports.
- `IntRange<min,max>` is an inclusive integer refinement; the checker must
  prove the range at arguments, returns, and writes. Prefer a provable range
  or repair arithmetic rather than deleting a wanted invariant.
- `Pure<T>` excludes transitive I/O; `IO<T>` permits it. `#[needs(...)]` is the
  shared capability annotation. Neither spelling gives native features that
  codegen lacks.
- Native `&x` / `&mut x` are block-scoped local loans, not returned heap pointers
  or Rust lifetimes. Conflicting loans, writes during a shared loan, or escape
  are rejected. End the block to release a loan. Add a semicolon after the alias
  declaration before a statement beginning with `*` to separate the expressions.
- Use `#[config(target_os = "windows")]` for target-only items and
  `#[config(backend = "native")]` for backend-only items. An explicit
  `--target` decides these facts before imports resolve, even when cross-building.

Use [refined-loan.mika](examples/refined-loan.mika) as a minimal positive case;
checking and compiling it for Linux should print `6` when run. Keep a negative
case (for example, call `next(11)`) when changing an application's safety
contract. If a needed feature cannot be expressed in this subset, tell the user
what prevents direct native emission rather than silently changing backends.
