# Cargo libraries in Mikasa and Astra

[Portuguese edition](pt-br/astra-cargo-bridge.md)

**Native AOT:** for registry downloads and natural `.rs` and local crate imports without the Rust application backend, see [Native AOT packages](native-packages.md). The rest of this guide documents the separate Wasm bridge.

Use an explicit directory path relative to the Mikasa file containing the import. A plain module (from helper) and an explicit Rust file (from "./helper.rs") still use standalone file imports.

```mika
import { score, total } from "./bridge"
println(score(6))
println(total(6, 7))
```

The bridge directory needs a Cargo.toml declaring a package (not just a virtual workspace) and a library for both targets:

```toml
[lib]
crate-type = ["rlib", "cdylib"]
```

Each imported function must be public and export a Wasm symbol of the same name. For example, an integer bridge:

```rust
// Rust edição 2021. Na edição 2024, escreva unsafe(no_mangle).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn score(n: i64) -> i64 {
    n.saturating_mul(7)
}
```

The export marker belongs to the Rust/Wasm ABI; it is not a Mikasa unsafe operation. Astra does not generate Cargo wrappers for structs, references, strings, or collections. Prefer scalar functions (fixed-width integers, f32, f64, or no return) independent of system APIs. WASI libraries and libraries with host imports cannot run in Astra's embedded Wasm environment. This path does not add Cargo support to the native ELF/PE backend.

To build the bridge, install Cargo and the wasm32-unknown-unknown Rust target, maintain a valid Cargo.lock in the package/workspace, and make dependencies available locally. Astra builds only the selected library with `cargo build --release --lib --offline --locked`. It neither updates the lockfile nor downloads dependencies. Cargo can still run build.rs and procedural macros on the host, even offline. Import only trusted projects and dependencies. The .ast artifact stores the compiled Wasm; subsequent runs do not require the Cargo project or installed Rust/Cargo.

```sh
astra run examples/mikasa/rust-interop-cargo/main.mika
astra build examples/mikasa/rust-interop-cargo/main.mika -o score.ast
astra run score.ast
```

The example uses the local score-core dependency and prints 42 and 91. The same source runs with mikasa run --backend rust main.mika from the example directory. There the transpiler has Cargo link the native Rust library as a local dependency; it does not launch the VM or use the bridge Wasm. Cargo resolves generated project dependencies under normal transpiler rules. The locked offline mode above applies to the Astra bridge.

<a id="import-de-arquivo-rust-avulso"></a>

## Standalone Rust file imports

For imports from "./helper.rs", Astra generates a separate bridge for types such as `String`, `&str`, scalar vectors, `Option<i64>`, and `Result<i64, String>`. The generated bridge uses safe Rust and checks ranges within a memory region limited to 1 MiB per instance. Arguments and returns share the limit for a single call; the next call reuses the region. Vectors returned to Astra are encoded directly in this memory without an intermediate byte or integer vector. The bridge neither modifies nor certifies imported Rust code. These richer types remain distinct from the Cargo bridge above.
