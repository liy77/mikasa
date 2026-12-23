# Capability contracts in Mikasa

[Português (Brasil)](pt-br/blood-inspiracao.md)

[Anomaly's Blood](https://github.com/anomalyco/blood), from the OpenCode team, describes typed capabilities that show in a function signature what it can use. The [official site](https://blood-lang.org/) also describes refinements for proving checks redundant and incremental reuse by definition. The Blood compiler source was not publicly available at the time of this implementation. Mikasa uses its own analysis and syntax, not code from the Blood compiler.

## Declare what a function can use

The declaration is optional. On an annotated function, `#[needs()]` allows no recognized effects. `#[needs(io)]` allows text output. The analysis follows direct calls to Mikasa functions, including through a textual include like `import("arquivo.mika")`, and rejects any effect that exceeds the contract. Named imports from arbitrary modules remain opaque to the checker.

```mika
#[needs()]
func int next(n: int) { return n + 1 }

#[needs(io)]
func main() {
    println(next(41))
}
```

Astra checks this form, including native emission when the backend supports the operations used, and so does the transpiler. Checking runs after selecting `#[config(...)]` branches and before execution or code generation. An `.ast` artifact records the already selected and validated program; opening an external artifact does not recheck its contract.

Known capabilities are `io`, `fs`, `net`, `process`, `time`, and `env`. Not every call in one of these categories is automatically recognized: the checker must know the function and its binding. Opaque calls (including Rust/Cargo modules), unknown macros, dynamic dispatch, and unverified syntax are rejected within a contract. An unannotated function may still call the Rust bridge, but that does not make it callable from a restricted function. This feature is not a sandbox, does not declare error types (`fails`), and does not implement service substitution in tests or Blood's incremental storage.

## Test

```sh
cargo test --locked -p mikasa-syntax -p astra-vm -p mikasa-lsp
cargo test --locked -p mikasa
```

The native backend optimization emits immediate operands on x86-64 whenever safe and evaluates operations between literals during code generation. It preserves the overflow or invalid-division trap at the correct point in execution. This reduces instructions and stack traffic; it does not change the Wasm backend or the transpiler's generated Rust.

To measure the executable, build the same `examples/mikasa/astra-native-immediates-bench.mika` with an earlier and a later version of Astra, both in native mode, writing to separate files. Then, on Linux:

```sh
cargo run --release --locked -p astra-vm --example native_image_bench -- ./before.elf ./after.elf
```

The measurement alternates execution order and requires identical output from both binaries. It does not measure compilation. In a separate test with about 1,800 functions, the full `check --native` step did not get substantially faster; the clearest gains were in generated code size and execution.

## Check a range before returning (native AOT)

An ordinary condition can prove the range of an immutable integer:

```mikasa
func IntRange<1,12> month_or_january(n: int) {
    if 1 <= n && n <= 12 { return n } else { return 1 }
}
```

The comparisons still run in the program. The compiler proves the returned value is in range without a conversion or a second check. When an `&&` expression is true, both comparisons hold. The `else` branch of a false `||` can likewise establish both conditions. You can use negation or negative bounds and put the literal on either side. This knowledge holds only within the branch: neither a mutable variable nor a test such as `1 <= n || n <= 12` guarantees the range. This is not a general solver or Blood's `.check` API.

Build [the example](../examples/mikasa/astra-guarded-month.mika) with `astra build --native examples/mikasa/astra-guarded-month.mika -o month`. The executable prints 1, 1, 7, 12, and 1, one per line.
