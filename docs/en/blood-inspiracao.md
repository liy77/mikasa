# Capability contracts in Mikasa

[Português (Brasil)](../pt-br/blood-inspiracao.md)

[Blood by Anomaly](https://github.com/anomalyco/blood), the team behind OpenCode, uses typed capabilities to show in a function signature what the function can use. Its [official site](https://blood-lang.org/) also describes refinements that prove checks redundant and incremental reuse per definition. Blood compiler source was not public at the time of this implementation. Mikasa uses its own analysis and syntax, not Blood compiler code.

## Declare what a function may use

Declarations are optional. In an annotated function, #[needs()] permits no recognized effects. #[needs(io)] permits text output. Analysis follows direct Mikasa function calls, including through textual inclusion with import("arquivo.mika"), and rejects effects beyond the contract. Named imports from arbitrary modules remain opaque to verification.

```mika
#[needs()]
func int next(n: int) { return n + 1 }

#[needs(io)]
func main() {
    println(next(41))
}
```

Astra (including native emission when the backend supports the operations) and the transpiler check this form after #[config(...)] selection and before execution/generation. The .ast artifact records the selected and validated program; opening an external artifact does not reevaluate the contract.

Known capabilities: io, fs, net, process, time, and env. A call matching a category is not automatically recognized: the verifier must know the function and its binding. Opaque calls (including Rust/Cargo modules), unknown macros, dynamic dispatch, and unchecked syntax are rejected inside contracts. Unannotated functions can still call the Rust bridge; that does not authorize calling them from restricted functions. This is not a sandbox and does not declare error types (fails), substitute services in tests, or implement Blood's incremental storage.

## Testing

```sh
cargo test --locked -p mikasa-syntax -p astra-vm -p mikasa-lsp
cargo test --locked -p mikasa
```

The native backend emits immediate operands on x86-64 whenever safe and computes literal operations during generation. It preserves runtime traps for overflow and invalid division at the correct point. This reduces instructions and stack accesses without changing Wasm or transpiled Rust code.

To measure the executable, build examples/mikasa/astra-native-immediates-bench.mika with an earlier and later Astra in native mode, writing distinct outputs. Then on Linux:

```sh
cargo run --release --locked -p astra-vm --example native_image_bench -- ./before.elf ./after.elf
```

The measurement alternates execution order and requires identical output from both binaries. It excludes compilation. In a separate test with roughly 1,800 functions the full check --native stage showed no substantial time improvement; the clearest gains were in generated code size and execution.
