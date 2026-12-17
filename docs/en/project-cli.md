# Project commands and configuration

[Português (Brasil)](../pt-br/project-cli.md)

The optional mikasa.toml stores run and build defaults so you need not repeat them on the command line. It does not replace properties.kson, which still declares the project and Cargo dependencies for the transpiler.

## Get started without memorizing flags

```sh
mikasa init
mikasa config init
mikasa run
mikasa check
astra run
astra build
astra targets
```

Use mikasa config to see which file was found and its defaults. Use mikasa doctor to check the environment before provisioning a toolchain. Inspection commands install no dependencies.

| Goal | Command |
| --- | --- |
| Run via the Rust transpiler | `mikasa run` with Cargo available |
| Explicitly run on the VM | `astra run` or `mikasa vm run` |
| Generate Rust without running the program | `mikasa build` |
| Check sources without invoking Cargo | `mikasa check` |
| Generate a portable .ast artifact | `astra build` |
| Build a native-subset executable | `astra native` |
| Lock native build sources for CI | [astra lock and astra native --locked](astra-native-lock.md) |
| Recheck the native subset on save | `astra watch` |
| Run a test program on the VM | `astra test` |

If Cargo is unavailable, mikasa run may fall back to the VM as before. To choose the VM independently of your PATH, use astra run.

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
- build.release is a transpiler default; it does not change Astra's backend or language features. Use mikasa run --debug to override release = true for one run.
- build.target is a Rust/Cargo target. astra.native_target is separate and accepts linux-x86_64 or windows-x86_64.
- With a Cargo target set, mikasa run builds for it without executing the result, as in explicit cross-compilation.
- astra.watch_interval_ms accepts 25 through 60,000.
- Setting the native target does not make plain astra build produce an executable. Use astra native. Without -o the extension is .native for Linux or .exe for Windows.

The search starts in the explicit file's directory, or the current directory when no file is specified. The nearest mikasa.toml wins. TOML paths are relative to its directory; explicit CLI arguments take precedence. Invalid configuration reports the offending file rather than silently choosing defaults. Explicit Astra run FILE and test FILE do not need to load project configuration.

```sh
mikasa run other.mika -- item --verbose
astra run main.mika -- item --verbose
astra native main.mika --target windows-x86_64 -o demo.exe
```

Arguments after -- go to your program, not the compiler. Astra preserves each backend's documented limits: direct native mode neither replaces the VM nor incorporates Cargo dependencies.

See [the three backends](../../README.md#choose-a-backend), [Astra development tools](astra-dev-tools.md), and [the tests](../../tests/README.md).

## Text functions for command-line input

The mika module also provides four pure functions on the transpiler and VM:

| Function | Result |
| --- | --- |
| `split_once(text, separator)` | Optional pair split at the first literal occurrence; None if absent. An empty separator gives Some(("", text)). |
| `split_words(text)` | Words separated by Unicode whitespace; no quote handling or shell rules. |
| `strip_prefix(text, prefix)` | Text with a literal prefix removed, or None. |
| `strip_suffix(text, suffix)` | Text with a literal suffix removed, or None. |

These calls are not supported in the direct AOT subset.
