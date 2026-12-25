# Local Rust imports with Mikasa Native AOT

The application is a normal Mikasa program. `helper.rs` and `math-crate` are ordinary Rust sources. `math-crate` uses the registry library `libm` 0.2.16; no handwritten C wrapper or ABI JSON is required for the supported scalar functions.

The project already declares its registry dependency, local adapters and hosted AOT runtime in properties.kson. From this directory, review the sources, then run:

```sh
mikasa prepare --trust
mikasa run
```

Alternatively the equivalent explicit steps are:

```sh
mikasa install @cargo/libm@0.2.16
mikasa rust bind ./helper.rs --trust
mikasa rust bind ./math-crate --trust
mikasa run --backend native --services main.mika
```

Expected: `42` and `true` on separate lines. The install step downloads the locked Rust crate to a shared cache. The explicit bind generates and compiles only the small native adapter, using the reviewed Rust source. The application remains native Mikasa machine code hosted by Astra. Ordinary imports resolve the prepared adapter without executing Cargo. Rebind after the Rust input or lock changes.

## Português (Brasil)

O aplicativo é Mikasa normal e continua usando `from "./helper.rs"` e `from "./math-crate"`. A crate interna usa `libm` do registro. O properties.kson já configura a dependência, os dois adaptadores e o AOT de serviços; execute mikasa prepare --trust e mikasa run após a revisão. Os comandos explícitos acima continuam disponíveis. O resultado esperado é `42` e `true`. `--trust` autoriza a compilação das fontes revisadas e os scripts de build da crate; não é uma sandbox. Não há JSON de ABI nem wrapper manual para funções escalares suportadas. Não é necessário usar o backend Rust para o aplicativo.

Assinaturas homogêneas `i32`, `i64`, `f32` ou `f64` de 0 a 3 argumentos são reconhecidas. Crates locais devem ficar em subdiretórios dedicados dentro do projeto, com Cargo.lock. Funções Rust genéricas, async, referências, structs e outros tipos complexos requerem adaptação explícita. O host deve corresponder ao SO e à arquitetura do adaptador.
