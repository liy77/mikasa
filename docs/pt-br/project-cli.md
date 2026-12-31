# Comandos e configuração de projeto

[English](../en/project-cli.md)

Declare os padrões de execução e preparação de pacotes diretamente no `properties.kson`. O `mikasa.toml` opcional permanece como alternativa compatível para projetos existentes.

## Comece sem decorar flags

```sh
mikasa init
mikasa run
mikasa check
mikasa check --backend native
mikasa build
```

Edite a seção comentada $runtime no properties.kson quando precisar. O antigo comando mikasa config init cria configurações TOML opcionais. Use `mikasa config` para ver o arquivo encontrado e seus padrões. Use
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

## Configuração declarativa pelo properties.kson

Declare os pacotes do registro, os arquivos Rust locais e as opções de execução em um único arquivo.

```kson
name = "native_rust_imports"
version = "0.1.0"
edition = 2021

$cargo
    libm = "0.2.16"

$rust_adapters
    helper = "./helper.rs"
    math = "./math-crate"

$runtime
    entry = "main.mika"
    backend = "native"
    services = true
    timeout_seconds = 120
```

Depois de revisar o código Rust e as dependências com lock:

```sh
mikasa prepare --trust
mikasa run
```

`prepare --offline --trust` usa somente o cache Cargo compartilhado existente.
Se houver apenas pacotes do registro, não precisa de `--trust`. Qualquer adaptador
Rust declarado exige `--trust` explícito antes do início da preparação; baixar
um crate não executa scripts de build. Os nomes dos adaptadores são apenas
rótulos: o import no código continua apontando para o arquivo ou crate local.
Crates Cargo locais precisam de lock existente.

Os requisitos de `$cargo` são restaurados em um único grafo de fetch Cargo,
com manifesto e lock transitivo gerenciados em `.mikasa/cargo`. A preparação
declarativa não reescreve o arquivo properties. Pacotes Cargo registrados
manualmente são mantidos; remova-os explicitamente com
`mikasa cargo remove @cargo/NOME`.

| Campo runtime | Finalidade |
| --- | --- |
| entry | Caminho da fonte relativo à raiz |
| backend | native, managed, vm, rust ou jit; padrão de run/build |
| services | Autoriza serviços do host somente no run nativo |
| wsl | Usa WSL para serviços nativos; requer services = true |
| timeout_seconds | Limite da execução hospedada, 1–3600 s (padrão 120) |
| native_target | Alvo de compilação/execução nativa direta |
| rust_target | Alvo Rust/Cargo |
| output_dir | Saída relativa à raiz do projeto |
| release | Padrão de compilação release |
| watch_interval_ms | 25–60000 milissegundos |

O properties.kson mais próximo contendo essas seções define a raiz.
Os argumentos CLI prevalecem sobre KSON; o mikasa.toml da mesma raiz
preenche campos ausentes. Um backend não nativo explicitamente escolhido
na CLI desativa a autorização de serviços nativos herdada. Use
`mikasa run --no-services` ou `mikasa run --no-wsl` para desativá-los
em uma execução. O timeout explícito da CLI prevalece.
`services = true` concede acesso ao host pela configuração; use somente
em projetos revisados. Não é um sandbox.

Run, check e build não chamam prepare automaticamente. Adaptadores nativos
ausentes ou desatualizados causam erro, sem compilar Rust implicitamente.
Build e check estático não herdam a autorização de serviços de run.
Check rápido continua sendo o padrão, salvo verificação de backend
explicitamente solicitada.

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

`mikasa build --services` gera um único executável que leva os serviços do host. `--dynamic` e `--strict` escolhem entre os compiladores nativos dinâmico e estático; veja [código nativo dinâmico](aot-stdlib-coverage.md#código-nativo-dinâmico).

## Funções de texto para entradas de terminal

O módulo `mika` também oferece quatro funções puras no transpilador, na VM e no AOT nativo:

| Função | Resultado |
| --- | --- |
| `split_once(text, separator)` | Par opcional, separado na primeira ocorrência literal; `None` se ela não existir. Um separador vazio dá `Some(("", text))`. |
| `split_words(text)` | Lista de palavras delimitadas por espaços Unicode; não interpreta aspas nem regras de shell. |
| `strip_prefix(text, prefix)` | Texto após remover um prefixo literal, ou `None`. |
| `strip_suffix(text, suffix)` | Texto após remover um sufixo literal, ou `None`. |

Veja a [cobertura da biblioteca padrão no AOT nativo](aot-stdlib-coverage.md) para as demais funções de `@std`.

## Suporte no editor (mikasa-lsp)

O `mikasa-lsp` oferece autocompletar, hover, ajuda de assinatura e ir para definição em arquivos `.mika`. A extensão do editor em `editors/vscode` localiza o servidor por `mikasa.serverPath`; o padrão procura no build do projeto, em `$MIKASA_PATH/bin`, em `~/.mikasa/bin` e no `PATH`. Alterar essa configuração reinicia o servidor.

- **Hover** sobre uma classe de biblioteca como `Buffer` ou `Fs` lista os métodos dela. O hover também mostra notas da biblioteca, o tipo inferido de variáveis locais e o comentário `//` ou `///` acima de uma declaração.
- **Autocompletar** sugere parâmetros e variáveis locais no escopo, declarações do arquivo atual, importações de módulos Mikasa locais e classes de bibliotecas, incluindo `SystemTime::now()`. Listas de importação e caminhos de módulo são completados enquanto você digita.
- **Membros** são inferidos para `Vec`, texto e valores de bibliotecas, inclusive dentro de condicionais e laços. Texto inclui `byte_len` e `byte_at`.
- **Ir para definição** acompanha variáveis locais e importações até módulos locais ou até uma cópia do código da biblioteca embutida.
- **Diagnósticos** acompanham variáveis criadas por closures tipadas, padrões, `if let`, genéricos e métodos, e reconhecem macros como `matches!` e nomes de tipos como `str`. Declarações `view` e `App` em arquivos `.mika` ficam a cargo do `mui-lsp`.
- **Bibliotecas embutidas** são descobertas nos módulos hospedados `std/native_*.mika` e na tabela de serviços do Astra. Um `@nome` novo, como `@db`, passa a ser conhecido pelo `mikasa check` e pelo `mikasa-lsp` sem outra lista no editor. Apelidos diferentes do nome do arquivo continuam na tabela de aliases reservados.
