# Portable source packages with checked ownership

[Português (Brasil)](../pt-br/astra-owned-artifact.md)

```sh
astra build --owned examples/mikasa/owned-vec.mika -o demo.ast
astra check --owned demo.ast
astra run --owned demo.ast

# A mesma interface no CLI do Mikasa
mikasa vm build --owned examples/mikasa/owned-vec.mika -o demo.ast
mikasa vm check --owned demo.ast
mikasa vm run --owned demo.ast
```

A v3 .ast package contains the original Mikasa sources and build target configuration. Move only the package to another machine with a compatible Astra version. Running it requires neither the original sources on disk nor Cargo or rustc.

The build checks the program before writing. At execution Astra resolves imports inside the package, applies the recorded target's #[config(...)], parses the source, and **checks effects and ownership again**. Only then does it enable the checked heap. The package contains no lowered IR, private compiler operations, or proof the interpreter could accept without verification.

check --owned repeats the same verification for a source or package without running the program or producing an executable. A verified program can still fail at runtime, for example on an invalid index. This mode rejects dynamic bytecode, --native, and --target.

- Use --owned for execution as well. The ordinary VM rejects these packages; the checked path rejects legacy dynamic .ast artifacts. The old format remains available in the ordinary workflow.
- Package local .mika/.crs imports beneath the entry source directory. Source symlinks and host-native, Rust, or Wasm imports are not allowed. Missing imports fail rather than searching disk for substitutes.
- Maximums: 8 MiB per package, 2 MiB total source, 256 KiB per source, 128 files. Parsing also bounds nesting and expression size.
- SHA-256 detects corruption, not authorship: anyone can edit a package and recompute its hash. Verification remains mandatory. This is neither a sandbox for untrusted code nor a substitute for authentication.
