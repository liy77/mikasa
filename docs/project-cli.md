# Project commands and configuration

The optional `mikasa.toml` file stores run and build defaults so you do not need to repeat them on the command line. It does not replace `properties.kson`, which still declares the project and Cargo dependencies for the transpiler.

## Get started without memorizing flags

```sh
mikasa init
mikasa config init
mikasa run
mikasa check
mikasa check --backend native
mikasa build
```

Use `mikasa config` to see which file was found and which defaults it contains. Use `mikasa doctor` to check your environment before provisioning a toolchain. Inspection commands do not install dependencies.

| Goal | Command |
| --- | --- |
| Run through the Rust transpiler | `mikasa run --backend rust` with Cargo available |
| Run explicitly in the VM | `mikasa run --backend vm` |
| Generate Rust without running the program | `mikasa build --backend rust` |
| Check sources without invoking Cargo | `mikasa check` |
| Try to prove index bounds and integer division safety | [`mikasa verify`](mikasa-verify.md) |
| Generate a portable `.ast` artifact | `mikasa build --backend vm` |
| Generate a native-subset executable | `mikasa build` |
| Lock native build sources for CI | [`astra lock` and `astra native --locked`](astra-native-lock.md) |
| Recheck the native subset on save | `astra watch` |
| Run a test program in the VM | `astra test` |

For named imports from the bundled `text_data` module in direct AOT, use `astra check FILE.mika --native --target windows-x86_64` (or `linux-x86_64`) without a source lock. `astra watch` does not resolve those imports. See [text data on direct AOT](en/text-data.md#standalone-astra-aot).

Native AOT is the ordinary source default. Choose the VM or Rust explicitly; Rust requires Cargo.

## Dependencies

Use the [Native AOT package manager](native-packages.md) for pinned GitHub packages, shared Cargo downloads and trusted native adapters.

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

- `project.entry` points to the main source file.
- `build.output_dir` selects the output directory. The transpiler writes the generated Rust project in the `rust/` subdirectory. Add custom output directories to `.gitignore`.
- `build.release` is a transpiler default; it does not change Astra's backend or language features. Use `mikasa run --backend rust --debug` to override `release = true` for one invocation.
- `build.target` selects a Rust/Cargo target. `astra.native_target` is separate and accepts `linux-x86_64` or `windows-x86_64`.
- When a Cargo target is configured, `mikasa run --backend rust` builds for that target without running the result, as in the explicit cross-compilation flow.
- `astra.watch_interval_ms` accepts values from 25 to 60,000.
- Setting a native target does not turn a plain `astra build` into an executable build; use `astra native` for that. Without `-o`, the output uses `.native` for Linux or `.exe` for Windows.

Configuration discovery starts in the explicit source file's directory, or in the current directory when no source file is given. The nearest `mikasa.toml` applies. TOML paths are relative to the containing directory; explicit command-line arguments take precedence. An invalid configuration reports the file with the problem rather than silently choosing defaults. Explicit Astra `run FILE` and `test FILE` do not require project configuration.

```sh
mikasa run --backend rust other.mika -- item --verbose
mikasa run --backend vm main.mika -- item --verbose
mikasa build main.mika --target windows-x86_64 -o demo.exe
```

Arguments after `--` go to your program rather than to the compiler. Astra retains each backend's documented limits: direct native mode does not replace the VM or embed Cargo dependencies.

See [the three execution paths](../README.md#choose-a-backend), the [Astra developer tools guide](astra-dev-tools.md), and the [tests](../tests/README.md).

## Text functions for terminal input

The `mika` module also has four pure helpers in the transpiler and VM:

| Function | Result |
| --- | --- |
| `split_once(text, separator)` | An optional pair split at the first literal occurrence, or `None` if missing. An empty separator returns `Some(("", text))`. |
| `split_words(text)` | A list of words delimited by Unicode whitespace; it does not interpret quoting or shell rules. |
| `strip_prefix(text, prefix)` | The text after removing a literal prefix, or `None`. |
| `strip_suffix(text, suffix)` | The text after removing a literal suffix, or `None`. |

These calls are not available in the direct AOT subset.
