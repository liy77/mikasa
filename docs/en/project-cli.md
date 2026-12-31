# Project commands and configuration

[Português (Brasil)](../pt-br/project-cli.md)

Declare execution defaults and package preparation directly in properties.kson. The optional legacy mikasa.toml remains a fallback for existing projects.

## Get started without memorizing flags

```sh
mikasa init
mikasa run
mikasa check
mikasa check --backend native
mikasa build
```

Edit the commented $runtime section in properties.kson when needed. The old mikasa config init command creates optional TOML fallback settings. Use mikasa config to see which file was found and its defaults. Use mikasa doctor to check the environment before provisioning a toolchain. Inspection commands install no dependencies.

| Goal | Command |
| --- | --- |
| Run via the Rust transpiler | `mikasa run --backend rust` with Cargo available |
| Explicitly run on the VM | `mikasa run --backend vm` |
| Generate Rust without running the program | `mikasa build --backend rust` |
| Check sources without invoking Cargo | `mikasa check` |
| Generate a portable .ast artifact | `mikasa build --backend vm` |
| Build a native-subset executable | `mikasa build` |
| Lock native build sources for CI | [astra lock and astra native --locked](astra-native-lock.md) |
| Recheck the native subset on save | `astra watch` |
| Run a test program on the VM | `astra test` |

Native AOT is the ordinary source default. Choose the VM or Rust explicitly; Rust requires Cargo.


## Dependencies

Use the [Native AOT package manager](native-packages.md) to install Mikasa source from GitHub, fetch registry crates into a shared cache, and connect trusted native adapters.

## Declarative properties.kson

A project can declare its registry packages, local Rust adapter inputs and execution settings in one file.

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

After reviewing the Rust code and locked dependencies:

```sh
mikasa prepare --trust
mikasa run
```

`prepare --offline --trust` uses Cargo's existing shared cache. If only registry packages are declared, no `--trust` flag is required. Any configured Rust adapter requires explicit `--trust` before preparation starts; downloading a crate alone does not execute build scripts. Adapter labels are descriptive only: source imports still refer to the local file or crate path. Local Cargo crates require existing locks.

The `$cargo` requirements are restored in one Cargo fetch graph and kept in the managed Cargo manifest and transitive lock under `.mikasa/cargo`. The source properties file is not rewritten by declarative preparation. Existing manually registered Cargo packages are retained; remove them explicitly with `mikasa cargo remove @cargo/NAME`.

| Runtime key | Meaning |
| --- | --- |
| entry | Source path relative to the project root |
| backend | native, managed, vm, rust, or jit; run/build default |
| services | Grants host services for native run only |
| wsl | Use WSL for hosted native services; requires services = true |
| timeout_seconds | Hosted execution timeout, 1–3600 seconds (default 120) |
| native_target | Native target for direct builds/runs |
| rust_target | Rust/Cargo target |
| output_dir | Build output path relative to project root |
| release | Release build default |
| watch_interval_ms | 25–60000 milliseconds |

The nearest properties.kson with these sections defines the project root.
The CLI wins over KSON; same-root mikasa.toml fills settings absent from KSON.
An explicit non-native backend suppresses the inherited native services grant.
Use `mikasa run --no-services` or `mikasa run --no-wsl` to disable a configured grant for one run. An explicit CLI timeout takes precedence.
`mikasa build --services` writes one executable that carries its host services. `--dynamic` and `--strict` choose between the dynamic and static native compilers; see [dynamic native code](aot-stdlib-coverage.md#dynamic-native-code).
The `services = true` setting is an explicit configuration grant of host access: use it only in reviewed projects. It is not a sandbox.

Run, check and build never call prepare automatically; missing or stale native
adapters fail rather than compiling Rust implicitly, and configured services
are not inherited by build or static check. Fast check remains the default
unless a backend-specific check is explicitly requested.

## Example mikasa.toml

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

- project.entry identifies the main source.
- build.output_dir selects the output directory. The transpiler places the generated Rust project under rust/. Add custom output directories to .gitignore.
- build.release is a transpiler default; it does not change Astra's backend or language features. Use mikasa run --backend rust --debug to override release = true for one run.
- build.target is a Rust/Cargo target. astra.native_target is separate and accepts linux-x86_64 or windows-x86_64.
- With a Cargo target set, mikasa run --backend rust builds for it without executing the result, as in explicit cross-compilation.
- astra.watch_interval_ms accepts 25 through 60,000.
- Setting the native target does not make plain astra build produce an executable. Use astra native. Without -o the extension is .native for Linux or .exe for Windows.

The search starts in the explicit file's directory, or the current directory when no file is specified. The nearest mikasa.toml wins. TOML paths are relative to its directory; explicit CLI arguments take precedence. Invalid configuration reports the offending file rather than silently choosing defaults. Explicit Astra run FILE and test FILE do not need to load project configuration.

```sh
mikasa run --backend rust other.mika -- item --verbose
mikasa run --backend vm main.mika -- item --verbose
mikasa build main.mika --target windows-x86_64 -o demo.exe
```

Arguments after -- go to your program, not the compiler. Astra preserves each backend's documented limits: direct native mode neither replaces the VM nor incorporates Cargo dependencies.

See [the three backends](../../README.md#choose-a-backend), [Astra development tools](astra-dev-tools.md), and [the tests](../../tests/README.md).

## Text functions for command-line input

The mika module also provides four pure functions on the transpiler, the VM and Native AOT:

| Function | Result |
| --- | --- |
| `split_once(text, separator)` | Optional pair split at the first literal occurrence; None if absent. An empty separator gives Some(("", text)). |
| `split_words(text)` | Words separated by Unicode whitespace; no quote handling or shell rules. |
| `strip_prefix(text, prefix)` | Text with a literal prefix removed, or None. |
| `strip_suffix(text, suffix)` | Text with a literal suffix removed, or None. |

See [standard library coverage in Native AOT](aot-stdlib-coverage.md) for the other `@std` functions.

## Editor support (mikasa-lsp)

`mikasa-lsp` provides completion, hover, signature help and go-to-definition for `.mika` files. The editor extension in `editors/vscode` finds the server through `mikasa.serverPath`; the default searches the workspace build, `$MIKASA_PATH/bin`, `~/.mikasa/bin` and `PATH`. Changing that setting restarts the server.

- **Hover** on a library class such as `Buffer` or `Fs` lists its methods. Hover also shows library notes, the inferred type of locals and the `//` or `///` comment above a declaration.
- **Completion** offers parameters and locals in scope, declarations of the current file, imports from local Mikasa modules and library classes, including `SystemTime::now()`. Import lists and module paths complete as you type.
- **Members** are inferred for `Vec`, text and library values, also inside branches and loops. Text includes `byte_len` and `byte_at`.
- **Go to definition** follows locals and imports into local modules or into a copy of the bundled library source.
- **Diagnostics** follow bindings from typed closures, patterns, `if let`, generics and methods, and recognize macros such as `matches!` and type names such as `str`. `view` and `App` declarations in `.mika` files are left to `mui-lsp`.
- **Built-in libraries** are discovered from hosted `std/native_*.mika` modules and the Astra service table. A new `@name` such as `@db` is known to `mikasa check` and `mikasa-lsp` without a second editor list. Alias spellings that differ from the file name stay in the reserved alias table.
