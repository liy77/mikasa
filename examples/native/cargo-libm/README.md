# Native AOT Mikasa + Cargo libm

Mikasa compiles `main.mika` directly to machine code. Only the small trusted
C-ABI adapter is compiled by Rust; its real dependency is the registry crate
`libm` 0.2.16. The app uses the declared homogeneous scalar exports. This is
**hosted native AOT**, not a freestanding executable or the Rust backend.

From this directory, after reviewing the adapter and its dependency:

```sh
cargo fetch --manifest-path adapter/Cargo.toml --locked
mikasa cargo bind @cargo/libm --manifest adapter/Cargo.toml --exports exports.json --trust
mikasa run --backend native --services main.mika
```

Expected output: `true` on two lines (sqrt and pow). Cargo's fetch is separate
from the explicit, offline locked adapter build. The installer does not run
Cargo implicitly during a Mikasa import. Build scripts and native library
code are trusted code, not sandboxed. The Rust adapter must export exactly
what `exports.json` specifies: the C ABI, arity 0–3, all args and return in
one matching `i32`, `i64`, `f32`, or `f64` lane. No generic Rust ABI, borrowed
references, raw pointers, callbacks, varargs, or mixed lanes are inferred.

The binary snapshot is stored once under Cargo home in
`mikasa-native-adapters/artifacts/<host-target>`, verified by SHA-256 before
its first load in each process. Cargo's shared build cache is in the same
home (or an explicitly supplied absolute `CARGO_TARGET_DIR`). The project
stores only its target-specific wrapper in `.mikasa/cargo/libm/`. Rebinding
an installed name refuses to overwrite its wrapper. There is no automatic
cross-platform adapter build or interpreter fallback; install the adapter
on the target host. Native service execution still requires the Astra broker.
Downloaded crates alone do not expose Rust functions through `@cargo/libm`.

## Português (Brasil)

O app `main.mika` é compilado diretamente para código de máquina. Apenas o
adaptador C-ABI explícito usa Rust/Cargo, com a biblioteca de verdade `libm`
0.2.16 do registro. Execute os três comandos acima nesta pasta; o resultado
esperado é `true` duas vezes. A execução AOT é assistida pelo serviço Astra,
não é um binário independente nem usa o backend Rust no app.

Revise o adaptador, as dependências e seus scripts antes de aceitar `--trust`.
O download não compila; a instalação do adaptador é explícita, offline e usa
Cargo.lock. As assinaturas C devem corresponder exatamente ao JSON (0–3
argumentos homogêneos e retorno `i32`, `i64`, `f32` ou `f64`). O compilador
não adivinha ABI Rust, genéricos, referências, ponteiros nem callbacks. A
biblioteca compartilhada é armazenada uma vez no cache Cargo e verificada
por SHA-256 antes da primeira carga. O projeto mantém apenas o wrapper para
o alvo. O serviço não é uma sandbox e não compila/adapta crates automaticamente
no momento do import. O adaptador do Linux não serve para Windows e vice-versa.
