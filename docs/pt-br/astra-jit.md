# JIT no Mikasa e na Astra VM

[English](../en/astra-jit.md)

O Mikasa usa Native por padrão. Os dois comandos abaixo usam o mesmo JIT e as mesmas bibliotecas.

```sh
mikasa jit main.mika
astra jit main.mika
```

O JIT é um modo explícito para executar um subconjunto verificado de Mikasa.
O JIT gera WebAssembly a partir da fonte; o Wasmtime/Cranelift compila
esse módulo em código de máquina no mesmo processo. Não chama `rustc`, Cargo
ou um linker para executar o programa e não cai silenciosamente na VM.
É separado tanto de `astra run` quanto do executável que `mikasa build` gera.
O JIT e o AOT compartilham a resolução de funções, os tipos escalares e
a verificação de contratos, efeitos e empréstimos. No JIT, uma representação
intermediária tipada resolve também variáveis, chamadas e controle de fluxo
antes de gerar Wasm. Ela não gera um ELF ou PE só para validar a fonte.
O JIT usa o sistema e a arquitetura do processo atual com `backend = "native"`.
Ele exige um backend nativo do Cranelift. No macOS, pode executar o código
verificado sem gerar um executável Mach-O. Os alvos AOT continuam sendo
Linux e Windows x86-64. Seu limite de
pilha é imposto pelo Wasmtime, não pelos slots físicos do AOT. Não executa artefatos
`.ast`, bibliotecas Cargo ou módulos Wasm de terceiros. Não fornece WASI,
acesso a arquivos ou rede ao guest; a importação do host é a saída de texto.
Isso inclui rejeitar as primitivas de fluxo de bytes exclusivas do AOT.

## Instalar e usar

O recurso vem habilitado por padrão nos dois CLIs. Para instalar uma versão do Astra com JIT a partir da
raiz do repositório:

```sh
cargo install --locked --path crates/astra-vm --bin astra --features jit
astra jit main.mika
```

Com um `main.mika` no projeto, basta `astra jit`. Para repetir o mesmo
programa usando a instância já preparada:

```sh
astra jit main.mika --repeat 8 --timings
```

Também dá para usar `mikasa jit` com o mesmo código e as mesmas opções.
Para ativá-lo no binário `mikasa`, use
`cargo install --locked --path . --bin mikasa --features jit`.

Cada chamada executa o programa novamente, com os locais da função
reinicializados. A preparação é paga uma vez por comando, não armazenada
em disco. O limite `--fuel` é contado por chamada e limita instruções
executadas pelo guest, não tempo de parede. A saída normal vai para
stdout; `--timings` informa preparação e execução em stderr.

## Desempenho

No Linux x86-64, compare o custo da preparação com a execução repetida:

```sh
cargo build --locked --release -p astra-vm --bin astra --features jit
taskset -c 2 bash scripts/bench_astra_jit.sh target/release/astra
```

Substitua `2` por uma CPU permitida no seu ambiente. O script mede a mesma
recorrência de 12 milhões de iterações com resultado conferido, três vezes:
preparação do JIT, tempo nas chamadas do JIT, e tempo total visto de fora
do processo. A comparação AOT usa um executável preparado antes do timer
e inicia um processo a cada repetição. O JIT prepara um módulo e repete
as chamadas dentro do mesmo processo. Isso mede o custo dessas formas de
uso, não o ganho de um JIT sobre todos os programas AOT. Veja também o
[comparativo Astra, Rust e C](astra-rust-c-benchmark.md).

### Medição local

Linux x86-64, AMD EPYC 9V74, Astra em release, Wasmtime 51.0.1,
CPU lógica 8. O resultado foi `1766709249` em todas as chamadas, nos dois
backends. Medianas de 11 amostras após duas rodadas de aquecimento:

| Chamadas | Preparação JIT | Chamadas JIT (soma) | Total JIT | Total AOT |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 1,84 ms | 66,03 ms | 71,17 ms | 50,07 ms |
| 8 | 1,80 ms | 523,85 ms | 528,06 ms | 375,36 ms |

O JIT reutilizou a compilação nas oito chamadas. Nesta carga, o executável
AOT pronto teve menor tempo total em ambas as configurações. O tempo AOT
não inclui compilar, e a configuração JIT manteve a contagem de fuel ativa.
