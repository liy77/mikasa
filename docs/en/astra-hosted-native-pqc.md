# Closed hosted AOT ML-KEM-768 profile

[Português (Brasil)](../pt-br/astra-hosted-native-pqc.md)

This experiment compiles one checked source file to x86-64 Windows PE or Linux ELF
machine code using Astra’s direct emitter. The trusted Astra host uses AWS-LC
for ML-KEM-768. There is no VM, JIT, Rust program transpilation, or standalone
PQC support in `astra native`. Windows x86-64 defaults to a native PE and
Linux x86-64 to ELF. On Windows, `--wsl` explicitly selects the Linux ELF in Ubuntu WSL.

~~~sh
astra native-hosted-pqc --allow-ml-kem768 --trace examples/mikasa/ml-kem-768-hosted-aot.mika
# Optional Linux ELF from Windows x64 with Ubuntu WSL:
astra native-hosted-pqc --wsl --allow-ml-kem768 --trace examples/mikasa/ml-kem-768-hosted-aot.mika
~~~

`mikasa run --allow-ml-kem768 FILE` starts the same profile. `mikasa build --allow-ml-kem768 FILE` writes its image, which holds only opaque handles and cannot run alone.

The narrow syntax is the same as in [the hosted JIT PQC profile](astra-jit-pqc.md).
One plain `main`, immutable typed bindings, named provider operations,
`assert_keys_equal` and literal output are accepted. The host flag is
checked before source lookup; it authorizes this one run only. No
source imports, files, network, environment effects, external artifacts, or
caller-supplied executable are accepted.

The emitted child controls the sequence using actual machine-code locals and
a versioned, bounded private pipe. The broker verifies each exact ordered
slot and scalar operand against the checked plan before invoking its one
allowed provider operation. Handles are scoped to that child; public wire
values, private keys, and secrets all stay in the host. Derived keys never
become guest bytes. The child's complete, successful exit and frame stream
are required before the host flushes any literal output. The provider and
protocol are not general FFI, a transport, or an OS sandbox for arbitrary
native executables. ML-KEM does not authenticate peers.
