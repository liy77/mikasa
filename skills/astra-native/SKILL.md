---
name: astra-native
description: Check or build Mikasa as standalone Linux x86-64 ELF or Windows x86-64 PE using Astra's direct native backend. Use for integer refinements, lexical loans, native source locks or native watch. Not for VM apps, the optional JIT, or compiler internals.
---

# Use Astra's direct native backend

The installed Astra emits machine code without Cargo, rustc, an external linker or an embedded VM. Building Astra itself from source still needs Rust. Direct native is AOT, not JIT or a sandbox.

```sh
mikasa check main.mika --backend native --target linux-x86_64
astra watch main.mika --once --target linux-x86_64
mikasa build main.mika --target linux-x86_64 -o app-linux
mikasa build main.mika --target windows-x86_64 -o app.exe
```

Use a fresh output path and run each target on a matching system. Plain `astra build` produces a VM artifact. Plain `astra check` delegates to the fast Mikasa source check; `astra check --no-miri` opts into the generated-Rust Cargo check. Mikasa run/build default to native. Astra remains an explicit compatibility entry point. Watch reuses native checks within the current process only and does not produce an executable.

## Check the actual subset

- Use `astra check --native` on the target. VM file, network and collection APIs are not automatically available; arbitrary Rust/Cargo/Wasm imports remain unavailable. Documented floats are supported; managed services require an explicit broker. Native has its own supported containers and byte streams. Astra's specialized native mode currently refuses the runtime function contracts and type invariants of ordinary Mikasa/Astra VM.
- `IntRange<min,max>` is inclusive; establish ranges at calls, returns and writes rather than weakening a requirement. `Pure<T>` and `IO<T>` control checked native effects, not OS permissions.
- Native `&x` and `&mut x` are local, nonescaping loans. Conflicts are checked through the last reachable use; block exit ends any remaining loan. Add a semicolon after an alias declaration before a new statement beginning with `*`.
- `#[config(target_os = "windows")]` and `#[config(backend = "native")]` use the chosen target before import resolution. Use `astra lock --target <target>` and `astra build --native --target <target> --locked` when active source inputs must match a lock.

[refined-loan.mika](examples/refined-loan.mika) prints `6` in a matching native run. Replacing `next(4)` with `next(11)` gives a negative refinement check. If a needed feature is unsupported, say so rather than changing backends silently.

Write examples and fixtures in Mikasa's own order: `func int add(a: int, b: int) { ... }`, never `func add(...) -> int`, and `total: int = 0`, never `let total: int = 0`. The compiler refuses the others; the rule is in `crates/mikasa-syntax/src/spelling.rs` of the Mikasa repository.
