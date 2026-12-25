# Bibliotecas Cargo no Mikasa e no Astra

[English](../en/astra-cargo-bridge.md)

**Native AOT:** para baixar crates e importar arquivos `.rs` e crates locais naturalmente sem o backend Rust de aplicativos, veja [Pacotes para AOT nativo](native-packages.md). Este guia descreve a ponte Wasm separada.

Use um caminho de diretório explícito, relativo ao arquivo Mikasa em que o
import aparece. Um módulo simples, `from helper`, e um arquivo Rust explícito,
`from "./helper.rs"`, continuam usando o import de arquivo independente.

```mika
import { score, total } from "./bridge"
println(score(6))
println(total(6, 7))
```

O diretório `bridge` precisa de um `Cargo.toml` que declare o pacote (não só
um workspace virtual) e uma biblioteca para os dois destinos:

```toml
[lib]
crate-type = ["rlib", "cdylib"]
```

Cada função importada precisa estar pública e exportar um símbolo Wasm com o
mesmo nome. Para uma ponte de inteiros, por exemplo:

```rust
// Rust edição 2021. Na edição 2024, escreva unsafe(no_mangle).
#[cfg_attr(target_arch = "wasm32", no_mangle)]
pub extern "C" fn score(n: i64) -> i64 {
    n.saturating_mul(7)
}
```

O marcador de exportação pertence à ABI Rust/Wasm, não é uma operação
`unsafe` do Mikasa. O Astra não gera wrappers Cargo para structs, referências,
strings ou coleções. Prefira funções escalares (inteiros de largura fixa,
`f32`, `f64`, ou sem retorno), não dependentes de APIs de sistema. Uma biblioteca
WASI ou com imports de host não funciona no Wasm embutido do Astra. Este caminho
não adiciona suporte a Cargo ao backend `--native` ELF/PE.

Para compilar a ponte, instale Cargo e o alvo Rust
`wasm32-unknown-unknown`, mantenha um `Cargo.lock` válido no pacote/workspace e
disponibilize localmente as dependências. O Astra constrói só a biblioteca
selecionada com `cargo build --release --lib --offline --locked`. Ele não
atualiza o lockfile nem baixa dependências. O Cargo ainda pode executar
`build.rs` e macros procedurais no host, mesmo offline. Importe apenas
projetos e dependências de confiança. O artefato `.ast` guarda o Wasm pronto:
a execução posterior não exige o projeto Cargo nem Rust/Cargo instalados.

```sh
astra run examples/mikasa/rust-interop-cargo/main.mika
astra build examples/mikasa/rust-interop-cargo/main.mika -o score.ast
astra run score.ast
```

O exemplo usa uma dependência local `score-core` e imprime `42` e `91`.
O mesmo fonte também roda com `mikasa run --backend rust main.mika` a partir da pasta do
exemplo. Nesse caminho o transpiler faz o Cargo linkar a biblioteca Rust
nativa como dependência local; ele não inicia a VM nem usa o Wasm da ponte.
O Cargo resolve as dependências do projeto gerado segundo as regras usuais
do transpiler. O modo offline bloqueado descrito acima é o da ponte Astra.

## Import de arquivo Rust avulso

Ao importar `from "./helper.rs"`, o Astra gera uma ponte separada para tipos
como `String`, `&str`, vetores de escalares, `Option<i64>` e
`Result<i64, String>`. A ponte gerada usa Rust seguro e valida os intervalos
dentro de uma área de memória limitada a 1 MiB por instância. Argumentos e
retornos da mesma chamada compartilham esse limite; a próxima chamada
reutiliza a área. Vetores de volta ao Astra são codificados diretamente nessa
memória, sem um vetor intermediário de bytes ou de inteiros. A ponte não
altera nem certifica o código Rust importado. Esses tipos ricos continuam
distintos da ponte Cargo descrita acima.
