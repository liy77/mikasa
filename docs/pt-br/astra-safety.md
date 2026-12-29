# O que cada backend verifica

[English](../en/astra-safety.md)

**Mikasa Native, Astra VM e o transpiler não dão as mesmas garantias.**
Use `astra check --native` para validar o subconjunto de código aceito pelo
backend nativo. O benchmark [Mikasa × Rust × C](astra-rust-c-benchmark.md) compara
programas com a mesma semântica de overflow; não mede segurança de memória
nem comprova equivalência dos sistemas de tipos.

| Caminho | Garantias verificáveis | Limite |
| --- | --- | --- |
| Mikasa Native (AOT) | Inteiros `i64` com operações verificadas, tipos escalares, refinamentos intervalares e [empréstimos de locais até o último uso alcançável](astra-ownership.md), inclusive reempréstimos. Também executa `defer`, `guard`, `auto`, contratos escalares e de campo, invariantes `int`/`bool`, registros, enums, tuplas, métodos de classe, retorno de `Option`, `Option` de registro, `if let`, `for` em vetor e `map`/`filter` simples. Rejeita código `unsafe` ou não suportado. `Pure<T>` verifica efeitos rastreados no grafo de chamadas, inclusive atomics, sync, relogios, processos e I/O. AOT direto x86-64 suporta threads reais, guardas RAII e sincronizacao limitada; veja [concorrencia](concurrency.md). | Nao tem modelo geral de heap compartilhado, traits/guardas Rust genericos, ponteiros ou FFI. O AOT suporta escalares IEEE f32/f64, aritmetica, comparacoes, conversoes e metodos matematicos basicos; veja [numeros](stdlib-numeric.md). Agregados e contratos genericos com floats continuam limitados. Algumas operacoes limitadas de arquivos e JSON funcionam em AOT direto; estado compartilhado de arquivos/streams e rejeitado em programas com workers, clientes IPv4 numericos, processos e ambiente usam operacoes nativas nomeadas no banco de bytes; outras bibliotecas de rede exigem seus perfis suportados. Veja [I/O nativo](astra-native-streams.md). As provas se aplicam às operações e aos alvos que o backend aceita. |
| Astra VM | A execução usa valores gerenciados pelo runtime; aritmética inteira e acesso a índices são verificados. Erros de `abs` e `sum` não viram resultados truncados em release nem pânico do host em dev. A formatação de valores termina mesmo com referências cíclicas. | O modelo de objetos compartilhados da VM não é o borrow checker do Rust. Formatar um ciclo não libera a memória desse ciclo. Código e módulos da VM podem usar serviços do host; a VM não é um sandbox. |
| JIT | Valida e compila o subconjunto aceito num módulo WebAssembly executado pelo Wasmtime. A aritmética verificada permanece ativa e o limite de fuel é renovado a cada chamada. A mesma preparação do AOT cobre registros, `Option`, métodos, contratos e as outras formas verificadas acima. O JIT também aceita floats. | O limite não mede tempo de parede. Não é paridade com Rust em todos os tipos, nem autorização para executar fontes ou dependências de origem desconhecida. |
| Mikasa · Rust gerado | O código gerado passa pelas verificações do Rust ao compilar com Cargo. Os contratos explícitos `#[needs(...)]` verificam as operações rastreadas nos chamadores anotados. | Gerar Rust não executa as verificações do Cargo. O transpiler ainda suporta interop e construções `unsafe`; bibliotecas externas não se tornam seguras por serem chamadas pelo Mikasa. |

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
- Para ampliar o [JIT](astra-jit.md) além de escalares, testar cada novo
  tipo e operação contra o AOT e a VM, incluindo o caminho de erro. O AOT
  gera um executável; o JIT paga preparação antes da primeira chamada.
