# Referência da linha de comando

[English](../en/cli-reference.md)

Comece com mikasa init, confira o projeto com mikasa check e use mikasa run para executá-lo. Para produzir um executável independente do subconjunto nativo, use astra native. Um teste que passa na VM não garante compatibilidade com AOT ou JIT.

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
- [`mikasa c-lib`](#mikasa-c-lib)
- [`mikasa init`](#mikasa-init)
- [`mikasa install`](#mikasa-install)
- [`mikasa remove`](#mikasa-remove)
- [`mikasa list`](#mikasa-list)
- [`mikasa cache`](#mikasa-cache)
- [`mikasa build`](#mikasa-build)
- [`mikasa format`](#mikasa-format)
- [`mikasa vm`](#mikasa-vm)
- [`mikasa vm run`](#mikasa-vm-run)
- [`mikasa vm check`](#mikasa-vm-check)
- [`mikasa vm build`](#mikasa-vm-build)
- [`mikasa vm lock`](#mikasa-vm-lock)
- [`mikasa update`](#mikasa-update)
- [`mikasa test`](#mikasa-test)
- [`mikasa check`](#mikasa-check)
- [`astra`](#astra)
- [`astra property`](#astra-property)
- [`astra run`](#astra-run)
- [`astra build`](#astra-build)
- [`astra check`](#astra-check)
- [`astra native`](#astra-native)
- [`astra jit`](#astra-jit)
- [`astra native-hosted-json`](#astra-native-hosted-json)
- [`astra watch`](#astra-watch)
- [`astra test`](#astra-test)
- [`astra lock`](#astra-lock)
- [`astra native-hosted-pqc`](#astra-native-hosted-pqc)
- [`astra targets`](#astra-targets)
- [`astra fd`](#astra-fd)
- [`astra jit-pqc`](#astra-jit-pqc)
- [`astra du`](#astra-du)
- [`astra jq`](#astra-jq)
- [`astra native-hosted-file`](#astra-native-hosted-file)
- [`astra native-hosted-list`](#astra-native-hosted-list)
- [`astra run-guarded`](#astra-run-guarded)
- [`astra native-hosted-write`](#astra-native-hosted-write)
- [`astra jit-hosted-file`](#astra-jit-hosted-file)
- [`astra native-hosted-csv`](#astra-native-hosted-csv)

## mikasa

Interface de projetos: configuração, dependências, compilação e execução.

```text
Mikasa language toolchain. Start with mikasa init, then mikasa run.

Usage: mikasa [OPTIONS] [COMMAND]

Commands:
  run               Run a program (default: project entry or main.mika)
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
  c-lib             Build a host C static library and header from Mikasa functions
  init              Scaffold a new Mikasa project (properties.kson, main.mika, .gitignore) — no cargo needed
  install           Install dependencies into properties.kson / properties.lock (crates.io over HTTPS). No cargo required; optional cargo fetch when available.
  remove            Remove a dependency from properties.kson and properties.lock [aliases: uninstall]
  list              List dependencies declared in properties.kson [aliases: ls]
  cache             Inspect or clean Mikasa transpilation and registry caches
  build             Build a file, directory, or configured project entry
  format            Pretty-print Mikasa (.mika/.crs) and MocidaUI (.mui / .mika with a view): indentation, spacing, blank lines (comments preserved). [aliases: fmt]
  vm                Run a .mika through the Astra interpreter (no Rust build) [aliases: virtual]
  update            Download the latest Mikasa nightly from GitHub and replace this install (no cargo needed) [aliases: upgrade]
  test              Run named test blocks in a Mikasa file
  check             Check source syntax, imports, and warnings without compiling
  help              Print this message or the help of the given subcommand(s)

Options:
  -v, --version  Show version information
  -V, --verbose  Enable verbose output
  -h, --help     Print help

Project defaults: mikasa config init. Command options: mikasa help <command>. Legacy -c -i FILE still works.
```

## mikasa run

Executa o programa de entrada do projeto ou um arquivo indicado.

```text
Run a program (default: project entry or main.mika)

Usage: mikasa run [OPTIONS] [FILE] [-- [ARGS]...]

Arguments:
  [FILE]     Program to run
  [ARGS]...  Arguments passed to the program after --

Options:
  -o, --output <output>  Output directory for compiled files
  -r, --release          Compile in release mode
      --debug            Use debug mode even if the project defaults to release
      --target <TARGET>  Rust target (builds without running)
      --listen [<PORT>]  Serve a MocidaUI file as a WASM site on PORT (default 3000). Example: mikasa run --listen=3000 app.mui
  -h, --help             Print help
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

## mikasa init

Cria um projeto Mikasa sem depender de Cargo.

```text
Scaffold a new Mikasa project (properties.kson, main.mika, .gitignore) — no cargo needed

Usage: mikasa init

Options:
  -h, --help  Print help
```

## mikasa install

Instala dependências e registra suas versões no projeto.

```text
Install dependencies into properties.kson / properties.lock (crates.io over HTTPS). No cargo required; optional cargo fetch when available.

Usage: mikasa install [NAME[@VERSION]]

Arguments:
  [NAME[@VERSION]]  Crate to install, optionally pinned: name or name@version. Omit to install everything in properties.kson.

Options:
  -h, --help  Print help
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
Build a file, directory, or configured project entry

Usage: mikasa build [OPTIONS] [FILE]

Arguments:
  [FILE]  File (.mika/.mui, or a legacy .crs/.crm) or directory to compile

Options:
  -o, --output <output>  Output directory for compiled files
  -r, --release          Compile in release mode
      --debug            Use debug mode even if the project defaults to release
      --clean            Clean the output directory before compiling
  -b, --bundle           Embed app.bundle into the executable (.mui only)
      --web              Build browser package <name>_web/ for a MocidaUI file
      --target <TARGET>  Cross-compile target (windows, mac, linux, web or a Rust triple)
  -V, --verbose          Enable verbose output
  -h, --help             Print help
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

## mikasa vm

Acessa o interpretador, verificador e empacotador do Astra.

```text
Run a .mika through the Astra interpreter (no Rust build)

Usage: mikasa vm <COMMAND>

Commands:
  run    Interpret a .mika file with Astra
  check  Verify ownership of source or a checked source package without running it
  build  Build Astra bytecode or a native executable
  lock   Record exact project-local inputs for a direct native build
  help   Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

## mikasa vm run

Interpreta um arquivo Mikasa no Astra.

```text
Interpret a .mika file with Astra

Usage: mikasa vm run [OPTIONS] [FILE] [-- [ARGS]...]

Arguments:
  [FILE]
  [ARGS]...  Arguments passed to the program after --

Options:
      --owned  Verify local heap ownership from source or a checked source package
  -h, --help   Print help
```

## mikasa vm check

Verifica ownership sem executar o programa.

```text
Verify ownership of source or a checked source package without running it

Usage: mikasa vm check --owned [FILE]

Arguments:
  [FILE]

Options:
      --owned  Run the checked VM ownership verifier
  -h, --help   Print help
```

## mikasa vm build

Gera um pacote Astra ou executável nativo.

```text
Build Astra bytecode or a native executable

Usage: mikasa vm build [OPTIONS] [FILE]

Arguments:
  [FILE]

Options:
      --native             Emit a standalone native executable instead of .ast bytecode
      --owned              Verify and package source for 'mikasa vm run --owned'
      --target <target>    [possible values: linux-x86_64, windows-x86_64]
      --max-bytes <BYTES>  Refuse to write a native executable larger than this many bytes
      --locked             Require unchanged inputs from the native source lock
      --lockfile <FILE>    Override the default astra.<target>.lock path
  -o, --output <FILE>
  -h, --help               Print help
```

## mikasa vm lock

Registra as entradas locais exatas da compilação nativa.

```text
Record exact project-local inputs for a direct native build

Usage: mikasa vm lock [OPTIONS] [FILE]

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

Verifica sintaxe, imports e avisos sem compilar.

```text
Check source syntax, imports, and warnings without compiling

Usage: mikasa check [OPTIONS] [PATH]...

Arguments:
  [PATH]...  Files or directories to check (default: project entry or .)

Options:
      --deny-warnings    Treat warnings as errors (exit 1)
      --miri             Transpile + run the Rust verifier (Miri). Needs cargo/rustup; pass a single .mika file.
      --no-miri          Heavy path without Miri: transpile + cargo check (type/borrow only)
      --target <TARGET>  Evaluate source configuration for this Rust target
  -h, --help             Print help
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
  check                Check source with Mikasa, or use --owned or --native to check an Astra subset
  native               Build a standalone executable. Short for 'astra build --native'
  jit                  Compile and execute checked scalar Mikasa in process with Cranelift
  native-hosted-json   Execute checked JSON on Windows PE or Linux ELF with a typed broker
  watch                Recheck native Mikasa on source changes, reusing verified contracts
  test                 Run named `test` blocks, or a program with virtual files and a deterministic clock
  lock                 Record exact project-local inputs for a direct native build
  native-hosted-pqc    Run a closed ML-KEM-768 source profile as brokered Windows PE or Linux ELF
  targets              List the native targets and the host default
  fd                   Find regular files by literal name in a directory tree
  jit-pqc              Compile a closed ML-KEM-768 source profile with the Cranelift JIT
  du                   Measure the size of regular files in a directory tree
  jq                   Select values from JSON files or stdin without an external jq
  native-hosted-file   Execute a checked native PE/ELF file profile with one read grant
  native-hosted-list   List one explicitly granted directory from a checked native PE/ELF profile
  run-guarded          Run explicit .mika source without legacy host network or process calls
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

## astra targets

Lista os alvos nativos e o padrão da máquina atual.

```text
List the native targets and the host default

Usage: astra targets

Options:
  -h, --help  Print help
```

## astra fd

Busca arquivos regulares por nome literal em uma árvore de diretórios.

```text
Find regular files by literal name in a directory tree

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

## astra du

Mede o tamanho dos arquivos regulares de uma árvore de diretórios.

```text
Measure the size of regular files in a directory tree

Usage: astra du [OPTIONS] [PATH]...

Arguments:
  [PATH]...  Files or directories to measure (default: current directory) [default: .]

Options:
      --allocated    Count actual blocks for regular files instead of logical bytes (Unix)
  -l, --count-links  Count each hard-link path instead of deduplicating inodes (Unix)
  -0, --print0       Terminate records with NUL instead of LF
  -h, --help         Print help
```

## astra jq

Seleciona valores de JSON em arquivos ou na entrada padrão sem jq externo.

```text
Select values from JSON files or stdin without an external jq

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
