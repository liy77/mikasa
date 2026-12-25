# Comandos e configuração de projeto

[English](../en/project-cli.md)

O arquivo opcional `mikasa.toml` guarda os padrões de execução e build que você
não quer repetir no terminal. Ele não substitui `properties.kson`, que continua
declarando o projeto e as dependências Cargo do transpilador.

## Comece sem decorar flags

```sh
mikasa init
mikasa config init
mikasa run
mikasa check
mikasa check --backend native
mikasa build
```

Use `mikasa config` para ver o arquivo encontrado e seus padrões. Use
`mikasa doctor` para verificar o ambiente antes de tentar provisionar uma
toolchain. Os comandos de inspeção não instalam dependências.

| Quero… | Comando |
| --- | --- |
| Executar com o transpilador para Rust | `mikasa run --backend rust` com Cargo disponível |
| Executar explicitamente na VM | `mikasa run --backend vm` |
| Gerar Rust sem executar o programa | `mikasa build --backend rust` |
| Verificar as fontes sem invocar Cargo | `mikasa check` |
| Gerar um artefato portátil `.ast` | `mikasa build --backend vm` |
| Gerar um executável do subconjunto nativo | `mikasa build` |
| Travar as fontes de um build nativo para usar em CI | [`astra lock` e `astra native --locked`](astra-native-lock.md) |
| Revalidar o subconjunto nativo ao salvar | `astra watch` |
| Rodar um programa de teste na VM | `astra test` |

O padrão de código-fonte é AOT nativo. Escolha a VM ou Rust explicitamente; Rust exige Cargo.


## Dependências

Use o [gerenciador de pacotes para AOT nativo](native-packages.md) para instalar fontes Mikasa do GitHub, baixar crates Cargo com cache compartilhado e conectar adaptadores nativos confiáveis.

## Exemplo de mikasa.toml

```toml
[project]
entry = "main.mika"

[build]
output_dir = "dist"
release = false
# target = "x86_64-unknown-linux-gnu"

[astra]
# native_target = "linux-x86_64"
watch_interval_ms = 250
```

- `project.entry` aponta para a fonte principal.
- `build.output_dir` seleciona a pasta de saída. Para o transpilador,
  o projeto Rust gerado fica no subdiretório `rust/`. Inclua pastas
  de saída personalizadas no `.gitignore`.
- `build.release` é um padrão do transpilador; não altera o backend
  nem os recursos de linguagem do Astra. Use `mikasa run --backend rust --debug`
  para substituir `release = true` nesta execução.
- `build.target` é um destino Rust/Cargo. `astra.native_target` é
  separado e aceita `linux-x86_64` ou `windows-x86_64`.
- Com um alvo Cargo definido, `mikasa run --backend rust` compila para esse alvo sem executar
  o resultado, tal como no fluxo explícito de cross-compilação.
- `astra.watch_interval_ms` aceita valores de 25 a 60.000.
- A configuração do alvo nativo não converte um `astra build` simples
  em executável: use `astra native` para isso. Sem `-o`, o arquivo usa
  `.native` para Linux ou `.exe` para Windows.

A configuração é procurada no diretório do arquivo explícito ou, quando ele
não for passado, a partir do diretório atual. Vale o `mikasa.toml` mais
próximo. Caminhos no TOML são relativos à pasta do próprio TOML; argumentos
explícitos do terminal têm precedência.
Uma configuração inválida mostra o arquivo com problema em vez de escolher
padrões silenciosamente. No Astra, `run FILE` e `test FILE` explícitos não
precisam carregar configuração do projeto.

```sh
mikasa run --backend rust other.mika -- item --verbose
mikasa run --backend vm main.mika -- item --verbose
mikasa build main.mika --target windows-x86_64 -o demo.exe
```

O conteúdo depois de `--` vai para o seu programa, não é interpretado como
opção do compilador. O Astra mantém os limites documentados de cada backend:
o modo direto nativo não substitui a VM nem incorpora dependências Cargo.

Consulte [os três caminhos](../../README.md#choose-a-backend),
[o guia de ferramentas do Astra](astra-dev-tools.md) e
[os testes](../../tests/README.md).

## Funções de texto para entradas de terminal

O módulo `mika` também oferece quatro funções puras no transpilador e na VM:

| Função | Resultado |
| --- | --- |
| `split_once(text, separator)` | Par opcional, separado na primeira ocorrência literal; `None` se ela não existir. Um separador vazio dá `Some(("", text))`. |
| `split_words(text)` | Lista de palavras delimitadas por espaços Unicode; não interpreta aspas nem regras de shell. |
| `strip_prefix(text, prefix)` | Texto após remover um prefixo literal, ou `None`. |
| `strip_suffix(text, suffix)` | Texto após remover um sufixo literal, ou `None`. |

Não são chamadas aceitas no subconjunto AOT direto.
