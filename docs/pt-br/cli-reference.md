# Referência da linha de comando

[English](../en/cli-reference.md)

Comece com mikasa init, confira o projeto com mikasa check e use mikasa run para executá-lo. O padrão de run/build é AOT nativo; use --backend vm/rust explicitamente. Para gerar executável independente, use mikasa build; fontes com #[js.export] e sem main geram addon Node-API, ou selecione --target napi. Um teste que passa na VM não garante compatibilidade com AOT ou JIT.

Cada entrada inclui a ajuda literal do binário: `<VALOR>` é obrigatório, `[VALOR]` é opcional. Defaults, aliases públicos e valores aceitos aparecem junto da opção. Use --help depois de qualquer comando. O subcomando help também navega pela ajuda; não executa seu programa.

## Índice

- [`mikasa`](#mikasa)
- [`mikasa run`](#mikasa-run)
- [`mikasa run-guarded-rust`](#mikasa-run-guarded-rust)
- [`mikasa jit-guarded`](#mikasa-jit-guarded)
- [`mikasa aot-guarded`](#mikasa-aot-guarded)
- [`mikasa config`](#mikasa-config)
- [`mikasa config init`](#mikasa-config-init)
- [`mikasa jit`](#mikasa-jit)
- [`mikasa verify`](#mikasa-verify)
- [`mikasa proof`](#mikasa-proof)
- [`mikasa fix`](#mikasa-fix)
- [`mikasa inspect`](#mikasa-inspect)
- [`mikasa doctor`](#mikasa-doctor)
- [`mikasa js-lib`](#mikasa-js-lib)
- [`mikasa c-lib`](#mikasa-c-lib)
- [`mikasa port-rust`](#mikasa-port-rust)
- [`mikasa package`](#mikasa-package)
- [`mikasa package add`](#mikasa-package-add)
- [`mikasa package install`](#mikasa-package-install)
- [`mikasa package list`](#mikasa-package-list)
- [`mikasa package remove`](#mikasa-package-remove)
- [`mikasa init`](#mikasa-init)
- [`mikasa install`](#mikasa-install)
- [`mikasa rust`](#mikasa-rust)
- [`mikasa rust bind`](#mikasa-rust-bind)
- [`mikasa cargo`](#mikasa-cargo)
- [`mikasa cargo fetch`](#mikasa-cargo-fetch)
- [`mikasa cargo remove`](#mikasa-cargo-remove)
- [`mikasa cargo unbind`](#mikasa-cargo-unbind)
- [`mikasa cargo bind`](#mikasa-cargo-bind)
- [`mikasa remove`](#mikasa-remove)
- [`mikasa list`](#mikasa-list)
- [`mikasa cache`](#mikasa-cache)
- [`mikasa build`](#mikasa-build)
- [`mikasa format`](#mikasa-format)
- [`mikasa lock`](#mikasa-lock)
- [`mikasa update`](#mikasa-update)
- [`mikasa test`](#mikasa-test)
- [`mikasa check`](#mikasa-check)
- [`mikasa jq`](#mikasa-jq)
- [`mikasa fd`](#mikasa-fd)
- [`mikasa du`](#mikasa-du)
- [`mikasa grep`](#mikasa-grep)
- [`mikasa awk`](#mikasa-awk)
- [`astra`](#astra)
- [`astra property`](#astra-property)
- [`astra run`](#astra-run)
- [`astra build`](#astra-build)
- [`astra jq`](#astra-jq)
- [`astra check`](#astra-check)
- [`astra fd`](#astra-fd)
- [`astra du`](#astra-du)
- [`astra native`](#astra-native)
- [`astra grep`](#astra-grep)
- [`astra jit`](#astra-jit)
- [`astra awk`](#astra-awk)
- [`astra watch`](#astra-watch)
- [`astra test`](#astra-test)
- [`astra lock`](#astra-lock)
- [`astra native-services`](#astra-native-services)
- [`astra native-hosted-json`](#astra-native-hosted-json)
- [`astra targets`](#astra-targets)
- [`astra native-hosted-pqc`](#astra-native-hosted-pqc)
- [`astra jit-pqc`](#astra-jit-pqc)
- [`astra run-guarded`](#astra-run-guarded)
- [`astra native-hosted-file`](#astra-native-hosted-file)
- [`astra native-hosted-list`](#astra-native-hosted-list)
- [`astra native-hosted-write`](#astra-native-hosted-write)
- [`astra jit-hosted-file`](#astra-jit-hosted-file)
- [`astra native-hosted-csv`](#astra-native-hosted-csv)

## mikasa

Interface de projetos: configuração, dependências, compilação e execução.

```text
Mikasa native language toolchain. Start with mikasa init, then mikasa run.

Usage: mikasa [OPTIONS] [COMMAND]

Commands:
  run               Run native machine code (default: project entry or main.mika)
  run-guarded-rust  Compile and run one guarded HTTP expression as native Rust (restricted subset)
  jit-guarded       Run the guarded HTTP expression subset as native Cranelift code (optional jit feature)
  aot-guarded       Run the guarded HTTP expression subset as hosted Windows or Linux x86-64 machine code
  config            Show the current project settings
  jit               Run with the optional Astra JIT (default: project entry or main.mika)
  verify            Prove selected straight-line integer checks without executing the program
  proof             Type-check a bounded proof file without executing Mikasa
  fix               Explain a checked Astra borrow conflict without editing source
  inspect           Summarize one Mikasa source file without executing or resolving imports
  doctor            Check the project, Cargo and rustc without changing files
  js-lib            Build a real native Node-API addon from Mikasa functions [aliases: napi]
  c-lib             Build a host C static library and header from Mikasa functions
  port-rust         Port Rust sources to precise Mikasa, proving each port lossless by a round trip
  package           Manage pinned Mikasa source packages (shared cache)
  init              Scaffold a new Mikasa project (properties.kson, main.mika, .gitignore) — no cargo needed
  install           Register dependencies; @cargo/NAME[@VERSION] downloads through Cargo into the shared cache without compiling. Bare names retain registry metadata mode.
  rust              Prepare local Rust sources for ordinary imports in Native AOT
  cargo             Fetch Rust registry crates and manage explicit native adapters
  remove            Remove a dependency from properties.kson and properties.lock [aliases: uninstall]
  list              List dependencies declared in properties.kson [aliases: ls]
  cache             Inspect or clean Mikasa transpilation and registry caches
  build             Build a native executable or explicitly annotated Node-API addon
  format            Pretty-print Mikasa (.mika/.crs) and MocidaUI (.mui / .mika with a view): indentation, spacing, blank lines (comments preserved). [aliases: fmt]
  lock              Record exact project-local inputs for a direct native build
  update            Download the latest Mikasa nightly from GitHub and replace this install (no cargo needed) [aliases: upgrade]
  test              Run named test blocks in a Mikasa file
  check             Check source syntax, imports, and warnings without compiling
  jq                Query JSON from stdin or files with a bounded jq-compatible subset
  fd                Find regular files by literal names in a directory tree
  du                Measure regular files in a directory tree
  grep              Search text in files or stdin (literal by default; regex with -E) [aliases: rg]
  awk               Project fields of text records from files or stdin
  help              Print this message or the help of the given subcommand(s)

Options:
  -v, --version  Show version information
  -V, --verbose  Enable verbose output
  -h, --help     Print help

Run/build default to native machine code. Use --backend vm or --backend rust explicitly. Tools: mikasa jq, awk, grep, fd, du. Project defaults: mikasa config init. Legacy -c -i FILE still works.
```

## mikasa run

Executa o programa de entrada do projeto ou um arquivo indicado.

```text
Run native machine code (default: project entry or main.mika)

Usage: mikasa run [OPTIONS] [FILE] [-- [ARGS]...]

Arguments:
  [FILE]     Program to run
  [ARGS]...  Arguments passed to the program after --

Options:
  -o, --output <output>
          Output directory for Rust builds (native runs use a temporary executable)
  -r, --release
          Compile in release mode
      --debug
          Use debug mode even if the project defaults to release
      --target <TARGET>
          Native target (host by default); Rust target with --backend rust
      --backend <backend>
          Execution backend (default: native) [possible values: native, vm, rust, jit]
      --owned
          Check local heap ownership with --backend vm
      --services
          Grant host service access to checked native source (network, filesystem, processes)
      --wsl
          Run checked native services in Ubuntu WSL on Windows
      --timeout-seconds <timeout-seconds>
          Native service execution timeout (default: 120 seconds)
      --listen [<PORT>]
          Serve a MocidaUI file as a WASM site on PORT (default 3000). Example: mikasa run --listen=3000 app.mui
  -h, --help
          Print help
```

## mikasa run-guarded-rust

Compila e executa o subconjunto HTTP restrito com Rust nativo.

```text
Compile and run one guarded HTTP expression as native Rust (restricted subset)

Usage: mikasa run-guarded-rust [OPTIONS] <FILE>

Arguments:
  <FILE>

Options:
      --allow-http-origin <ORIGIN>
      --http-connect-ip <IP>
  -h, --help                        Print help
```

## mikasa jit-guarded

Executa o subconjunto HTTP restrito no JIT Cranelift opcional.

```text
Run the guarded HTTP expression subset as native Cranelift code (optional jit feature)

Usage: mikasa jit-guarded [OPTIONS] <FILE>

Arguments:
  <FILE>

Options:
      --allow-http-origin <ORIGIN>
      --http-connect-ip <IP>
  -h, --help                        Print help
```

## mikasa aot-guarded

Executa o subconjunto HTTP restrito como código nativo hospedado em Windows ou Linux x86-64.

```text
Run the guarded HTTP expression subset as hosted Windows or Linux x86-64 machine code

Usage: mikasa aot-guarded [OPTIONS] <FILE>

Arguments:
  <FILE>

Options:
      --wsl                         Explicitly launch the ELF under Ubuntu WSL on Windows x86-64
      --allow-http-origin <ORIGIN>
      --http-connect-ip <IP>
  -h, --help                        Print help
```

## mikasa config

Exibe as configurações atuais do projeto.

```text
Show the current project settings

Usage: mikasa config [COMMAND]

Commands:
  init  Create a sample mikasa.toml without overwriting a file
  help  Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

## mikasa config init

Cria um mikasa.toml de exemplo sem sobrescrever um arquivo existente.

```text
Create a sample mikasa.toml without overwriting a file

Usage: mikasa config init

Options:
  -h, --help  Print help
```

## mikasa jit

Executa pelo JIT opcional do Astra.

```text
Run with the optional Astra JIT (default: project entry or main.mika)

Usage: mikasa jit [OPTIONS] [FILE]

Arguments:
  [FILE]

Options:
      --repeat <COUNT>  Run again without compiling again (default: 1)
      --fuel <LIMIT>    Maximum guest fuel per call
      --timings         Print preparation and execution time to stderr
  -h, --help            Print help
```

## mikasa verify

Verifica condições inteiras selecionadas sem executar o programa.

```text
Prove selected straight-line integer checks without executing the program

Usage: mikasa verify [OPTIONS] [FILE]

Arguments:
  [FILE]  Mikasa source file (default: project entry or main.mika)

Options:
      --function <NAME>   Check only this top-level free function
      --format <FORMAT>   Select text, JSON, compact JSON tuples, or named safety goals with local facts [default: text] [possible values: text, json, compact, goals]
      --max-findings <N>  Maximum findings in the JSON report (default: 8)
      --show-proved       Include proved goals after open findings in JSON
  -h, --help              Print help
```

## mikasa proof

Verifica os tipos de um arquivo de prova limitado; não executa o programa Mikasa.

```text
Type-check a bounded proof file without executing Mikasa

Usage: mikasa proof [OPTIONS] <FILE>

Arguments:
  <FILE>  Explicit local .mproof file

Options:
      --format <format>  Human text or versioned JSON report [default: text] [possible values: text, json]
  -h, --help             Print help
```

## mikasa fix

Explica um conflito de empréstimo sem editar o arquivo.

```text
Explain a checked Astra borrow conflict without editing source

Usage: mikasa fix --explain <FILE>

Arguments:
  <FILE>  Explicit local standalone .mika file

Options:
      --explain  Emit a compact JSON diagnostic
  -h, --help     Print help
```

## mikasa inspect

Resume um arquivo local sem executá-lo nem resolver imports.

```text
Summarize one Mikasa source file without executing or resolving imports

Usage: mikasa inspect [OPTIONS] <FILE>

Arguments:
  <FILE>  Explicit local plain-language .mika file

Options:
      --function <NAME>  Report exactly one matching top-level free function
      --format <format>  Output format [default: text] [possible values: text, json, compact]
  -h, --help             Print help
```

## mikasa doctor

Verifica o projeto, Cargo e rustc sem alterar arquivos.

```text
Check the project, Cargo and rustc without changing files

Usage: mikasa doctor

Options:
  -h, --help  Print help
```

## mikasa js-lib

Gera addon nativo Node-API (.node), módulo ES e declarações TypeScript a partir de funções Mikasa.

```text
Build a real native Node-API addon from Mikasa functions

Usage: mikasa js-lib [OPTIONS] [FILE]

Arguments:
  [FILE]

Options:
      --export <NAME[,NAME...]>  Also select checked functions; #[js.export] functions are discovered automatically
      --name <ADDON>             Addon name (default: file stem)
  -o, --output <DIR>             Output directory (default: dist/js/<addon>)
  -h, --help                     Print help
```

## mikasa c-lib

Gera biblioteca estática e cabeçalho para uso por C no sistema anfitrião.

```text
Build a host C static library and header from Mikasa functions

Usage: mikasa c-lib [OPTIONS] --export <NAME[,NAME...]> [FILE]

Arguments:
  [FILE]

Options:
      --export <NAME[,NAME...]>  Export these top-level functions, each with a #[needs(...)] contract
      --name <LIBRARY>           Library name and symbol prefix (default: file stem)
  -o, --output <DIR>             Output directory (default: dist/c/<library>)
  -h, --help                     Print help
```

## mikasa port-rust

Converte fontes Rust para Mikasa Precise com verificação de ida e volta.

```text
Port Rust sources to precise Mikasa, proving each port lossless by a round trip

Usage: mikasa port-rust [OPTIONS] <FILE|DIR>...

Arguments:
  <FILE|DIR>...

Options:
  -o, --output <DIR>  Write .mika files here, mirroring the inputs (default: next to each .rs)
      --check         Only verify the round trip; write nothing
  -h, --help          Print help
```

## mikasa package

Gerencia fontes Mikasa com revisão fixa e cache compartilhado.

```text
Manage pinned Mikasa source packages (shared cache)

Usage: mikasa package <COMMAND>

Commands:
  add      Register a pinned public GitHub source package
  install  Restore packages from mikasa-packages.lock
  list     List locked source packages
  remove   Remove a project package pin; keep the shared cache
  help     Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

## mikasa package add

Registra um pacote-fonte GitHub com commit imutável.

```text
Register a pinned public GitHub source package

Usage: mikasa package add [OPTIONS] <NAME> <GITHUB_URL>

Arguments:
  <NAME>
  <GITHUB_URL>

Options:
      --rev <COMMIT_SHA>  Full commit SHA (default: pin current HEAD once)
      --entry <FILE>      [default: lib.mika]
  -h, --help              Print help
```

## mikasa package install

Restaura as revisões registradas em mikasa-packages.lock.

```text
Restore packages from mikasa-packages.lock

Usage: mikasa package install

Options:
  -h, --help  Print help
```

## mikasa package list

Lista os pacotes-fonte e suas revisões travadas.

```text
List locked source packages

Usage: mikasa package list

Options:
  -h, --help  Print help
```

## mikasa package remove

Remove um pacote do projeto sem apagar o cache compartilhado.

```text
Remove a project package pin; keep the shared cache

Usage: mikasa package remove <NAME>

Arguments:
  <NAME>

Options:
  -h, --help  Print help
```

## mikasa init

Cria um projeto Mikasa sem depender de Cargo.

```text
Scaffold a new Mikasa project (properties.kson, main.mika, .gitignore) — no cargo needed

Usage: mikasa init

Options:
  -h, --help  Print help
```

## mikasa install

Instala dependências e registra suas versões; @cargo/NAME baixa para o cache compartilhado.

```text
Register dependencies; @cargo/NAME[@VERSION] downloads through Cargo into the shared cache without compiling. Bare names retain registry metadata mode.

Usage: mikasa install [OPTIONS] [NAME[@VERSION]]

Arguments:
  [NAME[@VERSION]]  Crate to register, or download via @cargo/NAME[@VERSION]. Omit to install everything in properties.kson.

Options:
      --offline  For @cargo packages, use only the existing global Cargo cache
  -h, --help     Print help
```

## mikasa rust

Prepara fontes Rust locais para imports naturais no Native AOT.

```text
Prepare local Rust sources for ordinary imports in Native AOT

Usage: mikasa rust <COMMAND>

Commands:
  bind  Compile a trusted .rs file or local Cargo library into a cached native scalar adapter
  help  Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

## mikasa rust bind

Compila um arquivo Rust ou crate local confiável em um adaptador nativo com cache.

```text
Compile a trusted .rs file or local Cargo library into a cached native scalar adapter

Usage: mikasa rust bind [OPTIONS] <RS_FILE|CRATE_DIR|CARGO_TOML>

Arguments:
  <RS_FILE|CRATE_DIR|CARGO_TOML>

Options:
      --trust  Authorize compilation and any build scripts for the reviewed local Rust source
  -h, --help   Print help
```

## mikasa cargo

Baixa crates Cargo e prepara adaptadores nativos explícitos.

```text
Fetch Rust registry crates and manage explicit native adapters

Usage: mikasa cargo <COMMAND>

Commands:
  fetch   Fetch @cargo/NAME[@VERSION], or restore the recorded Cargo lock
  remove  Remove an @cargo dependency from the project graph offline; keep the shared cache
  unbind  Remove this host's generated project adapter wrapper; keep the shared binary and cache
  bind    Explicitly compile a trusted locked Rust cdylib with declared C ABI exports (not a download)
  help    Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

## mikasa cargo fetch

Baixa ou restaura crates travadas sem compilar nem executar scripts de build.

```text
Fetch @cargo/NAME[@VERSION], or restore the recorded Cargo lock

Usage: mikasa cargo fetch [OPTIONS] [@cargo/NAME[@VERSION]]

Arguments:
  [@cargo/NAME[@VERSION]]

Options:
      --offline
  -h, --help     Print help
```

## mikasa cargo remove

Remove uma crate do grafo gerenciado sem apagar o cache global.

```text
Remove an @cargo dependency from the project graph offline; keep the shared cache

Usage: mikasa cargo remove <@cargo/NAME>

Arguments:
  <@cargo/NAME>

Options:
  -h, --help  Print help
```

## mikasa cargo unbind

Remove apenas o módulo gerado do adaptador para o alvo atual, preservando o cache.

```text
Remove this host's generated project adapter wrapper; keep the shared binary and cache

Usage: mikasa cargo unbind <@cargo/NAME>

Arguments:
  <@cargo/NAME>

Options:
  -h, --help  Print help
```

## mikasa cargo bind

Compila um adaptador Rust confiável e travado para ABI C, sem transpilação do aplicativo.

```text
Explicitly compile a trusted locked Rust cdylib with declared C ABI exports (not a download)

Usage: mikasa cargo bind [OPTIONS] --manifest <CARGO_TOML> --exports <ABI_JSON> <@cargo/NAME>

Arguments:
  <@cargo/NAME>

Options:
      --manifest <CARGO_TOML>
      --exports <ABI_JSON>
      --trust                  Authorize compilation and execution of the selected Rust crate's build scripts
  -h, --help                   Print help
```

## mikasa remove

Remove uma dependência do manifesto e do arquivo de versões.

```text
Remove a dependency from properties.kson and properties.lock

Usage: mikasa remove <NAME>

Arguments:
  <NAME>  Crate to remove

Options:
  -h, --help  Print help
```

## mikasa list

Lista as dependências declaradas.

```text
List dependencies declared in properties.kson

Usage: mikasa list

Options:
  -h, --help  Print help
```

## mikasa cache

Mostra ou limpa os caches de transpilação e registro.

```text
Inspect or clean Mikasa transpilation and registry caches

Usage: mikasa cache [ACTION]

Arguments:
  [ACTION]  status (default) or clean

Options:
  -h, --help  Print help
```

## mikasa build

Compila um arquivo, diretório ou entrada configurada.

```text
Build a native executable or explicitly annotated Node-API addon

Usage: mikasa build [OPTIONS] [FILE]

Arguments:
  [FILE]  File (.mika/.mui, or a legacy .crs/.crm) or directory to compile

Options:
  -o, --output <output>    Output executable path; directory for Rust or Node-API builds
      --backend <backend>  Execution backend (default: native) [possible values: native, vm, rust, jit]
      --owned              Build checked source artifact with --backend vm
  -r, --release            Compile in release mode
      --debug              Use debug mode even if the project defaults to release
      --clean              Clean the output directory before compiling
  -b, --bundle             Embed app.bundle into the executable (.mui only)
      --web                Build browser package <name>_web/ for a MocidaUI file
      --target <TARGET>    Native windows-x86_64/linux-x86_64; napi addon; Rust target with --backend rust
      --max-bytes <BYTES>  Refuse native executable exceeding this size
      --locked             Verify native source lock
      --lockfile <FILE>
  -V, --verbose            Enable verbose output
  -h, --help               Print help
```

## mikasa format

Formata código Mikasa e MocidaUI preservando comentários.

```text
Pretty-print Mikasa (.mika/.crs) and MocidaUI (.mui / .mika with a view): indentation, spacing, blank lines (comments preserved).

Usage: mikasa format [OPTIONS] [PATH]...

Arguments:
  [PATH]...  Files or directories to format (recurses into directories)

Options:
      --check   Don't write; exit non-zero if any file would change
      --stdout  Write the formatted result to stdout instead of editing files
  -h, --help    Print help
```

## mikasa lock

Registra as fontes exatas da compilação nativa.

```text
Record exact project-local inputs for a direct native build

Usage: mikasa lock [OPTIONS] [FILE]

Arguments:
  [FILE]  Source file (default: configured entry or main.mika)

Options:
      --target <TARGET>  Native target (default: configuration or host) [possible values: linux-x86_64, windows-x86_64]
  -o, --output <FILE>    Lockfile path (default: astra.<target>.lock)
      --update           Update an existing lock for the same target
  -h, --help             Print help
```

## mikasa update

Baixa a nightly mais recente e substitui a instalação atual.

```text
Download the latest Mikasa nightly from GitHub and replace this install (no cargo needed)

Usage: mikasa update

Options:
  -h, --help  Print help
```

## mikasa test

Roda os blocos de teste nomeados de um arquivo Mikasa.

```text
Run named test blocks in a Mikasa file

Usage: mikasa test [OPTIONS] [FILE] [FILTER]

Arguments:
  [FILE]
  [FILTER]  Only run tests whose name contains this text

Options:
      --list       List test names without running them
      --cases <N>  Number of seeds for a property test [default: 16]
  -h, --help       Print help
```

## mikasa check

Verifica sintaxe, imports e avisos; selecione um backend para validação específica.

```text
Check source syntax, imports, and warnings without compiling

Usage: mikasa check [OPTIONS] [PATH]...

Arguments:
  [PATH]...  Files or directories to check (default: project entry or .)

Options:
      --deny-warnings      Treat warnings as errors (exit 1)
      --miri               Transpile + run the Rust verifier (Miri). Needs cargo/rustup; pass a single .mika file.
      --no-miri            Heavy path without Miri: transpile + cargo check (type/borrow only)
      --target <TARGET>    Evaluate source configuration for this target
      --backend <backend>  Check the selected backend, instead of fast source diagnostics [possible values: native, rust, vm]
  -h, --help               Print help
```

## mikasa jq

Seleciona e filtra JSON em fluxo, sem jq externo.

```text
Query JSON from stdin or files with a bounded jq-compatible subset

Usage: mikasa jq [OPTIONS] <FILTER> [FILES]...

Arguments:
  <FILTER>    Filter: ., paths, .[], length, select(PATH == STRING/BOOL/NULL), and |
  [FILES]...  Read these files in order. Use - for stdin (the default)

Options:
  -r, --raw-output
          Output strings without JSON quotes
  -c, --compact-output
          Emit one compact JSON result per line
  -e, --exit-status
          Exit 1 for a last output of false/null and 4 for no output
  -n, --null-input
          Invoke the filter once with null, without reading input
      --unbuffered
          Flush after each JSON result for long-running streams
      --max-value-bytes <MAX_VALUE_BYTES>
          Maximum bytes consumed per input value, including leading whitespace [default: 16777216]
  -h, --help
          Print help
```

## mikasa fd

Busca arquivos por nome literal.

```text
Find regular files by literal names in a directory tree

Usage: mikasa fd [OPTIONS] [PATTERN] [PATH]...

Arguments:
  [PATTERN]  Literal name substring (default: all names) [default: ""]
  [PATH]...  Files or directories to search (default: current directory) [default: .]

Options:
  -H, --hidden                 Include dot-prefixed entries
  -i, --ignore-case            Compare names using Unicode lowercase (ASCII folding for non-UTF-8 names)
  -t, --type <SELECTION>       Select regular files, directories, or both [default: file] [possible values: file, dir, both]
      --max-depth <MAX_DEPTH>  Limit descent; zero visits only the explicit starting path
  -0, --print0                 Terminate paths with NUL instead of LF
  -h, --help                   Print help
```

## mikasa du

Mede bytes de arquivos regulares.

```text
Measure regular files in a directory tree

Usage: mikasa du [OPTIONS] [PATH]...

Arguments:
  [PATH]...  Files or directories to measure (default: current directory) [default: .]

Options:
      --allocated    Count actual blocks for regular files instead of logical bytes (Unix)
  -l, --count-links  Count each hard-link path instead of deduplicating inodes (Unix)
  -0, --print0       Terminate records with NUL instead of LF
  -h, --help         Print help
```

## mikasa grep

Busca texto literal ou expressão regular em arquivos e stdin.

```text
Search text in files or stdin (literal by default; regex with -E)

Usage: mikasa grep [OPTIONS] <PATTERN> [PATHS]...

Arguments:
  <PATTERN>   Pattern, interpreted literally unless -E is supplied
  [PATHS]...  Files, directory trees, or - for stdin (default)

Options:
  -F, --fixed-strings  Literal matching (default)
  -E, --regex          Enable regular-expression matching
  -i, --ignore-case    Ignore case
  -v, --invert-match   Invert selected lines
  -n, --line-number    Prefix selected lines with their one-based line numbers
  -c, --count          Count selected lines rather than printing them
  -q, --quiet          Print no output; stop after a match
  -H, --with-filename  Prefix each match even with one input file
      --no-filename    Don't prefix matches with filenames, even for multiple inputs
      --hidden         Include dot-prefixed files when traversing directories
  -h, --help           Print help
```

## mikasa awk

Projeta campos de registros de texto.

```text
Project fields of text records from files or stdin

Usage: mikasa awk [OPTIONS] <PROGRAM> [FILES]...

Arguments:
  <PROGRAM>   Field projection: e.g. '{print $2}', '{print NR, NF, $1}', or '{print $0}'
  [FILES]...  Read files in order; - or no files reads stdin

Options:
  -F, --separator <SEPARATOR>  Literal field separator. A space collapses runs of space and tab [default: " "]
  -h, --help                   Print help
```

## astra

Interface dos backends: VM, artefatos portáteis, AOT e JIT.

```text
Run, verify, and compile Mikasa programs

Usage: astra <COMMAND>

Commands:
  property             Exhaustively test a pure integer predicate using a real host-native executable
  run                  Run Mikasa source or a portable Astra artifact
  build                Build a portable .ast package or a native executable
  jq                   Query JSON from stdin or files with a bounded jq-compatible subset
  check                Check source with Mikasa, or use --owned or --native to check an Astra subset
  fd                   Find regular files by literal names in a directory tree
  du                   Measure regular files in a directory tree
  native               Build a standalone executable. Short for 'astra build --native'
  grep                 Search text in files or stdin (literal by default; regex with -E) [aliases: rg]
  jit                  Compile and execute checked scalar Mikasa in process with Cranelift
  awk                  Project fields of text records from files or stdin
  watch                Recheck native Mikasa on source changes, reusing verified contracts
  test                 Run named `test` blocks, or a program with virtual files and a deterministic clock
  lock                 Record exact project-local inputs for a direct native build
  native-services      Compile genuine native PE/ELF from checked source and launch its host service companion
  native-hosted-json   Execute checked JSON on Windows PE or Linux ELF with a typed broker
  targets              List the native targets and the host default
  native-hosted-pqc    Run a closed ML-KEM-768 source profile as brokered Windows PE or Linux ELF
  jit-pqc              Compile a closed ML-KEM-768 source profile with the Cranelift JIT
  run-guarded          Run explicit .mika source without legacy host network or process calls
  native-hosted-file   Execute a checked native PE/ELF file profile with one read grant
  native-hosted-list   List one explicitly granted directory from a checked native PE/ELF profile
  native-hosted-write  Replace exactly one explicitly granted file from a checked native PE/ELF profile
  jit-hosted-file      Execute the closed hosted file profile as Cranelift machine code (optional JIT)
  native-hosted-csv    Parse, edit and serialize a bounded CSV table in a native PE or ELF
  help                 Print this message or the help of the given subcommand(s)

Options:
  -h, --help     Print help
  -V, --version  Print version

Examples:
  astra run main.mika                  Run source in the VM
  astra check --owned main.mika        Verify ownership without running
  astra build --owned main.mika        Package checked sources into main.ast
  astra native main.mika               Build a standalone executable
  astra jq '.name' input.json           Query JSON without an external jq
```

## astra property

Testa uma propriedade inteira pura de forma exaustiva no domínio indicado usando um executável nativo.

```text
Exhaustively test a pure integer predicate using a real host-native executable

Usage: astra property [OPTIONS] <FILE>

Arguments:
  <FILE>  Trusted standalone .mika file containing functions and no main

Options:
      --function <FUNCTION>      Predicate taking one or two int parameters and returning bool [default: property]
      --radius <RADIUS>          Check every integer from -N to N, starting with the smallest magnitude [default: 128]
      --case <CASE>              Replay a single input (e.g. --case -3 or --case=-3,2)
      --timeout-ms <TIMEOUT_MS>  Wall-clock limit for the complete native run, excluding compilation [default: 5000]
  -h, --help                     Print help
```

## astra run

Executa código-fonte ou um artefato Astra portátil.

```text
Run Mikasa source or a portable Astra artifact.

Extra args after the file are forwarded to the program (`import { args } from mika`). Use 'astra run -- ARGS' to pass arguments when omitting FILE.

Usage: astra run [OPTIONS] [FILE] [ARGS]...

Arguments:
  [FILE]
          Source or .ast artifact (defaults to the configured entry or main.mika)

  [ARGS]...
          Arguments for the Mikasa program (after `--` or trailing)

Options:
      --owned
          Check local heap ownership from source or a checked source package

  -h, --help
          Print help (see a summary with '-h')

Examples:
  astra run main.mika -- arg1 arg2
  astra run --owned main.ast
```

## astra build

Gera pacote portátil .ast ou executável nativo.

```text
Build a portable .ast package or a native executable

Usage: astra build [OPTIONS] [FILE]

Arguments:
  [FILE]  Source file (defaults to the configured entry or main.mika)

Options:
  -o, --output <OUTPUT>    Output file (default: same name with the matching extension)
      --native             Emit a native executable instead of .ast bytecode
      --owned              Verify and package source for 'astra run --owned'
      --target <TARGET>    Native target (defaults to configuration or host) [possible values: linux-x86_64, windows-x86_64]
      --max-bytes <BYTES>  Refuse to write a native executable larger than this many bytes
      --locked             Require unchanged inputs from the target's native source lock
      --lockfile <FILE>    Override the default astra.<target>.lock path
  -h, --help               Print help

Examples:
  astra build main.mika -o main.ast
  astra build --owned main.mika
  astra build --native main.mika --target linux-x86_64
```

## astra jq

Seleciona valores de JSON em arquivos ou na entrada padrão sem jq externo.

```text
Query JSON from stdin or files with a bounded jq-compatible subset

Usage: astra jq [OPTIONS] <FILTER> [FILES]...

Arguments:
  <FILTER>    Filter: ., paths, .[], length, select(PATH == STRING/BOOL/NULL), and |
  [FILES]...  Read these files in order. Use - for stdin (the default)

Options:
  -r, --raw-output
          Output strings without JSON quotes
  -c, --compact-output
          Emit one compact JSON result per line
  -e, --exit-status
          Exit 1 for a last output of false/null and 4 for no output
  -n, --null-input
          Invoke the filter once with null, without reading input
      --unbuffered
          Flush after each JSON result for long-running streams
      --max-value-bytes <MAX_VALUE_BYTES>
          Maximum bytes consumed per input value, including leading whitespace [default: 16777216]
  -h, --help
          Print help
```

## astra check

Verifica código Mikasa ou, por opção, um subconjunto do Astra.

```text
Check source with Mikasa, or use --owned or --native to check an Astra subset

Usage: astra check [OPTIONS] [FILE]

Arguments:
  [FILE]  Source file or checked source package (defaults to the configured entry or main.mika)

Options:
      --no-miri          Type + borrow check only (cargo check), without running Miri
      --native           Check the native subset without calling Mikasa, Cargo, or rustc
      --owned            Verify VM ownership without running a source or checked source package
      --target <TARGET>  Native target (defaults to configuration or host) [possible values: linux-x86_64, windows-x86_64]
      --locked           Require unchanged inputs from the target's native source lock
      --lockfile <FILE>  Override the default astra.<target>.lock path
  -h, --help             Print help

Examples:
  astra check --owned main.ast
  astra check --native main.mika
  astra check --no-miri main.mika
```

## astra fd

Busca arquivos regulares por nome literal em uma árvore de diretórios.

```text
Find regular files by literal names in a directory tree

Usage: astra fd [OPTIONS] [PATTERN] [PATH]...

Arguments:
  [PATTERN]  Literal name substring (default: all names) [default: ""]
  [PATH]...  Files or directories to search (default: current directory) [default: .]

Options:
  -H, --hidden                 Include dot-prefixed entries
  -i, --ignore-case            Compare names using Unicode lowercase (ASCII folding for non-UTF-8 names)
  -t, --type <SELECTION>       Select regular files, directories, or both [default: file] [possible values: file, dir, both]
      --max-depth <MAX_DEPTH>  Limit descent; zero visits only the explicit starting path
  -0, --print0                 Terminate paths with NUL instead of LF
  -h, --help                   Print help
```

## astra du

Mede o tamanho dos arquivos regulares de uma árvore de diretórios.

```text
Measure regular files in a directory tree

Usage: astra du [OPTIONS] [PATH]...

Arguments:
  [PATH]...  Files or directories to measure (default: current directory) [default: .]

Options:
      --allocated    Count actual blocks for regular files instead of logical bytes (Unix)
  -l, --count-links  Count each hard-link path instead of deduplicating inodes (Unix)
  -0, --print0       Terminate records with NUL instead of LF
  -h, --help         Print help
```

## astra native

Gera um executável independente; atalho para astra build --native.

```text
Build a standalone executable. Short for 'astra build --native'

Usage: astra native [OPTIONS] [FILE]

Arguments:
  [FILE]  Source file (defaults to the configured entry or main.mika)

Options:
  -o, --output <OUTPUT>    Output executable path
      --target <TARGET>    Native target (defaults to configuration or host) [possible values: linux-x86_64, windows-x86_64]
      --max-bytes <BYTES>  Refuse to write a native executable larger than this many bytes
      --locked             Require unchanged inputs from the target's native source lock
      --lockfile <FILE>    Override the default astra.<target>.lock path
  -h, --help               Print help
```

## astra grep

Busca texto em arquivos e stdin.

```text
Search text in files or stdin (literal by default; regex with -E)

Usage: astra grep [OPTIONS] <PATTERN> [PATHS]...

Arguments:
  <PATTERN>   Pattern, interpreted literally unless -E is supplied
  [PATHS]...  Files, directory trees, or - for stdin (default)

Options:
  -F, --fixed-strings  Literal matching (default)
  -E, --regex          Enable regular-expression matching
  -i, --ignore-case    Ignore case
  -v, --invert-match   Invert selected lines
  -n, --line-number    Prefix selected lines with their one-based line numbers
  -c, --count          Count selected lines rather than printing them
  -q, --quiet          Print no output; stop after a match
  -H, --with-filename  Prefix each match even with one input file
      --no-filename    Don't prefix matches with filenames, even for multiple inputs
      --hidden         Include dot-prefixed files when traversing directories
  -h, --help           Print help
```

## astra jit

Compila e executa o subconjunto aceito no processo atual usando Cranelift.

```text
Compile and execute checked scalar Mikasa in process with Cranelift

Usage: astra jit [OPTIONS] [FILE]

Arguments:
  [FILE]  Source file (default: configured entry or main.mika)

Options:
      --repeat <REPEAT>  Reuse compiled machine code for this many executions [default: 1]
      --fuel <FUEL>      WebAssembly execution fuel, reset before each execution [default: 5000000000]
      --timings          Report compilation and total execution time on stderr
  -h, --help             Print help
```

## astra awk

Projeta campos de registros textuais.

```text
Project fields of text records from files or stdin

Usage: astra awk [OPTIONS] <PROGRAM> [FILES]...

Arguments:
  <PROGRAM>   Field projection: e.g. '{print $2}', '{print NR, NF, $1}', or '{print $0}'
  [FILES]...  Read files in order; - or no files reads stdin

Options:
  -F, --separator <SEPARATOR>  Literal field separator. A space collapses runs of space and tab [default: " "]
  -h, --help                   Print help
```

## astra watch

Refaz a verificação do código nativo quando os arquivos mudam.

```text
Recheck native Mikasa on source changes, reusing verified contracts

Usage: astra watch [OPTIONS] [FILE]

Arguments:
  [FILE]  Source file (defaults to the configured entry or main.mika)

Options:
      --target <TARGET>            [possible values: linux-x86_64, windows-x86_64]
      --interval-ms <INTERVAL_MS>  Milliseconds between source checks (default: configuration or 250)
      --once                       Perform one check and exit (useful in CI)
  -h, --help                       Print help
```

## astra test

Roda testes nomeados, ou o programa na VM com arquivos em memória e relógio determinístico.

```text
Run named `test` blocks, or a program with virtual files and a deterministic clock

Usage: astra test [OPTIONS] [FILE] [FILTER]

Arguments:
  [FILE]    Source or .ast artifact (defaults to the configured entry or main.mika)
  [FILTER]  Only run tests whose name contains this text

Options:
      --list
          List test names without running them
      --cases <CASES>
          Number of seeds for a property test [default: 16]
      --time-ms <TIME_MS>
          Initial Unix epoch in milliseconds [default: 0]
      --file <VIRTUAL_PATH=HOST_SOURCE>
          Import a host fixture as a virtual file: VIRTUAL_PATH=HOST_SOURCE
  -h, --help
          Print help
```

## astra lock

Registra as entradas locais de uma compilação nativa direta.

```text
Record exact project-local inputs for a direct native build

Usage: astra lock [OPTIONS] [FILE]

Arguments:
  [FILE]  Source file (defaults to the configured entry or main.mika)

Options:
  -o, --output <OUTPUT>  Lockfile path (default: astra.<target>.lock in the project root)
      --update           Update an existing lock for the same target
      --target <TARGET>  Native target (defaults to configuration or host) [possible values: linux-x86_64, windows-x86_64]
  -h, --help             Print help
```

## astra native-services

Compila PE/ELF real e executa com host de serviços explícito.

```text
Compile genuine native PE/ELF from checked source and launch its host service companion

Usage: astra native-services [OPTIONS] <FILE>

Arguments:
  <FILE>  The explicit .mika source. This command grants the program host service access

Options:
      --wsl                                Execute generated Linux ELF in Ubuntu WSL on Windows x64
      --timeout-seconds <TIMEOUT_SECONDS>  Maximum child execution time in seconds [default: 120]
  -h, --help                               Print help
```

## astra native-hosted-json

Executa JSON no perfil nativo hospedado de Windows ou Linux.

```text
Execute checked JSON on Windows PE or Linux ELF with a typed broker

Usage: astra native-hosted-json [OPTIONS] <FILE>

Arguments:
  <FILE>  Explicit .mika source with named imports from hosted_json

Options:
      --wsl    On Windows x64, explicitly run the generated ELF in Ubuntu WSL
      --trace  Report the machine-code route and number of broker calls on stderr
  -h, --help   Print help
```

## astra targets

Lista os alvos nativos e o padrão da máquina atual.

```text
List the native targets and the host default

Usage: astra targets

Options:
  -h, --help  Print help
```

## astra native-hosted-pqc

Executa o perfil fechado ML-KEM-768 pelo hospedeiro no Windows ou Linux.

```text
Run a closed ML-KEM-768 source profile as brokered Windows PE or Linux ELF

Usage: astra native-hosted-pqc [OPTIONS] <FILE>

Arguments:
  <FILE>  Explicit plain .mika source; no prebuilt programs are accepted

Options:
      --allow-ml-kem768  Authorize the fixed AWS-LC provider for this invocation
      --wsl              On Windows x64, explicitly launch the Linux ELF via Ubuntu WSL
      --trace            Report the executed target and protocol after a successful run
  -h, --help             Print help
```

## astra jit-pqc

Compila o perfil fechado ML-KEM-768 no JIT Cranelift.

```text
Compile a closed ML-KEM-768 source profile with the Cranelift JIT

Usage: astra jit-pqc [OPTIONS] <FILE>

Arguments:
  <FILE>  Explicit .mika source; this command does not load projects or artifacts

Options:
      --allow-ml-kem768  Authorize the fixed AWS-LC provider for this invocation
      --fuel <FUEL>      Native JIT fuel for this single bounded invocation [default: 10000]
  -h, --help             Print help
```

## astra run-guarded

Executa fonte explícito sem as chamadas legadas de rede e processos.

```text
Run explicit .mika source without legacy host network or process calls

Usage: astra run-guarded [OPTIONS] <FILE>

Arguments:
  <FILE>  Explicit Mikasa .mika source; artifacts and external UI are rejected

Options:
      --allow-http-origin <ALLOW_HTTP_ORIGIN>
          Explicit HTTP origin granted by the host (default: no network)
      --http-connect-ip <HTTP_CONNECT_IP>
          Pin a named HTTPS origin to this IP; the VM does not resolve DNS
  -h, --help
          Print help
```

## astra native-hosted-file

Executa o perfil nativo com acesso de leitura a um arquivo concedido.

```text
Execute a checked native PE/ELF file profile with one read grant

Usage: astra native-hosted-file [OPTIONS] --allow-read <ALLOW_READ> <FILE>

Arguments:
  <FILE>  Explicit .mika source with named imports from hosted_file

Options:
      --allow-read <ALLOW_READ>  Exactly one regular file read on the launcher host, not by the guest
      --wsl                      Explicitly run the Linux ELF in Ubuntu WSL on Windows x64
      --trace                    Report the machine-code route on stderr, without paths or contents
  -h, --help                     Print help
```

## astra native-hosted-list

Lista um diretório explicitamente autorizado no perfil nativo.

```text
List one explicitly granted directory from a checked native PE/ELF profile

Usage: astra native-hosted-list [OPTIONS] --allow-list <ALLOW_LIST> <FILE>

Arguments:
  <FILE>  Explicit .mika source using hosted_file::list_names_limit

Options:
      --allow-list <ALLOW_LIST>  Absolute directory on the launcher host; the guest receives no path
      --wsl
      --trace
  -h, --help                     Print help
```

## astra native-hosted-write

Substitui um único arquivo autorizado no perfil nativo.

```text
Replace exactly one explicitly granted file from a checked native PE/ELF profile

Usage: astra native-hosted-write [OPTIONS] --allow-write <ALLOW_WRITE> <FILE>

Arguments:
  <FILE>  Explicit .mika source using hosted_file::write_text_atomic

Options:
      --allow-write <ALLOW_WRITE>  Absolute file on the launcher host; the guest receives no path
      --wsl
      --trace
  -h, --help                       Print help
```

## astra jit-hosted-file

Executa no JIT opcional o perfil fechado de acesso a arquivos.

```text
Execute the closed hosted file profile as Cranelift machine code (optional JIT)

Usage: astra jit-hosted-file [OPTIONS] --allow-read <ALLOW_READ> <FILE>

Arguments:
  <FILE>  Explicit .mika source with named imports from hosted_file

Options:
      --allow-read <ALLOW_READ>  Exactly one regular file read on the host, not by the native guest
      --trace                    Report the execution route on stderr without paths or contents
  -h, --help                     Print help
```

## astra native-hosted-csv

Lê, edita e serializa uma tabela CSV limitada no backend nativo.

```text
Parse, edit and serialize a bounded CSV table in a native PE or ELF

Usage: astra native-hosted-csv [OPTIONS] <FILE>

Arguments:
  <FILE>  Explicit .mika source importing csv_text tables or legacy hosted_csv cells

Options:
      --wsl    Explicitly run the Linux ELF in Ubuntu WSL on Windows x64
      --trace  Report the machine-code route on stderr, without text
  -h, --help   Print help
```
