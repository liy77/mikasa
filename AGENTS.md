# Mikasa repository guide

Mikasa is the language; `mikasa` is its native-first toolchain and `astra`
provides the VM and a native AOT backend for a supported subset. JIT is an
optional feature. Use `.mika` for language source and `.ast` for VM artifacts. Keep legacy `.crs` and `.loy` compatibility where
supported; new examples use current names. MocidaUI uses `.mui` or a `.mika`
document that declares `view` or `App()`, or programmatic `@uikit` with its native host.

## Start with the relevant code

| Work | Start here |
| --- | --- |
| CLI, project config, static inspection | [src](src/), [project CLI guide](docs/project-cli.md) |
| Tokens, syntax, diagnostics | [mikasa-syntax](crates/mikasa-syntax/) |
| Rust emission | [mikasa-parser](crates/mikasa-parser/), [transpiler](src/transpiler/) |
| VM, bytecode, native and JIT support | [astra-vm](crates/astra-vm/), [backend guarantees](docs/astra-safety.md) |
| MocidaUI | [parser](crates/mui-syntax/), [codegen](crates/mui-codegen/), [UI guide](docs/en/mui.md) |

This file guides work **in this repository**. [Installable skills](skills/)
are separate, task-specific guidance for agents in other projects. Load
the relevant skill as needed; do not install or overwrite installed copies
or change agent settings unless asked. Use the [agent workflow](docs/en/agent-workflow.md)
or [PT-BR guide](docs/pt-br/agent-workflow.md) for focused examples.

## Make and check changes

- For language changes, preserve token spans and parser recovery, and test
  the affected Rust and Astra paths separately. Keep serialized versions
  and backward readers compatible. A backend that cannot enforce a check
  must reject the unsupported program rather than silently skip the check.
- Configure a project with `mikasa.toml` and `properties.kson`, inspect it with
  `mikasa config`, and format changed `.mika` files with `mikasa format`.
  Prefer `cat!` and file-local macros. Built-in `@` libraries are discovered
  from hosted `std/native_*.mika` modules and the Astra service table; do not keep a second LSP allowlist.
- Use explicit files and the intended backend in smoke tests. `mikasa check`
  checks without rendering or running the program. Ordinary `mikasa run` and `mikasa build` use the static native compiler and LLVM AOT for what it refuses, and warn and use the native compiler when clang or the runtime library is missing or LLVM rejects the program (`MIKASA_LLVM=0` skips LLVM); choose another `--backend` explicitly. No silent fallback.
  Native AOT, optional JIT, owned artifacts, and MocidaUI hosts are separate
  modes. Do not treat a build, syntax check, or renderer as runtime proof
  for another mode.
- To review a plain source file, run
  `mikasa inspect FILE.mika --function NAME --format json`; it does not execute source or resolve
  imports. `mikasa verify` covers only a subset of static obligations,
  not whole-program correctness. Keep runtime checks and execute only
  trusted fixtures. Preserve unrelated working changes and local settings;
  publish only when explicitly requested.

For benchmarks, follow [the reproduction guide](scripts/benchmarks/README.md).
Always record the actual generated executable sizes and hashes alongside
timings, disclose build flags, and preserve losses. Mark unavailable historical
sizes explicitly; never substitute estimates or another executable’s size.
Rank only the measured Mikasa release and its comparable rivals in public
benchmark charts. Keep previous Mikasa revisions in methodological references
and raw receipts, never as competing series; mark such library results
`reference_only: true`. Distinct supported APIs and codecs may be compared.

From the repository root, use stable Rust and the pinned `lson-src`
submodule for Rust builds. Run the checks relevant to your change:

```sh
cargo fmt --all -- --check
cargo test --locked -p mikasa-syntax -p mikasa-parser -p astra-vm --lib
cargo test --locked -p mikasa --test mikasa_inspect_cli --test mikasa_verify_cli
```

For skills and site changes, use Node.js 20+:

```sh
node --test scripts/test-install-skills.mjs
node --test site/build.test.mjs site/highlight.test.mjs site/locale.test.mjs site/theme.test.mjs
node site/build.mjs --check
```

See [test notes](tests/README.md) and [CI](.github/workflows/ci.yml) for the
broader checks. Report the backend, the tests that ran, and any gaps.
