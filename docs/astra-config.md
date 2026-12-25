# Conditional configuration in Mikasa

[Portuguese edition](pt-br/astra-config.md)

Use `#[config(...)]` to select imports and top-level items before libraries are resolved. Each condition applies to **the next item**, not the entire file. Two stacked conditions must both be true.

```mika
#[config(target_os = "windows")]
import { open_data } from windows_impl

#[config(unix)]
import { open_data } from unix_impl

#[config(backend = "vm")]
import { fd } from @fd
```

This neither installs libraries nor opens a DLL or .so directly. It selects among Mikasa modules, libraries already exposed by the backend, and supported forms of interoperability. Inactive paths are not searched. Active imports follow normal resolution rules.

| Condition | Selects |
| --- | --- |
| `target_os = "windows"`, `target_os = "linux"` | Target operating system. |
| `target_arch = "x86_64"` | Target architecture. |
| `target_family = "unix"`, `windows`, `unix` | Target family; the shortcuts test family membership. |
| `backend = "vm"`, `backend = "native"`, `backend = "rust"` | Astra VM, Astra machine-code backend, or Mikasa transpiler. |
| `all(...)`, `any(...)`, `not(...)` | AND, OR, negation. Negation takes exactly one condition. |

The VM uses the platform running Astra. Bytecode builds with `astra build` record the selection in the .ast contents; moving the file does not reevaluate conditions. With `astra build --native`, selection follows --target or the host default. A Linux-to-Windows build selects the Windows implementation at build time. The `mikasa build --backend rust` transpiler uses the effective Rust build target, including --target. For dependencies with custom Cargo configuration that does not identify a single target, specify a supported target explicitly. Editor diagnostics use the local machine's target and the rust backend.

```sh
astra run examples/mikasa/config/main.mika
astra build --native --target linux-x86_64 examples/mikasa/config/main.mika -o config-linux
astra build --native --target windows-x86_64 examples/mikasa/config/main.mika -o config.exe
```

For example, to import a system library already exposed in the VM:

```mika
#[config(backend = "vm")]
import { fd } from @fd

#[config(backend = "vm")]
func main() {
    println(fd(".", ".mika"))
}

#[config(not(backend = "vm"))]
func main() {
    println("busca de arquivos disponível no modo VM")
}
```

Annotations apply to top-level items such as imports, functions, and type declarations, not statements inside functions. They do not declare or download system dependencies. Invalid conditions produce source errors; selected code remains subject to backend checks and limits.

<a id="verificação-e-medição"></a>

## Verification and measurement

```sh
cargo test --locked -p mikasa-syntax -p astra-vm -p mikasa-lsp
cargo test --locked -p mikasa --test transpiler_config
cargo run --release --locked -p astra-vm --example native_owned_bench
```

Without a configuration marker, selection returns the original text by reference without copying or tokenizing. The native backend takes the CLI's AST by value without cloning. The microbenchmark compares both interfaces using an already parsed 700-function AST; it excludes CLI startup, disk reads, parsing, and generated program execution.
