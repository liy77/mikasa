# Como gerar um SDK Mikasa menor

[English](../en/compact-sdk.md) · [Instalação](INSTALL.md)

Para distribuir os executáveis **das ferramentas** `mikasa` e `astra` com
menos bytes, use o perfil opcional `compact-sdk` na raiz do repositório:

```sh
git submodule update --init
cargo build --locked --profile compact-sdk -p mikasa --bin mikasa -p astra-vm --bin astra
```

Os executáveis ficam em `target/compact-sdk/` (ou na pasta correspondente
sob `CARGO_TARGET_DIR`). O perfil herda as otimizações de release e remove símbolos.
Não muda os recursos selecionados, o comportamento de panic, a análise de
empréstimos nem as verificações de execução. O perfil não muda os recursos
ativados por padrão. Para depurar com os símbolos habituais,
use `--release`. O perfil não ativa ThinLTO.

É uma compilação **do compilador** com Rust/Cargo, não uma autocompilação.
Aplicativos emitidos com `astra native` **não** incluem essas ferramentas;
para avaliar o limite de tamanho de um aplicativo, meça o arquivo emitido.

## Reproduzir o teste de uso (Linux x86-64)

```sh
printf '%s\n' 'func int answer() { return 42 }' 'println!("{}", answer())' > answer.mika
target/compact-sdk/mikasa inspect answer.mika --function answer --format json
target/compact-sdk/astra run answer.mika
target/compact-sdk/astra native answer.mika -o answer
./answer
wc -c < answer
```

A inspeção deve retornar `func int answer()`; tanto a VM como o executável
devem imprimir `42`. O tamanho e os tempos dependem da plataforma, do
código e das opções de compilação.

## Medição de 2026-12-30

Linux x86-64 (WSL2), rustc 1.100.1, dependências travadas, revisão `32140224` com os recursos opcionais descritos abaixo. Bytes em disco. O [recibo](../benchmarks/native-sdk-size-2026-12-30.json) traz o comando, os bytes e o SHA-256 de cada executável.

### Antes da mudança

| Ferramenta | v0.26.12 publicada | Release em `32140224` | Release + strip em `32140224` |
|---|---:|---:|---:|
| mikasa | 67.146.840 | 85.835.112 | 66.907.216 |
| astra | 59.014.136 | 76.463.432 | 58.760.368 |
| mikasa-tools | não publicado | 7.602.264 | 5.461.080 |

Os arquivos Linux publicados vêm da revisão `dc021be5`, compilados e sem símbolos nos runners do GitHub.

### Perfis de release

| Perfil | mikasa | astra | mikasa-tools |
|---|---:|---:|---:|
| release | 85.837.752 | 76.466.008 | 7.602.264 |
| strip | 66.911.536 | 58.764.336 | 5.461.080 |
| strip + `codegen-units=1` | 58.523.408 (-12,5%) | 51.881.904 (-11,7%) | 4.679.568 (-14,3%) |
| strip + ThinLTO | 67.565.048 (+1,0%) | 59.439.256 (+1,1%) | 5.478.056 (+0,3%) |
| strip + LTO completo | 56.760.184 (-15,2%) | 50.275.384 (-14,4%) | 4.818.064 (-11,8%) |
| strip + `panic=abort` | 58.842.368 (-12,1%) | 51.930.456 (-11,6%) | 4.679.144 (-14,3%) |
| strip + `codegen-units=1` + LTO completo | não medido | não medido | 4.563.592 (-16,4%) |
| linha anterior + `panic=abort` | não medido | não medido | 4.130.832 (-24,4%) |

As porcentagens comparam com a remoção de símbolos sozinha. O ThinLTO de novo gerou executáveis maiores. O LTO completo economizou cerca de três pontos a mais que uma única unidade de geração de código em `mikasa` e `astra`, e menos em `mikasa-tools`. Os tempos de compilação foram observados com compilações simultâneas e ficam no recibo só como observação. Não adotamos `panic=abort`: os workers hospedados e `@tasks` usam `catch_unwind` para conter um panic, e abortar encerraria o processo inteiro.

O perfil opcional `compact-sdk-cgu1` acrescenta `codegen-units=1` ao `compact-sdk`. A compilação demora mais e nenhuma verificação muda. `compact-sdk` e o perfil release padrão continuam iguais, para preservar a velocidade das compilações do dia a dia. O workflow de release compila `mikasa-tools` com uma unidade de geração de código.

```sh
cargo build --locked --profile compact-sdk-cgu1 -p astra-vm --bin astra
```

## Serviços opcionais

A compilação padrão de `mikasa` e `astra` inclui todos os serviços. Para deixar alguns de fora, desative os padrões e indique os que você precisa:

```sh
cargo build --locked --release -p astra-vm --bin astra --no-default-features --features db,image
cargo build --locked --release -p mikasa --bin mikasa --no-default-features --features services
```

| Recurso | Conteúdo | Crates |
|---|---|---|
| `jit` | JIT | wasmtime |
| `gpu` | `@gpu` | wgpu |
| `image` | `@image` e SVG | image, jpeg-encoder, resvg |
| `pdf` | `@pdf`, com os codecs das imagens embutidas | lopdf, image |
| `db` | `@db` (SQLite e PostgreSQL) | rusqlite, postgres |
| `quic` | `@quic` e HTTP/3 | quinn, h3 |
| `services` | `gpu`, `image`, `pdf`, `db` e `quic` | |

Chamar um serviço deixado de fora interrompe o programa com um erro que indica o recurso, na VM e no AOT hospedado. O HTTP/3 é recusado e nunca troca para TCP. Para tirar só o JIT, use `--no-default-features --features services`.

| Recursos (sem símbolos) | astra | mikasa |
|---|---:|---:|
| padrão | 58.764.336 | 66.911.536 |
| `services` | 47.233.792 (-19,6%) | 55.420.288 (-17,2%) |
| nenhum | 32.938.360 (-43,9%) | 41.101.248 (-38,6%) |
| só `jit` | 44.452.256 (-24,4%) | não medido |
| só `gpu` | 37.692.520 (-35,9%) | não medido |
| só `image` | 36.744.296 (-37,5%) | não medido |
| só `pdf` | 35.694.992 (-39,3%) | não medido |
| só `db` | 35.739.872 (-39,2%) | não medido |
| só `quic` | 34.759.256 (-40,8%) | não medido |
| nenhum + `codegen-units=1` | 29.010.096 (-50,6%) | 35.807.480 (-46,5%) |

Todas as compilações passaram no teste de uso, e todo `astra` emitiu o mesmo programa nativo de 668 bytes. Para repetir a medição:

```sh
python3 scripts/benchmarks/sdk_size.py --work /tmp/sdk-size --output sdk-size.json
python3 scripts/benchmarks/sdk_size.py --work /tmp/sdk-size --output one.json --variant astra:strip:only-db
```

## Exemplo histórico

Linux x86-64, rustc 1.100.1, dependências travadas, recursos padrão (sem JIT),
código do SDK correspondente à revisão `5aa9e3b`. Os números são bytes em
disco. O binário release comparado veio das mesmas fontes do compilador em `aced936`.

| Ferramenta | Release | Release + ThinLTO + strip (experimento) | compact-sdk | Redução sobre release |
|---|---:|---:|---:|---:|
| mikasa | 24.571.856 | 19.511.664 | 19.310.448 | 21,4% |
| astra | 20.681.176 | 16.152.984 | 16.000.200 | 22,6% |

Nenhuma das ferramentas ficou abaixo de 1 MB. Não adotamos ThinLTO porque
ambas ficaram menores só com a remoção de símbolos. Os três perfis passaram no
teste acima e emitiram o mesmo programa nativo de 624 bytes. Em 31 execuções
alternadas por perfil, com cache aquecido, compilando e gravando esse arquivo
(5 aquecimentos por perfil excluídos), as medianas foram 2,00 ms para release
e 1,97 ms para compact-sdk. Isso não comprova ganho geral de velocidade.
