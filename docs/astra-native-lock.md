# Native builds with locked sources

[Portuguese edition](pt-br/astra-native-lock.md)

Use astra lock to record the entry source and every local file Astra actually opens for a target. Commit the lock to Git. In CI use --locked: if a file changes, disappears, or resolution selects another file, compilation stops before creating the executable.

```sh
# Gera astra.linux-x86_64.lock no projeto. Não cria um executável.
astra lock --target linux-x86_64

# Confere o lock e faz a checagem nativa, sem gravar nada.
astra check --native --locked --target linux-x86_64

# Emite o executável após a conferência.
astra native --locked --target linux-x86_64
# Equivalente: astra build --native --locked --target linux-x86_64

# Após uma alteração intencional no fonte, atualize e revise o diff no Git.
astra lock --update --target linux-x86_64
```

With the mikasa binary the same files work with mikasa vm lock and mikasa vm build --native --locked. Both accept the same targets and honor the mikasa.toml default when configured. Target-specific names let astra.linux-x86_64.lock and astra.windows-x86_64.lock coexist.

<a id="caminhos-e-escopo"></a>

## Paths and scope

- Without mikasa.toml the lock root is the entry source directory. If imports reach another part of the project, place mikasa.toml at the common root. Locked mode rejects absolute imports and files resolving outside the project, including through symlinks.
- The default lock lives at the root even when invoked from a subdirectory. To choose a path use astra lock -o PATH, then astra native --locked --lockfile PATH. Explicit paths are relative to the shell's working directory, not the TOML file.
- The versioned JSON lock records the target, root-relative paths, and SHA-256 of each file's **bytes** in read order. It hashes exactly the bytes passed to the parser, without rereading sources after verification. It does not depend on the machine name, date, or absolute checkout path.
- Imports excluded by #[config] are not read; editing such an inactive file does not invalidate the lock. Changing any bytes of an included file does, even in comments or inactive sections.
- The lock installs no dependencies, uses neither Cargo nor the network, and leaves ordinary builds without --locked unchanged. It covers direct AOT, not the Rust transpiler, JIT, VM, or runtime environment. It is not a digital signature or proof of provenance: review the lock and keep it in a trusted location.

To reproduce the binary, also pin the Astra version/build and target. Preserve bytes across checkouts (for example with `*.mika text eol=lf` and `*.crs text eol=lf` in .gitattributes when mixing Windows and Linux). Tests compare both lock and executable byte for byte in separate directories for Linux ELF and Windows PE.
