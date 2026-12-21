# Comandos e configuração de projeto

O arquivo opcional `mikasa.toml` guarda os padrões de execução e build que você
não quer repetir no terminal. Ele não substitui `properties.kson`, que continua
declarando o projeto e as dependências Cargo do transpilador.

## Comece sem decorar flags

```sh
mikasa init
mikasa config init
mikasa run
mikasa check
astra run
astra build
astra targets
```

Use `mikasa config` para ver o arquivo encontrado e seus padrões. Use
`mikasa doctor` para verificar o ambiente antes de tentar provisionar uma
toolchain. Os comandos de inspeção não instalam dependências.

| Quero… | Comando |
| --- | --- |
| Executar com o transpilador para Rust | `mikasa run` com Cargo disponível |
| Executar explicitamente na VM | `astra run` ou `mikasa vm run` |
| Gerar Rust sem executar o programa | `mikasa build` |
| Verificar as fontes sem invocar Cargo | `mikasa check` |
| Tentar provar limites de índices e divisões inteiras | [`mikasa verify`](mikasa-verify.md) |
| Gerar um artefato portátil `.ast` | `astra build` |
| Gerar um executável do subconjunto nativo | `astra native` |
| Travar as fontes de um build nativo para usar em CI | [`astra lock` e `astra native --locked`](astra-native-lock.md) |
| Revalidar o subconjunto nativo ao salvar | `astra watch` |
| Rodar um programa de teste na VM | `astra test` |

Para imports nomeados do módulo embutido `text_data` no AOT direto, use `astra check ARQUIVO.mika --native --target windows-x86_64` (ou `linux-x86_64`) sem lock de fontes. `astra watch` não resolve esses imports. Veja [texto no AOT independente](pt-br/text-data.md#aot-independente-do-astra).

Se o Cargo não estiver disponível, `mikasa run` pode cair para a VM, como
antes. Para escolher a VM sem depender do que está no PATH, use `astra run`.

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
  nem os recursos de linguagem do Astra. Use `mikasa run --debug`
  para substituir `release = true` nesta execução.
- `build.target` é um destino Rust/Cargo. `astra.native_target` é
  separado e aceita `linux-x86_64` ou `windows-x86_64`.
- Com um alvo Cargo definido, `mikasa run` compila para esse alvo sem executar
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
mikasa run other.mika -- item --verbose
astra run main.mika -- item --verbose
astra native main.mika --target windows-x86_64 -o demo.exe
```

O conteúdo depois de `--` vai para o seu programa, não é interpretado como
opção do compilador. O Astra mantém os limites documentados de cada backend:
o modo direto nativo não substitui a VM nem incorpora dependências Cargo.

Consulte [os três caminhos](../README.md#choose-a-backend),
[o guia de ferramentas do Astra](astra-dev-tools.md) e
[os testes](../tests/README.md).

## Funções de texto para entradas de terminal

O módulo `mika` também oferece quatro funções puras no transpilador e na VM:

| Função | Resultado |
| --- | --- |
| `split_once(text, separator)` | Par opcional, separado na primeira ocorrência literal; `None` se ela não existir. Um separador vazio dá `Some(("", text))`. |
| `split_words(text)` | Lista de palavras delimitadas por espaços Unicode; não interpreta aspas nem regras de shell. |
| `strip_prefix(text, prefix)` | Texto após remover um prefixo literal, ou `None`. |
| `strip_suffix(text, suffix)` | Texto após remover um sufixo literal, ou `None`. |

Não são chamadas aceitas no subconjunto AOT direto.
