# Reproduce the CLI reference / Reproduza a referência CLI

The [CLI reference](https://liy77.github.io/mikasa/docs/en/cli-reference/) uses these small inputs and other checked-in examples copied by `scripts/capture-cli-examples.py`. Results are measured subprocess output, not fabricated terminal screens. Paths and ANSI control sequences are normalized; long output is excerpted. Exit status and generated artifact byte sizes are recorded in [the receipt](../../docs/cli-example-results.json). Images are rendered from those recorded results.

From a source checkout, build the SDK once (Rust/Cargo, pinned submodule, Linux x86-64 for the ELF examples):

```sh
cargo build --locked -p mikasa -p astra-vm --bin mikasa --bin astra
python3 scripts/capture-cli-examples.py target/debug/mikasa target/debug/astra
```

For optional JIT examples, build the SDK with `--features mikasa/jit,astra-vm/jit` and append `--jit`. The separate Rust guarded profile uses `--rust-backend`. The updater is deliberately not run: it replaces the active installation. The first source-package example fetches a pinned public GitHub revision. Warm the shared Cargo cache first with `mikasa install @cargo/libm@0.2.16` in a disposable initialized project if needed. The runner uses isolated temporary projects and the existing Cargo cache; it removes only its own temporary projects. It starts a loopback HTTP server at port 18080 for the guarded examples.

To prepare **one** example directory for manual experimentation:

```sh
python3 scripts/capture-cli-examples.py target/debug/mikasa target/debug/astra --fixture-dir ./cli-demo
cd cli-demo
mikasa run main.mika
```

Use an SDK on PATH. The fixture directory must not already exist. The command `mikasa init` itself should be tried in an empty directory. For the guarded examples, from the fixture directory run `python3 -m http.server 18080 --bind 127.0.0.1` in another terminal, then the example CLI command. The file-write example intentionally replaces only the fixture `approved.txt`. Rust adapter examples use reviewed sources and explicit `--trust`; the cache is not a sandbox. On Windows use `.exe` and `windows-x86_64` instead of the ELF command, and the equivalent absolute path syntax for grants. Select one case with `--only "mikasa build"`.

## Português (Brasil)

A [referência CLI](https://liy77.github.io/mikasa/docs/pt-br/cli-reference/) usa estes arquivos simples e outros exemplos versionados. As saídas são reais; caminhos e cores do terminal foram normalizados e trechos longos, resumidos por recorte. Os códigos de saída e tamanhos dos artefatos estão no [registro](../../docs/cli-example-results.json). As imagens são renderizações desse registro.

Os comandos acima compilam o SDK uma vez e reproduzem os exemplos em projetos temporários isolados. O cache Cargo é compartilhado; o instalador não compila as crates. Para JIT, compile com a feature e use `--jit`. Para o perfil Rust restrito, use `--rust-backend`. O atualizador não é executado automaticamente. Para testar manualmente, crie **uma única** pasta com `--fixture-dir` conforme acima. Em Windows use executáveis PE, substituindo `linux-x86_64` por `windows-x86_64` e `.elf` por `.exe`. Os exemplos HTTP usam servidor de teste estritamente local na porta 18080. O teste de escrita substitui apenas o arquivo descartável `approved.txt`.
