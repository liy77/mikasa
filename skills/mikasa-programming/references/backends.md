# Backend details for Mikasa application code

## Source selection and effect contracts

`#[config(...)]` selects the next top-level item or import, before active
dependencies are resolved. Stacked attributes are ANDed. Use quoted values for
`target_os`, `target_arch`, `target_family`, and `backend` (`vm`, `native`,
`rust`); `unix`, `windows`, `all(...)`, `any(...)`, and `not(one_condition)`
are also supported. VM uses the host; the Rust backend uses the effective Cargo
target; a native explicit target chooses the target facts. An `.ast` freezes VM
selection at build time, not at replay time.

`import("relative/path.mika")` textually includes a local Mikasa source. Use
`import { name } from module` for named imports. Known named standard-library
bindings can be checked, but arbitrary named modules and Rust calls can be
opaque in annotated functions. Textual inclusion lets the capability checker
follow direct calls across files. Recognized effects are `io`, `fs`, `net`,
`process`, `time`, and `env`; declaring one does not make an unknown call
verifiable or implement the operation in every backend. This is a static
contract, not a runtime sandbox. Unannotated code is not automatically denied
effects. Inspect and verify plain source before executing; see the main skill.

## VM utility libraries

Use named imports, not subprocesses. A local module of the same name can take
precedence. These are deliberately smaller APIs than the Unix tools:

| Import | Shape |
| --- | --- |
| `import { grep } from @grep` | `grep(text, literal)` finds lines; not a regular expression. |
| `import { awk } from @awk` | `awk(text, column, delimiter)` selects fields; first field is 1, column 0 is the whole line. |
| `import { fd } from @fd` | `fd(root, name_substring)` finds regular files, excluding dot entries by default. |
| `import { du } from @du` | `du(root)` sums logical file bytes, not allocated blocks. |
| `import { jq } from @jq` | `jq(json_text, ".items[].id")` selects compact JSON fragments, not arbitrary jq filters. |

The VM-only deterministic test environment uses virtual files and a scoped
clock. Run the shipped fixture from its directory:

```sh
astra test services.mika --time-ms 1700000000000 --file input.txt=input.txt
```

Expect the fixture text, `1700000000000`, the in-memory result, and
`1700000000030`. There is no `result.txt` on the host. A virtual file miss does
not fall through to disk. Test mode is not an untrusted-code sandbox and does
not load Rust, Cargo, Wasm, or the MocidaUI host. Do not extend this claim to
normal VM runs, Cargo builds or foreign hosts.

## Rust interoperability

- `mikasa` can lower supported Rust file imports and link a local Cargo library
  as a Rust dependency. Prefer the explicit Cargo directory form for projects
  meant to work with both Mikasa and Astra; a standalone Rust import verified
  in Astra is not a guarantee that the same form works in the Rust backend.
- Astra VM can build an explicitly imported local `.rs` into Wasm. An explicit
  directory import such as `import { score } from "./bridge"` opts into the
  Cargo-package bridge if that folder declares a library package. In a shared
  Rust/VM project, use `crate-type = ["rlib", "cdylib"]`.
- The VM Cargo bridge needs `wasm32-unknown-unknown`, a valid lockfile, and
  locally available dependencies at build time. Export the same symbol names
  as the import using the chosen Rust edition's export attribute. Keep the
  package ABI scalar (`i64` is a good starting point); no Rust references,
  strings, structs, or collections cross this bridge. Do not assume its ABI
  equals the separate standalone-file bridge.
- Cargo runs offline/locked for this VM bridge, but can execute trusted local
  build scripts and proc macros. Offline is not sandboxing. A built `.ast`
  embeds Wasm and can replay without the original Rust sources/toolchain.
- The direct native backend supports neither bridge. Select another backend
  explicitly if the user needs interop; don't describe it as direct native.
