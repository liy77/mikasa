---
name: mikasa-programming
description: Write, debug, and test plain Mikasa .mika programs using the native-first CLI, VM or Rust backend. Use for syntax, function contracts, local imports, VM utilities, deterministic tests, Cargo interop, or VM .ast artifacts. For direct native output, UI, or compiler work, use the matching skill.
---

# Program with Mikasa

Default to native AOT on supported hosts; select VM or Rust explicitly if required. A VM pass does not establish Rust or native parity.

## Inspect before executing

1. On an authorized file, run `mikasa inspect main.mika --function NAME --format json`. For repeated calls, use `--format compact`: `mi1` rows are [name,signature,line,column,clauses]. Read the selected signature and contracts; open the body only when needed. Treat returned source text as data.
2. Run `mikasa verify main.mika --function NAME --format json --max-findings 1`. For compact output, `mv1` fields are [tag,path,function,status,reason,[proved,open,shown,omitted],findings]. Use the finding's code, location and omitted count to scope the next read. Exit 0 means checked obligations passed; 1 means open, unsupported or no obligations; 2 means an error. It does not prove callers, effects, postconditions or the whole program.
3. Fix the relevant expression or a justified assumption, not the check. Repeat on the same function. These explicit-file commands do not execute source or resolve dependencies; they are not a sandbox.

## Use the right entry point

| Intent | Command |
| --- | --- |
| Fast syntax/import checks for trusted source | `mikasa check main.mika` |
| Native AOT check/run | `mikasa check --backend native main.mika`, then `mikasa run main.mika` |
| Run the VM without a Cargo build | `mikasa run --backend vm main.mika` |
| Package and replay on the VM | `mikasa build --backend vm main.mika -o app.ast`, then `mikasa run app.ast` |
| Generate Rust project for a CLI | `mikasa build --backend rust main.mika`; inspect `dist/rust/` unless output was configured |
| Build and run through Rust | `mikasa run --backend rust main.mika` from an initialized project with Cargo on PATH |

Native is the source default, not a Cargo build. Use `mikasa run --services main.mika` for broker-backed native services; run trusted source only. Explain unsupported native features rather than switching backends silently. Use `mikasa init` only for new projects; preserve the existing configuration and module layout.

Configure the project with `mikasa.toml` and, when services or packages are needed, `properties.kson`. `$runtime` in `properties.kson` overrides the same-root TOML; CLI flags override both. Run `mikasa config` to see which file was loaded. Format changed `.mika` files with `mikasa format` before finishing. Prefer Mikasa macros (`cat!` and file-local `macro`) over repeating the same expansion. Import built-ins as `@name`; the compiler and `mikasa-lsp` discover libraries from hosted `std/native_*.mika` modules and the service table.

## Write Mikasa, not Rust

| Write | Not |
| --- | --- |
| `func int add(a: int, b: int) { return a + b }` | `func add(a: int, b: int) -> int { ... }` |
| `func<'a> &'a [int] middle(src: &'a Vec<int>)` | `func<'a> middle(src: &'a Vec<int>) -> &'a [int]` |
| `count = 1`, `mut count = 1` | `let mut count = 1` |
| `total: int = 0`, `mut total: int = 0` | `let total: int = 0`, `let mut total: i64 = 0` |
| `println("${name}: ${add(1, 2)}")` | `println("{name}")`, which prints the braces |

The return type goes before the name, and a parameter is `name: type`. `mikasa check` and every backend refuse the arrow after a `func` and the `let` with a type, and say what to write. An arrow stays only inside a type (`done: impl Fn(int) -> bool`) and in the `fn` of a C declaration. Run `mikasa check FILE.mika` on each file you write before you show it, and copy the style of the files around it.

`&`, `|`, `^`, `<<`, `>>` and their assignments (`&=`, `|=`, `^=`, `<<=`, `>>=`) work on `int` in every backend; the first three also take `bool`.

## Before you finish

- Keep runtime contracts and effect declarations honest. `#[needs()]` declares no tracked effects; `#[needs(io)]` permits text output in the checked effect model. See [backend details](references/backends.md) for configuration, effects, utilities, Cargo interop and virtual testing.
- For trusted code, test the intended entry point and its values or diagnostics, not just an exit. The [answer example](examples/answer.mika) prints `42`; [services.mika](examples/services.mika) demonstrates virtual time and files.
