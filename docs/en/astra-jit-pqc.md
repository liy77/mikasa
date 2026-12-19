# Hosted Astra ML-KEM-768 JIT profile

[Português (Brasil)](../pt-br/astra-jit-pqc.md)

This experimental, explicit source-only command compiles checked Mikasa statements to in-memory Wasm and executes Cranelift native code. The host owns an AWS-LC ML-KEM-768 provider for this invocation. It never invokes the ordinary interpreter, native AOT emitter, Cargo, or Rust compiler to run the script.

~~~text
cargo build --locked -p astra-vm --features jit --bin astra
astra jit-pqc --allow-ml-kem768 examples/mikasa/ml-kem-768-jit.mika
~~~

The single supported entry file contains one explicit named import from `pqc` and one plain `main`. Immutable bindings, direct provider calls with `.unwrap()`, and the encapsulation tuple's `.0` ciphertext/`.1` secret references are admitted; arbitrary calls, loops, imports and artifact input are not. A plain literal may be printed. The profile does not expose keys to the guest: even `derive_key_bytes` returns an opaque protected result here, not the VM's ordinary byte vector. The profile-only `assert_keys_equal(&a, &b)` compares two derived handles inside the host, failing without printing anything when they do not match. It is a functional demo assertion, not peer authentication. Public wire and ciphertext handles can be passed between provider calls in the same invocation, not imported from or exported to files or the network. Use the ordinary VM/Rust APIs for full wire-byte interoperability.

Only the explicit host grant enables this command. The ordinary `astra jit`, standalone AOT, browser, guarded VM and existing artifact formats do not gain provider access. Source size, AST operations, host values and guest fuel are bounded. Secret values stay out of Wasm memory and output, and the private store drops them on success or failure. ML-KEM establishes a secret but does not authenticate a peer. This is not a complete transport or a FIPS-validation claim.
