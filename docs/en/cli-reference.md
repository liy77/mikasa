# Command-line reference

[Português](../pt-br/cli-reference.md)

Start with mikasa init, check the project with mikasa check, and run it with mikasa run. Run/build default to native AOT; select --backend vm or rust explicitly. Use mikasa build for standalone executables; sources with #[js.export] and no main build Node-API addons, or select --target napi. A passing VM test does not guarantee AOT or JIT compatibility.

Each entry includes the binary’s literal help: `<VALUE>` is required, `[VALUE]` is optional. Defaults, public aliases and allowed values appear beside each option. Append --help to any command. The help subcommand also navigates the tree; it does not run your program.

**69/70 commands with recorded execution** · 1 not executed · 1 expected diagnostic(s).

Examples use public fixtures and recorded Linux x86-64 output. Images render actual recorded results; paths and long output are normalized or excerpted. Optional commands not executed are labeled. [Reproduce the examples](../../examples/cli-reference/) · [Raw results, exit codes and sizes](https://github.com/liy77/mikasa/blob/main/docs/cli-example-results.json). Run the commands in a prepared disposable directory as shown in the guide; use PE/.exe on Windows instead of ELF.

## Command index

- [`mikasa`](#mikasa)
- [`mikasa run`](#mikasa-run)
- [`mikasa run-guarded-rust`](#mikasa-run-guarded-rust)
- [`mikasa jit-guarded`](#mikasa-jit-guarded)
- [`mikasa aot-guarded`](#mikasa-aot-guarded)
- [`mikasa config`](#mikasa-config)
- [`mikasa config init`](#mikasa-config-init)
- [`mikasa prepare`](#mikasa-prepare)
- [`mikasa jit`](#mikasa-jit)
- [`mikasa verify`](#mikasa-verify)
- [`mikasa proof`](#mikasa-proof)
- [`mikasa fix`](#mikasa-fix)
- [`mikasa inspect`](#mikasa-inspect)
- [`mikasa doctor`](#mikasa-doctor)
- [`mikasa js-lib`](#mikasa-js-lib)
- [`mikasa c-lib`](#mikasa-c-lib)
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

Mikasa native language toolchain. Start with mikasa init, then mikasa run.

**Practical example**

Check the installed version.

```sh
mikasa --version
```

**Verified actual output** · Windows x86-64 · exit code(s) 0

```text
mikasa v0.26.12 (build 2026-12-30, commit 1a879177)
```

<!-- cli-help:start -->
```text
Mikasa native language toolchain. Start with mikasa init, then mikasa run.

Usage: mikasa [OPTIONS] [COMMAND]

Commands:
  run               Run native machine code (default: project entry or main.mika)
  run-guarded-rust  Compile and run one guarded HTTP expression as native Rust (restricted subset)
  jit-guarded       Run the guarded HTTP expression subset as native Cranelift code (optional jit feature)
  aot-guarded       Run the guarded HTTP expression subset as hosted Windows or Linux x86-64 machine code
  config            Show the current project settings
  prepare           Explicitly restore Cargo packages and trusted Rust adapters declared in properties.kson
  jit               Run with the optional JIT (default: project entry or main.mika)
  verify            Prove selected straight-line integer checks without executing the program
  proof             Type-check a bounded proof file without executing Mikasa
  fix               Explain a checked Astra borrow conflict without editing source
  inspect           Summarize one Mikasa source file without executing or resolving imports
  doctor            Check the project, Cargo and rustc without changing files
  js-lib            Build a real native Node-API addon from Mikasa functions [aliases: napi]
  c-lib             Build a host C static library and header from Mikasa functions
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
<!-- cli-help:end -->

## mikasa run

Run native machine code (default: project entry or main.mika)

**Practical example**

Compile and run the answer 42 on default AOT.

```sh
mikasa run main.mika
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
42
```

<!-- cli-help:start -->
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
          Execution backend (default: native); --jit is short for --backend jit [possible values: native, managed, vm, jit, rust]
      --dynamic
          Compile to dynamic native code, which accepts everything the VM runs
      --strict
          Use only the static native compiler and refuse what it cannot compile
      --owned
          Check local heap ownership with --backend vm
      --services
          Grant host service access to checked native source (network, filesystem, processes)
      --no-services
          Disable host services for this run, overriding properties.kson
      --wsl
          Run checked native services in Ubuntu WSL on Windows
      --no-wsl
          Disable configured WSL for this run
      --timeout-seconds <timeout-seconds>
          Native service execution timeout; 0 runs until the program ends (default: 120 seconds)
      --listen [<PORT>]
          Serve a MocidaUI file as a WASM site on PORT (default 3000). Example: mikasa run --listen=3000 app.mui
      --trust
          Prepare missing Rust and Cargo adapters of this native build or run; their code and build scripts run with your privileges
      --allow-ml-kem768
          Authorize the closed hosted ML-KEM-768 profile for @pqc
      --guarded-http
          Run the closed hosted @http_guarded profile; requests are denied without --allow-http-origin
      --allow-http-origin <ORIGIN>
          Grant one HTTP origin to the closed hosted @http_guarded profile
      --http-connect-ip <IP>
          Address pinned to the hostname of --allow-http-origin
  -h, --help
          Print help
```
<!-- cli-help:end -->

## mikasa run-guarded-rust

Compile and run one guarded HTTP expression as native Rust (restricted subset)

**Practical example**

Request only the authorized local server; requires Rust and its dependencies.

```sh
mikasa run-guarded-rust guarded.mika --allow-http-origin http://127.0.0.1:18080
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
200 Mikasa local fixture
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa jit-guarded

Run the guarded HTTP expression subset as native Cranelift code (optional jit feature)

**Practical example**

Same request with optional JIT; requires a jit-enabled build.

```sh
mikasa jit-guarded guarded.mika --allow-http-origin http://127.0.0.1:18080
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
200 Mikasa local fixture
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa aot-guarded

Run the guarded HTTP expression subset as hosted Windows or Linux x86-64 machine code

**Practical example**

Run the request in hosted AOT with explicit limit and origin.

```sh
mikasa aot-guarded guarded.mika --allow-http-origin http://127.0.0.1:18080
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
200 Mikasa local fixture
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa config

Show the current project settings

**Practical example**

Show effective project settings.

```sh
mikasa config
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
Config: not found (use `mikasa config init` to create mikasa.toml)
Working directory: .
Entry: main.mika
Output directory: ./dist
Release: false
Rust target: host
Mikasa Native target: host
Astra watch interval: default
```

<!-- cli-help:start -->
```text
Show the current project settings

Usage: mikasa config [COMMAND]

Commands:
  init  Create a sample mikasa.toml without overwriting a file
  help  Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa config init

Create a sample mikasa.toml without overwriting a file

**Practical example**

Create example mikasa.toml without overwriting an existing file.

```sh
mikasa config init
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
Created ./mikasa.toml
```

**Generated artifacts:** `mikasa.toml` (320 B).

<!-- cli-help:start -->
```text
Create a sample mikasa.toml without overwriting a file

Usage: mikasa config init

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa prepare

Explicitly restore Cargo packages and trusted Rust adapters declared in properties.kson

**Practical example**

In the rust-imports example, properties.kson declares the Cargo dependency, Rust adapters and hosted Native AOT route. Review the code, prepare once, then run without flags. The third command confirms crate::helper namespace. The ELF also requires the adapters and Astra broker.

```text
name = "native_rust_imports"
version = "0.1.0"
edition = 2021
$dependencies

$cargo
    libm = "0.2.16"

$rust_adapters
    helper = "./helper.rs"
    math = "./math-crate"

$runtime
    entry = "main.mika"
    backend = "native"
    services = true
```

```sh
mikasa prepare --offline --trust
mikasa run
mikasa run namespace.mika
mikasa build main.mika --backend native --target linux-x86_64 -o guest.elf
```

**Verified actual output** · Linux x86-64 · exit code(s) 0, 0, 0, 0

```text
$ mikasa prepare --offline --trust
@cargo/libm 0.2.16
Cargo registry cache: <cargo-cache>
Locked transitive graph: .mikasa/cargo/Cargo.lock
Download only; no Rust build, Cargo install, or build script execution.
Prepared Rust adapter helper: ./.mikasa/cargo/rs-26254d20393e703f54c32fc62144b31b83258a5c2732a4da60ffee4701c5b/adapter-linux-x86_64.mika
Prepared Rust adapter math: ./.mikasa/cargo/rs-b5ff15bb4b8238adb7c0f3dfd1792b4941d84ad9344ad9567ee8e26636e11/adapter-linux-x86_64.mika
[diagnostic]
Locking 1 package to highest compatible version

$ mikasa run
42
true

$ mikasa run namespace.mika
42
true

$ mikasa build main.mika --backend native --target linux-x86_64 -o guest.elf
compiled: ./guest.elf
```

**Generated artifacts:** `Rust adapter 1` (403.64 KiB) · `Rust adapter 2` (403.65 KiB) · `guest.elf` (7.31 KiB).

![Real output of mikasa prepare](https://liy77.github.io/mikasa/assets/cli-mikasa-prepare.png)

<!-- cli-help:start -->
```text
Explicitly restore Cargo packages and trusted Rust adapters declared in properties.kson

Usage: mikasa prepare [OPTIONS]

Options:
      --offline  Resolve Cargo packages from the existing shared cache only
      --trust    Authorize compilation of reviewed Rust adapters and their Cargo build scripts
  -h, --help     Print help
```
<!-- cli-help:end -->

## mikasa jit

Run with the optional JIT (default: project entry or main.mika)

**Practical example**

Run twice with optional JIT.

```sh
mikasa jit main.mika --repeat 2
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
42
42
```

<!-- cli-help:start -->
```text
Run with the optional JIT (default: project entry or main.mika)

Usage: mikasa jit [OPTIONS] [FILE]

Arguments:
  [FILE]

Options:
      --repeat <COUNT>  Run again without compiling again (default: 1)
      --fuel <LIMIT>    Maximum guest fuel per call
      --timings         Print preparation and execution time to stderr
  -h, --help            Print help
```
<!-- cli-help:end -->

## mikasa verify

Prove selected straight-line integer checks without executing the program

**Practical example**

Check index and divisor safety without executing the application.

```sh
mikasa verify contracts.mika --function damage_at --format compact
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
["mv1","contracts.mika","damage_at","proved","all_selected_obligations_proved",[3,0,0,0],[]]
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa proof

Type-check a bounded proof file without executing Mikasa

**Practical example**

Type-check an equality proof term.

```sh
mikasa proof proof.mproof
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
proved self_eq
proved three_eq
```

<!-- cli-help:start -->
```text
Type-check a bounded proof file without executing Mikasa

Usage: mikasa proof [OPTIONS] <FILE>

Arguments:
  <FILE>  Explicit local .mproof file

Options:
      --format <format>  Human text or versioned JSON report [default: text] [possible values: text, json]
  -h, --help             Print help
```
<!-- cli-help:end -->

## mikasa fix

Explain a checked Astra borrow conflict without editing source

**Practical example**

Explain the conflicting borrow; intentional refusal without editing the file.

```sh
mikasa fix --explain borrow-error.mika
```

**Expected diagnostic, verified** · Linux x86-64 · exit code(s) 1

```text
{"diagnostic":{"code":"borrow.conflict","conflict":{"column":5,"line":4,"snippet":"score","span_bytes":[55,60]},"live_loan":"shown","live_use":{"column":13,"line":5,"snippet":"*shown","span_bytes":[78,84]},"loan":"shown","message":"native contract @ 55..60: cannot access `score` while borrowed by `shown`","origin":{"column":5,"line":3,"snippet":"shown = &score","span_bytes":[36,50]},"owner":"score"},"recheck":"astra check --native FILE.mika","schema":"mikasa.fix.explain.v1","scope":"standalone_astra_loan_check","status":"borrow_conflict","suggestions":[{"id":"shorten_loan","text":"Move the loan's use before the conflict if behavior stays the same."},{"id":"separate_owners","text":"Use distinct owners if the operations need independent state."}]}
```

<!-- cli-help:start -->
```text
Explain a checked Astra borrow conflict without editing source

Usage: mikasa fix --explain <FILE>

Arguments:
  <FILE>  Explicit local standalone .mika file

Options:
      --explain  Emit a compact JSON diagnostic
  -h, --help     Print help
```
<!-- cli-help:end -->

## mikasa inspect

Summarize one Mikasa source file without executing or resolving imports

**Practical example**

Extract signature and structure without executing code.

```sh
mikasa inspect main.mika --function answer --format compact
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
["mi1",[["answer","func int answer()",1,1,[]]]]
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa doctor

Check the project, Cargo and rustc without changing files

**Practical example**

Show project status and available tools.

```sh
mikasa doctor
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
Mikasa v0.26.12 (2026-12-25, aae5a38)
Config: not found (use `mikasa config init` to create mikasa.toml)
Working directory: .
Entry: main.mika
Output directory: ./dist
Release: false
Rust target: host
[… 4 lines omitted …]
Astra VM: built in
Mikasa Native targets: linux-x86_64, windows-x86_64
```

<!-- cli-help:start -->
```text
Check the project, Cargo and rustc without changing files

Usage: mikasa doctor

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa js-lib

Build a real native Node-API addon from Mikasa functions

**Practical example**

Generate a Node-API addon and declarations; requires supported Node/SDK.

```sh
mikasa js-lib addon.mika --name math -o js-out
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
Node-API addon: js-out/math.node
ES module: js-out/math.mjs
TypeScript declarations: js-out/math.d.mts
```

**Generated artifacts:** `js-out/math.node` (431.23 KiB).

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa c-lib

Build a host C static library and header from Mikasa functions

**Practical example**

Generate a static library and C header for the host target.

```sh
mikasa c-lib ffi.mika --export triangular,even --name maths -o c-out
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
Library: c-out/libmaths.a
Header: c-out/maths.h
Linker flags: c-out/maths.link.txt
```

**Generated artifacts:** `c-out/libmaths.a` (22.93 MiB).

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa package

Manage pinned Mikasa source packages (shared cache)

**Practical example**

List pinned source-package operations.

```sh
mikasa package --help
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
Manage pinned Mikasa source packages (shared cache)

Usage: mikasa package <COMMAND>

Commands:
  add      Register a pinned public GitHub source package
  install  Restore packages from mikasa-packages.lock
[… 4 lines omitted …]
Options:
  -h, --help  Print help
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa package add

Register a pinned public GitHub source package

**Practical example**

Pin a GitHub source package revision; needs network the first time.

```sh
mikasa package add math https://github.com/liy77/mikasa --rev 3681fc9dded1672d5271bac2b28a1608da41e019 --entry examples/mikasa/multifile/math.mika
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
Pinned Mikasa source package math
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa package install

Restore packages from mikasa-packages.lock

**Practical example**

Restore exactly the locked sources; reuse the cache.

```sh
mikasa package add math https://github.com/liy77/mikasa --rev 3681fc9dded1672d5271bac2b28a1608da41e019 --entry examples/mikasa/multifile/math.mika
mikasa package install
```

**Verified actual output** · Linux x86-64 · exit code(s) 0, 0

```text
$ mikasa package add math https://github.com/liy77/mikasa --rev 3681fc9dded1672d5271bac2b28a1608da41e019 --entry examples/mikasa/multifile/math.mika
Pinned Mikasa source package math

$ mikasa package install
Restored 1 Mikasa source packages
```

<!-- cli-help:start -->
```text
Restore packages from mikasa-packages.lock

Usage: mikasa package install

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa package list

List locked source packages

**Practical example**

List the package and pinned revision.

```sh
mikasa package add math https://github.com/liy77/mikasa --rev 3681fc9dded1672d5271bac2b28a1608da41e019 --entry examples/mikasa/multifile/math.mika
mikasa package list
```

**Verified actual output** · Linux x86-64 · exit code(s) 0, 0

```text
$ mikasa package add math https://github.com/liy77/mikasa --rev 3681fc9dded1672d5271bac2b28a1608da41e019 --entry examples/mikasa/multifile/math.mika
Pinned Mikasa source package math

$ mikasa package list
math https://github.com/liy77/mikasa 3681fc9dded1672d5271bac2b28a1608da41e019 examples/mikasa/multifile/math.mika
```

<!-- cli-help:start -->
```text
List locked source packages

Usage: mikasa package list

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa package remove

Remove a project package pin; keep the shared cache

**Practical example**

Remove the project pin without deleting the cache.

```sh
mikasa package add math https://github.com/liy77/mikasa --rev 3681fc9dded1672d5271bac2b28a1608da41e019 --entry examples/mikasa/multifile/math.mika
mikasa package remove math
```

**Verified actual output** · Linux x86-64 · exit code(s) 0, 0

```text
$ mikasa package add math https://github.com/liy77/mikasa --rev 3681fc9dded1672d5271bac2b28a1608da41e019 --entry examples/mikasa/multifile/math.mika
Pinned Mikasa source package math

$ mikasa package remove math
Removed package lock entry (shared cache retained)
```

<!-- cli-help:start -->
```text
Remove a project package pin; keep the shared cache

Usage: mikasa package remove <NAME>

Arguments:
  <NAME>

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa init

Scaffold a new Mikasa project (properties.kson, main.mika, .gitignore) — no cargo needed

**Practical example**

Create the project in an empty directory.

```sh
mikasa init
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
✅ Created properties.kson
✅ Created main.mika
✅ Updated .gitignore

🎉 Project mikasa-init ready. Try astra run (VM) or mikasa run (Native AOT; Rust is available with --backend rust).
Save project defaults in properties.kson ($runtime); declare packages under $cargo and Rust sources under $rust_adapters. Review, then use mikasa prepare --trust. The old mikasa.toml is optional.
```

**Generated artifacts:** `properties.kson` (329 B) · `main.mika` (74 B) · `.gitignore` (14 B).

![Real output of mikasa init](https://liy77.github.io/mikasa/assets/cli-mikasa-init.png)

<!-- cli-help:start -->
```text
Scaffold a new Mikasa project (properties.kson, main.mika, .gitignore) — no cargo needed

Usage: mikasa init

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa install

Register dependencies; @cargo/NAME[@VERSION] downloads through Cargo into the shared cache without compiling. Bare names retain registry metadata mode.

**Practical example**

Use only the warmed Cargo cache; without --offline it may download from the registry, but does not compile.

```sh
mikasa install @cargo/libm@0.2.16 --offline
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
@cargo/libm 0.2.16
Cargo registry cache: <cargo-cache>
Locked transitive graph: .mikasa/cargo/Cargo.lock
Download only; no Rust build, Cargo install, or build script execution.
[diagnostic]
Locking 1 package to highest compatible version
```

![Real output of mikasa install](https://liy77.github.io/mikasa/assets/cli-mikasa-install.png)

<!-- cli-help:start -->
```text
Register dependencies; @cargo/NAME[@VERSION] downloads through Cargo into the shared cache without compiling. Bare names retain registry metadata mode.

Usage: mikasa install [OPTIONS] [NAME[@VERSION]]

Arguments:
  [NAME[@VERSION]]  Crate to register, or download via @cargo/NAME[@VERSION]. Omit to install everything in properties.kson.

Options:
      --offline  For @cargo packages, use only the existing global Cargo cache
  -h, --help     Print help
```
<!-- cli-help:end -->

## mikasa rust

Prepare local Rust sources for ordinary imports in Native AOT

**Practical example**

Show explicit preparation of local Rust.

```sh
mikasa rust --help
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
Prepare local Rust sources for ordinary imports in Native AOT

Usage: mikasa rust <COMMAND>

Commands:
  bind  Compile a trusted .rs file or local Cargo library into a cached native scalar adapter
  help  Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```

<!-- cli-help:start -->
```text
Prepare local Rust sources for ordinary imports in Native AOT

Usage: mikasa rust <COMMAND>

Commands:
  bind  Compile a trusted .rs file or local Cargo library into a cached native scalar adapter
  help  Print this message or the help of the given subcommand(s)

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa rust bind

Compile a trusted .rs file or local Cargo library into a cached native scalar adapter

**Practical example**

After reviewing the file, prepare the adapter and print 42 in hosted AOT.

```sh
mikasa rust bind ./helper.rs --trust
mikasa run --backend native --services rust-main.mika
```

**Verified actual output** · Linux x86-64 · exit code(s) 0, 0

```text
$ mikasa rust bind ./helper.rs --trust
Prepared native Rust import: ./.mikasa/cargo/rs-703612dac4c1959407817727fbc58e75147e235f1ee06bb2db43b863b0776/adapter-linux-x86_64.mika

$ mikasa run --backend native --services rust-main.mika
42
```

**Generated artifacts:** `Rust adapter 1` (403.64 KiB).

![Real output of mikasa rust bind](https://liy77.github.io/mikasa/assets/cli-mikasa-rust-bind.png)

<!-- cli-help:start -->
```text
Compile a trusted .rs file or local Cargo library into a cached native scalar adapter

Usage: mikasa rust bind [OPTIONS] <RS_FILE|CRATE_DIR|CARGO_TOML>

Arguments:
  <RS_FILE|CRATE_DIR|CARGO_TOML>

Options:
      --trust  Authorize compilation and any build scripts for the reviewed local Rust source
  -h, --help   Print help
```
<!-- cli-help:end -->

## mikasa cargo

Fetch Rust registry crates and manage explicit native adapters

**Practical example**

Show Cargo cache and adapter operations.

```sh
mikasa cargo --help
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
Fetch Rust registry crates and manage explicit native adapters

Usage: mikasa cargo <COMMAND>

Commands:
  fetch   Fetch @cargo/NAME[@VERSION], or restore the recorded Cargo lock
  remove  Remove an @cargo dependency from the project graph offline; keep the shared cache
[… 4 lines omitted …]
Options:
  -h, --help  Print help
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa cargo fetch

Fetch @cargo/NAME[@VERSION], or restore the recorded Cargo lock

**Practical example**

Restore the crate from existing cache without running build.rs.

```sh
mikasa cargo fetch @cargo/libm@0.2.16 --offline
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
@cargo/libm 0.2.16
Cargo registry cache: <cargo-cache>
Locked transitive graph: .mikasa/cargo/Cargo.lock
Download only; no Rust build, Cargo install, or build script execution.
[diagnostic]
Locking 1 package to highest compatible version
```

<!-- cli-help:start -->
```text
Fetch @cargo/NAME[@VERSION], or restore the recorded Cargo lock

Usage: mikasa cargo fetch [OPTIONS] [@cargo/NAME[@VERSION]]

Arguments:
  [@cargo/NAME[@VERSION]]

Options:
      --offline
  -h, --help     Print help
```
<!-- cli-help:end -->

## mikasa cargo remove

Remove an @cargo dependency from the project graph offline; keep the shared cache

**Practical example**

Remove the project dependency while retaining the cache.

```sh
mikasa install @cargo/libm@0.2.16 --offline
mikasa cargo remove @cargo/libm
```

**Verified actual output** · Linux x86-64 · exit code(s) 0, 0

```text
$ mikasa install @cargo/libm@0.2.16 --offline
@cargo/libm 0.2.16
Cargo registry cache: <cargo-cache>
Locked transitive graph: .mikasa/cargo/Cargo.lock
Download only; no Rust build, Cargo install, or build script execution.
[diagnostic]
Locking 1 package to highest compatible version

$ mikasa cargo remove @cargo/libm
Removed @cargo/libm from project lock; shared Cargo cache retained.
Cargo registry cache: <cargo-cache>
Locked transitive graph: .mikasa/cargo/Cargo.lock
Download only; no Rust build, Cargo install, or build script execution.
```

<!-- cli-help:start -->
```text
Remove an @cargo dependency from the project graph offline; keep the shared cache

Usage: mikasa cargo remove <@cargo/NAME>

Arguments:
  <@cargo/NAME>

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa cargo unbind

Remove this host's generated project adapter wrapper; keep the shared binary and cache

**Practical example**

Remove the generated wrapper for this target; the cache remains.

```sh
mikasa install @cargo/libm@0.2.16 --offline
mikasa cargo bind @cargo/libm --manifest adapter/Cargo.toml --exports exports.json --trust
mikasa cargo unbind @cargo/libm
```

**Verified actual output** · Linux x86-64 · exit code(s) 0, 0, 0

```text
$ mikasa install @cargo/libm@0.2.16 --offline
@cargo/libm 0.2.16
Cargo registry cache: <cargo-cache>
Locked transitive graph: .mikasa/cargo/Cargo.lock
Download only; no Rust build, Cargo install, or build script execution.
[diagnostic]
Locking 1 package to highest compatible version

$ mikasa cargo bind @cargo/libm --manifest adapter/Cargo.toml --exports exports.json --trust
Native Cargo adapter: ./.mikasa/cargo/libm/adapter-linux-x86_64.mika

$ mikasa cargo unbind @cargo/libm
Removed native Cargo adapter wrapper for @cargo/libm; shared cache retained.
```

**Generated artifacts:** `Rust adapter 1` (407.1 KiB).

<!-- cli-help:start -->
```text
Remove this host's generated project adapter wrapper; keep the shared binary and cache

Usage: mikasa cargo unbind <@cargo/NAME>

Arguments:
  <@cargo/NAME>

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa cargo bind

Explicitly compile a trusted locked Rust cdylib with declared C ABI exports (not a download)

**Practical example**

Compile only the reviewed Rust adapter; the AOT program confirms two libm operations.

```sh
mikasa install @cargo/libm@0.2.16 --offline
mikasa cargo bind @cargo/libm --manifest adapter/Cargo.toml --exports exports.json --trust
mikasa run --backend native --services cargo-main.mika
```

**Verified actual output** · Linux x86-64 · exit code(s) 0, 0, 0

```text
$ mikasa install @cargo/libm@0.2.16 --offline
@cargo/libm 0.2.16
Cargo registry cache: <cargo-cache>
Locked transitive graph: .mikasa/cargo/Cargo.lock
Download only; no Rust build, Cargo install, or build script execution.
[diagnostic]
Locking 1 package to highest compatible version

$ mikasa cargo bind @cargo/libm --manifest adapter/Cargo.toml --exports exports.json --trust
Native Cargo adapter: ./.mikasa/cargo/libm/adapter-linux-x86_64.mika

$ mikasa run --backend native --services cargo-main.mika
true
true
```

**Generated artifacts:** `Rust adapter 1` (407.1 KiB).

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa remove

Remove a dependency from properties.kson and properties.lock

**Practical example**

Shortcut to remove the declared Cargo dependency.

```sh
mikasa install @cargo/libm@0.2.16 --offline
mikasa remove @cargo/libm
```

**Verified actual output** · Linux x86-64 · exit code(s) 0, 0

```text
$ mikasa install @cargo/libm@0.2.16 --offline
@cargo/libm 0.2.16
Cargo registry cache: <cargo-cache>
Locked transitive graph: .mikasa/cargo/Cargo.lock
Download only; no Rust build, Cargo install, or build script execution.
[diagnostic]
Locking 1 package to highest compatible version

$ mikasa remove @cargo/libm
Removed @cargo/libm from project lock; shared Cargo cache retained.
Cargo registry cache: <cargo-cache>
Locked transitive graph: .mikasa/cargo/Cargo.lock
Download only; no Rust build, Cargo install, or build script execution.
```

<!-- cli-help:start -->
```text
Remove a dependency from properties.kson and properties.lock

Usage: mikasa remove <NAME>

Arguments:
  <NAME>  Crate to remove

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa list

List dependencies declared in properties.kson

**Practical example**

List declared project dependencies.

```sh
mikasa list
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
> Dependencies in properties.kson
  (no dependencies declared)
```

<!-- cli-help:start -->
```text
List dependencies declared in properties.kson

Usage: mikasa list

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa cache

Inspect or clean Mikasa transpilation and registry caches

**Practical example**

Inspect the cache without deleting data.

```sh
mikasa cache status
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
> Mikasa Cache Status
  Registry cache: <home>/.mikasa/cache/registry.json (0 cached packages)
  Transpile cache: ./dist/.cforge_cache.json (0 cached modules)
```

<!-- cli-help:start -->
```text
Inspect or clean Mikasa transpilation and registry caches

Usage: mikasa cache [ACTION]

Arguments:
  [ACTION]  status (default) or clean

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa build

Build a native executable or explicitly annotated Node-API addon

**Practical example**

Generate and run a freestanding ELF on Linux; on Windows use windows-x86_64 and .exe.

```sh
mikasa build main.mika --backend native --target linux-x86_64 -o hello.elf
./hello.elf
```

**Verified actual output** · Linux x86-64 · exit code(s) 0, 0

```text
$ mikasa build main.mika --backend native --target linux-x86_64 -o hello.elf
compiled: hello.elf

$ ./hello.elf
42
```

**Generated artifacts:** `hello.elf` (619 B).

![Real output of mikasa build](https://liy77.github.io/mikasa/assets/cli-mikasa-build.png)

<!-- cli-help:start -->
```text
Build a native executable or explicitly annotated Node-API addon

Usage: mikasa build [OPTIONS] [FILE]

Arguments:
  [FILE]  File (.mika/.mui, or a legacy .crs/.crm) or directory to compile

Options:
  -o, --output <output>    Output executable path; directory for Rust or Node-API builds
      --backend <backend>  Execution backend (default: native); --jit is short for --backend jit [possible values: native, managed, vm, jit, rust]
      --dynamic            Compile to dynamic native code, which accepts everything the VM runs
      --strict             Use only the static native compiler and refuse what it cannot compile
      --services           Build a self-contained executable that carries the host of its native services
      --owned              Build checked source artifact with --backend vm
  -r, --release            Compile in release mode
      --debug              Use debug mode even if the project defaults to release
      --clean              Clean the output directory before compiling
  -b, --bundle             Embed app.bundle into the executable (.mui only)
      --web                Build browser package <name>_web/ for a MocidaUI file
      --target <TARGET>    Native windows-x86_64/linux-x86_64, or an object for ios-arm64/ios-simulator-arm64/macos-arm64/linux-arm64/android-arm64/freebsd-arm64/netbsd-arm64/openbsd-arm64; napi addon; Rust target with --backend rust
      --max-bytes <BYTES>  Refuse native executable exceeding this size
      --gui                Build a Windows GUI executable without a console
      --trust              Prepare missing Rust and Cargo adapters of this native build or run; their code and build scripts run with your privileges
      --allow-ml-kem768    Authorize the closed hosted ML-KEM-768 profile for @pqc
      --guarded-http       Build the closed hosted worker of an @http_guarded program; it carries no grant
      --locked             Verify native source lock
      --lockfile <FILE>
  -V, --verbose            Enable verbose output
  -h, --help               Print help
```
<!-- cli-help:end -->

### A MocidaUI app as a program

```sh
mikasa build --backend native app.mika -o App.exe
```

On Windows, a source with `App()` becomes a program: the `mui-native` host carrying the interface, its icon (`assets/icons/app.ico`) and its version. Each `mikasa run FILE.mika` line of `<app>.sidecar` is compiled ahead of time into `runtime/`, where `mikasa-rt` runs it. Ship the program, `runtime/` and `assets/` together. The build looks for `mui-native.exe` and `mikasa-rt.exe` beside `mikasa.exe`; `MUI_NATIVE_BIN` names another host.


## mikasa format

Pretty-print Mikasa (.mika/.crs) and MocidaUI (.mui / .mika with a view): indentation, spacing, blank lines (comments preserved).

**Practical example**

Format to stdout without editing source.

```sh
mikasa format --stdout main.mika
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
func int answer() { return 42 }
func main() { println(answer()) }
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa lock

Record exact project-local inputs for a direct native build

**Practical example**

Create a source lock and compile only with matching inputs.

```sh
mikasa lock main.mika --target linux-x86_64 -o native.lock
mikasa build main.mika --locked --lockfile native.lock --target linux-x86_64 -o locked.elf
```

**Verified actual output** · Linux x86-64 · exit code(s) 0, 0

```text
$ mikasa lock main.mika --target linux-x86_64 -o native.lock
locked: native.lock

$ mikasa build main.mika --locked --lockfile native.lock --target linux-x86_64 -o locked.elf
compiled: locked.elf
```

**Generated artifacts:** `native.lock` (188 B) · `locked.elf` (619 B).

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa update

Download the latest Mikasa nightly from GitHub and replace this install (no cargo needed)

**Practical example**

Update the active installation to nightly; review the version and prefer a test installation.

```sh
mikasa update
```

**Not executed** · Not executed automatically: replaces the active installation.

<!-- cli-help:start -->
```text
Download the latest Mikasa nightly from GitHub and replace this install (no cargo needed)

Usage: mikasa update

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## mikasa test

Run named test blocks in a Mikasa file

**Practical example**

Run named tests with deterministic seeds.

```sh
mikasa test named-tests.mika
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
test adds two integers ... ok
test mutable borrow writes back ... ok
test a seed stays positive ... ok (16 cases)

3 passed; 0 failed
```

![Real output of mikasa test](https://liy77.github.io/mikasa/assets/cli-mikasa-test.png)

<!-- cli-help:start -->
```text
Run named test blocks in a Mikasa file

Usage: mikasa test [OPTIONS] [FILE] [FILTER]

Arguments:
  [FILE]
  [FILTER]  Only run tests whose name contains this text

Options:
      --list               List test names without running them
      --cases <N>          Number of seeds for a property test [default: 16]
      --backend <backend>  Run the tests as managed AOT code [possible values: managed]
  -h, --help               Print help
```
<!-- cli-help:end -->

## mikasa check

Check source syntax, imports, and warnings without compiling

**Practical example**

Check the AOT subset without executing code.

```sh
mikasa check --backend native main.mika
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
checked: main.mika
```

<!-- cli-help:start -->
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
      --backend <backend>  Check the selected backend, instead of fast source diagnostics [possible values: native, vm, rust]
  -h, --help               Print help
```
<!-- cli-help:end -->

## mikasa jq

Query JSON from stdin or files with a bounded jq-compatible subset

**Practical example**

Extract score from JSON.

```sh
mikasa jq .score data.json
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
42
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa fd

Find regular files by literal names in a directory tree

**Practical example**

Find the file by literal name.

```sh
mikasa fd records . --max-depth 1
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
./records.txt
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa du

Measure regular files in a directory tree

**Practical example**

Measure the file's logical bytes.

```sh
mikasa du records.txt
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
21	records.txt
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa grep

Search text in files or stdin (literal by default; regex with -E)

**Practical example**

Show lines containing Ada.

```sh
mikasa grep -n Ada records.txt
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
1:Ada 42
3:Ada 8
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## mikasa awk

Project fields of text records from files or stdin

**Practical example**

Select the second field of each record.

```sh
mikasa awk '{print $2}' records.txt
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
42
17
8
```

<!-- cli-help:start -->
```text
Project fields of text records from files or stdin

Usage: mikasa awk [OPTIONS] <PROGRAM> [FILES]...

Arguments:
  <PROGRAM>   e.g. '{print $2}', '{print NR, NF, $1}', '/error/', '!/^#/ {print $1}' or '$2 ~ /x/'
  [FILES]...  Read files in order; - or no files reads stdin

Options:
  -F, --separator <SEPARATOR>  Literal field separator. A space collapses runs of space and tab [default: " "]
  -h, --help                   Print help
```
<!-- cli-help:end -->

## astra

Run, verify, and compile Mikasa programs

**Practical example**

Check the Astra version.

```sh
astra --version
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
astra 0.1.0
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra property

Exhaustively test a pure integer predicate using a real host-native executable

**Practical example**

Test all nine integers from -4 to 4 on the native target.

```sh
astra property property.mika --radius 4
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
PASS property: 9 native case(s)
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra run

Run Mikasa source or a portable Astra artifact.

**Practical example**

Run the program in the Astra VM.

```sh
astra run main.mika
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
42
```

<!-- cli-help:start -->
```text
Run Mikasa source or a portable Astra artifact.

Extra args after the file are forwarded to the program (`import { args } from @std`). Use 'astra run -- ARGS' to pass arguments when omitting FILE.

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
<!-- cli-help:end -->

## astra build

Build a portable .ast package or a native executable

**Practical example**

Generate and run a portable VM artifact.

```sh
astra build main.mika -o hello.ast
astra run hello.ast
```

**Verified actual output** · Linux x86-64 · exit code(s) 0, 0

```text
$ astra build main.mika -o hello.ast
compiled: hello.ast

$ astra run hello.ast
42
```

**Generated artifacts:** `hello.ast` (284 B).

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra jq

Query JSON from stdin or files with a bounded jq-compatible subset

**Practical example**

Extract score from JSON.

```sh
astra jq .score data.json
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
42
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra check

Check source with Mikasa, or use --owned or --native to check an Astra subset

**Practical example**

Validate source for AOT without running it.

```sh
astra check --native main.mika
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
(no output)
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra fd

Find regular files by literal names in a directory tree

**Practical example**

Find the file by literal name.

```sh
astra fd records . --max-depth 1
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
./records.txt
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra du

Measure regular files in a directory tree

**Practical example**

Measure the file's logical bytes.

```sh
astra du records.txt
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
21	records.txt
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra native

Build a standalone executable. Short for 'astra build --native'

**Practical example**

Generate a freestanding native ELF and run directly on Linux.

```sh
astra native main.mika --target linux-x86_64 -o hello.elf
./hello.elf
```

**Verified actual output** · Linux x86-64 · exit code(s) 0, 0

```text
$ astra native main.mika --target linux-x86_64 -o hello.elf
compiled: hello.elf

$ ./hello.elf
42
```

**Generated artifacts:** `hello.elf` (619 B).

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra grep

Search text in files or stdin (literal by default; regex with -E)

**Practical example**

Show lines containing Ada.

```sh
astra grep -n Ada records.txt
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
1:Ada 42
3:Ada 8
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra jit

Compile and execute checked scalar Mikasa in process with Cranelift

**Practical example**

Optional Cranelift JIT; requires a jit-enabled build.

```sh
astra jit main.mika --repeat 2
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
42
42
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra awk

Project fields of text records from files or stdin

**Practical example**

Select the second field of each record.

```sh
astra awk '{print $2}' records.txt
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
42
17
8
```

<!-- cli-help:start -->
```text
Project fields of text records from files or stdin

Usage: astra awk [OPTIONS] <PROGRAM> [FILES]...

Arguments:
  <PROGRAM>   e.g. '{print $2}', '{print NR, NF, $1}', '/error/', '!/^#/ {print $1}' or '$2 ~ /x/'
  [FILES]...  Read files in order; - or no files reads stdin

Options:
  -F, --separator <SEPARATOR>  Literal field separator. A space collapses runs of space and tab [default: " "]
  -h, --help                   Print help
```
<!-- cli-help:end -->

## astra watch

Recheck native Mikasa on source changes, reusing verified contracts

**Practical example**

Check once and report statistics without executing.

```sh
astra watch main.mika --once
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
astra watch: ok (0 function proofs reused, 2 checked)
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra test

Run named `test` blocks, or a program with virtual files and a deterministic clock

**Practical example**

Run named VM tests.

```sh
astra test named-tests.mika
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
test adds two integers ... ok
test mutable borrow writes back ... ok
test a seed stays positive ... ok (16 cases)

3 passed; 0 failed
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra lock

Record exact project-local inputs for a direct native build

**Practical example**

Record native executable inputs.

```sh
astra lock main.mika --target linux-x86_64 -o native.lock
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
locked: native.lock
```

**Generated artifacts:** `native.lock` (188 B).

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra native-services

Compile genuine native PE/ELF from checked source and launch its host service companion

**Practical example**

Compute SHA-256 of abc and confirm the Base64 round trip using native services.

```sh
astra native-services service.mika
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad
true
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra native-hosted-json

Execute checked JSON on Windows PE or Linux ELF with a typed broker

**Practical example**

Execute hosted JSON profile and identify the PE/ELF route.

```sh
astra native-hosted-json hosted-json.mika --trace
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
guest computed 71
guest branch true
null kind 0
absent -2
type -3
input -1
index -4
pointer -5
range -7
i64 min -9223372036854775808
[diagnostic]
astra native-hosted-json: target=linux-x86_64 execution=elf-child broker=json-scalar requests=10
```

![Real output of astra native-hosted-json](https://liy77.github.io/mikasa/assets/cli-astra-native-hosted-json.png)

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra targets

List the native targets and the host default

**Practical example**

List supported native targets.

```sh
astra targets
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
Native executable targets (use --target NAME):
  linux-x86_64     Linux ELF (.native) [host default]
  windows-x86_64   Windows PE (.exe)
Plain 'astra build' emits portable .ast bytecode instead.
```

<!-- cli-help:start -->
```text
List the native targets and the host default

Usage: astra targets

Options:
  -h, --help  Print help
```
<!-- cli-help:end -->

## astra native-hosted-pqc

Run a closed ML-KEM-768 source profile as brokered Windows PE or Linux ELF

**Practical example**

Perform local ML-KEM-768 exchange without printing private keys.

```sh
astra native-hosted-pqc pqc.mika --allow-ml-kem768 --trace
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
Hosted ML-KEM-768 exchange complete
[diagnostic]
astra native-hosted-pqc: target=linux-x86_64 execution=elf-child broker=pqc-handles-v1 steps=12
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra jit-pqc

Compile a closed ML-KEM-768 source profile with the Cranelift JIT

**Practical example**

Run ML-KEM-768 profile using optional JIT.

```sh
astra jit-pqc pqc-jit.mika --allow-ml-kem768
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
JIT ML-KEM-768 exchange complete
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra run-guarded

Run explicit .mika source without legacy host network or process calls

**Practical example**

Authorize only the local test server, inside the VM.

```sh
astra run-guarded guarded.mika --allow-http-origin http://127.0.0.1:18080
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
200 Mikasa local fixture
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra native-hosted-file

Execute a checked native PE/ELF file profile with one read grant

**Practical example**

Grant read access to exactly one file by absolute path.

```sh
astra native-hosted-file read.mika --allow-read "$PWD/approved.txt" --trace
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
hello from Mikasa
[diagnostic]
astra native-hosted-file: target=linux-x86_64 execution=elf-child access=single-read host-filesystem=linux
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra native-hosted-list

List one explicitly granted directory from a checked native PE/ELF profile

**Practical example**

List the two names in the granted directory.

```sh
astra native-hosted-list list.mika --allow-list "$PWD/directory" --trace
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
a.txt
z.txt
[diagnostic]
astra native-hosted-list: target=linux-x86_64 execution=elf-child access=single-list host-filesystem=linux
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra native-hosted-write

Replace exactly one explicitly granted file from a checked native PE/ELF profile

**Practical example**

Replace only the granted test file; do not run on important data.

```sh
astra native-hosted-write write.mika --allow-write "$PWD/approved.txt" --trace
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
wrote
[diagnostic]
astra native-hosted-write: target=linux-x86_64 execution=elf-child access=single-atomic-write host-filesystem=linux
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra jit-hosted-file

Execute the closed hosted file profile as Cranelift machine code (optional JIT)

**Practical example**

Optional JIT profile with explicit read grant for one file.

```sh
astra jit-hosted-file read-jit.mika --allow-read "$PWD/jit-granted.txt" --trace
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
4 3 195 90 -1 true false
[diagnostic]
astra jit-hosted-file: execution=cranelift access=single-read
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->

## astra native-hosted-csv

Parse, edit and serialize a bounded CSV table in a native PE or ELF

**Practical example**

Query a UTF-8 cell in hosted CSV profile.

```sh
astra native-hosted-csv hosted-csv.mika --trace
```

**Verified actual output** · Linux x86-64 · exit code(s) 0

```text
7 3 195 44 true
[diagnostic]
astra native-hosted-csv: target=linux-x86_64 execution=elf-child access=literal-csv-cell
```

<!-- cli-help:start -->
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
<!-- cli-help:end -->
