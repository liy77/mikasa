# O que cada backend verifica

**Astra nativo, Astra VM e o transpiler não dão as mesmas garantias.**
Use `astra check --native` para validar o subconjunto de código aceito pelo
backend nativo. O benchmark [Astra × Rust](astra-rust-benchmark.md) compara
programas com a mesma semântica de overflow; não mede segurança de memória
nem comprova equivalência dos sistemas de tipos.

| Caminho | Garantias verificáveis | Limite |
| --- | --- | --- |
| AOT nativo | Inteiros `i64` com operações verificadas, tipos escalares, refinamentos intervalares, empréstimos lexicais de locais e rejeição de código `unsafe` ou não suportado. `Pure<T>` verifica se há saída de texto no grafo de chamadas. | Não tem um modelo geral de heap, lifetimes, traits, threads, ponteiros ou FFI. As provas se aplicam às operações e aos alvos que o backend aceita. |
| Astra VM | A execução usa valores gerenciados pelo runtime; aritmética inteira e acesso a índices são verificados. Erros de `abs` e `sum` não viram resultados truncados em release nem pânico do host em dev. A formatação de valores termina mesmo com referências cíclicas. | O modelo de objetos compartilhados da VM não é o borrow checker do Rust. Formatar um ciclo não libera a memória desse ciclo. Código e módulos da VM podem usar serviços do host; a VM não é um sandbox. |
| Transpiler | O código gerado passa pelas verificações do Rust ao compilar com Cargo. Os contratos explícitos `#[needs(...)]` verificam as operações rastreadas nos chamadores anotados. | Gerar Rust não executa as verificações do Cargo. O transpiler ainda suporta interop e construções `unsafe`; bibliotecas externas não se tornam seguras por serem chamadas pelo Mikasa. |

`#[needs(...)]` também é verificado nas rotas de fonte do Astra. É um
contrato estático para os efeitos que o verificador conhece, não uma
permissão concedida pelo sistema operacional. Quando quiser verificar o
resultado de cada backend, exercite sua entrada real, não só o parser:

```sh
cargo test --locked -p astra-vm --test native_contract --test native_codegen
cargo test --locked -p astra-vm --test cli_run --test capability_cli
cargo test --locked --release -p astra-vm --test cli_run
```

## Antes de declarar paridade com Rust

- Para o nativo, ampliar o subconjunto com uma representação tipada para
  agregados e heap e verificar movimento, empréstimos e destruição em todo
  o fluxo de controle. Para cada recurso, testar o código aceito e o que
  deve ser rejeitado antes da emissão.
- Para interoperabilidade, especificar a fronteira entre código verificado
  e dependências externas. Importar Cargo pela ponte Wasm ou pelo
  transpiler não significa ter uma ABI Rust no nativo.
- Para um backend JIT, definir limites de execução, validar o código
  emitido e comparar resultados e falhas com AOT e com a VM. O AOT atual
  não é JIT; velocidade de compilação e velocidade do executável são
  medidas distintas.
