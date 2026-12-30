# What’s new in Mikasa and Astra

[Português (Brasil)](../pt-br/whats-new.md)

## Built-in libraries in the editor

`mikasa-lsp` and `mikasa check` discover built-in libraries from hosted `std/native_*.mika` modules and the Astra service table. Adding a library no longer requires a second manual list in the editor. See [project commands](project-cli.md).

## Bound SQL and `cat!`

`Db` accepts `$1`, `$2`, … on SQLite and Postgres, checks the bind count and keeps values out of the SQL text. The built-in `cat!` macro joins any number of strings. See [SQLite and Postgres](mikasa-db.md) and [declarative macros](macros.md).

## SQLite and Postgres

The hosted `Db` class in `@db` opens SQLite files and Postgres URLs, binds JSON parameters and returns query rows as JSON. `mikasa-lsp` highlights SQL inside strings and completes keywords, tables and columns. See [SQLite and Postgres](mikasa-db.md).

## Managed AOT backend

`mikasa run`, `build` and `test` accept `--backend managed`, which compiles classes, closures, collections and `json` to x86-64 code with a garbage-collected runtime. See [Managed AOT backend](managed-aot.md).

## One Mikasa syntax

The Precise dialect (`syntax = "rust"` or `"precise"` in `properties.kson`) and the `mikasa port-rust` command were removed. Use `mikasa build --backend rust` to generate Rust, or `mikasa rust bind` to import Rust sources from Native AOT. See [Native packages](native-packages.md).

## Accurate editor diagnostics and MUI help

`mikasa-lsp` recognizes closure parameters, macros, patterns and type names. `mui-lsp` adds hover, completion and go-to-definition for views and more widgets, and works with non-ASCII text. See [Mikasa editor support](project-cli.md) and [MUI editor support](mui.md).

## Richer editor help

`mikasa-lsp` shows the members of library classes on hover, completes locals and imports from other modules, and follows those imports to their definitions. See [editor support](project-cli.md).

## Shared native services

TCP/UDP IPv4/IPv6 and DNS, I/O, MQTT 3.1.1, QUIC, TLS, HTTP(S), cryptography, codecs and system services share one implementation across VM, JIT and brokered AOT. AOT executes machine code with the companion runtime. [Guide and bounds](native-services.md).

## Native standard library and real OS threads

The standalone Windows PE and Linux ELF backend now supports seven portable numeric modules, typed scalar HashMap/HashSet/VecDeque and iterators, real OS clocks/sleep and Duration/Instant/SystemTime, binary32/binary64 scalars and bounded transcendental math, and nine concrete scalar-record derives. Direct AOT can also fill buffers, look up the process environment, run an explicit executable, and communicate over numeric IPv4 TCP/UDP client sockets. Native sync supports up to 64 workers with on-demand stacks, scoped Mutex/RwLock guards and checked immutable Arc payloads (int, bool, string, Vec<int> and Vec<bool>). See the specific guides for supported payloads, bounds and backend differences; this is not wholesale Rust trait or ownership parity.

[Numbers and floats](stdlib-numeric.md) / [Native collections](native-collections.md) / [Native time](native-time.md) / [Native sync](concurrency.md) / [Derives](derives.md) / [Debug diagnostics](debugging-library.md) / [Native I/O](astra-native-streams.md)

## Native AOT and JIT run more of the language

`astra native` and `astra jit` now run `defer`, `guard`, `auto`, scalar function contracts, and `int`/`bool` invariants. `Option<int>` and `Option<bool>` can be parameters, including `guard let Some(...)`. A failed contract or invariant stops the program. See [backend safety](astra-safety.md).

## Named tests, `auto`, and shorter calls

`astra test` and `mikasa test` run `test "name"` blocks with `assert`, including a seeded property test. `auto` infers a binding or a return type. A named local can be passed where the parameter is a reference, and a returned slice can omit its lifetime. `astra run` writes a `&mut` argument back and evaluates those slice examples. See [tests](named-tests.md) and [simpler code](simpler-code.md).

## Write fewer borrow annotations

A supported call can borrow a compatible local owner automatically when the parameter expects a reference. This does not copy the owner or permit a second conflicting mutable loan. For a direct range into a shared vector of integers or booleans, omit the return lifetime. When a Boolean chooses a slice from two inputs, both owners remain borrowed until the result’s last use. There is no general inference for mutable returned slices. See [lifetimes and runnable examples](astra-lifetimes.md).

## Prove a range in native code

Return a checked integer range from an immutable input after a branch establishes both bounds. A true conjunction or a false disjunction can prove both comparisons; a true disjunction cannot. The AOT checker is not a general theorem prover. [Build the guarded month example](blood-inspiracao.md).

## Find and replay a failing input

Use Astra’s native property runner on a trusted, standalone predicate over one or two integers. It enumerates the bounded domain rather than sampling random inputs. Radius 2 means five integers for one input and 25 ordered pairs for two. Reproduce the exact failure with the reported case. Passing does not cover values outside the domain. [Property runner and limits](astra-dev-tools.md).

## Ask an agent for a smaller answer

Request compact output from inspect or verify, read the version tag, then use the reported source location instead of loading an entire file. For scalar ownership diagnostics, `mikasa fix --explain` reports where the borrow starts, where it conflicts and, when known, where it is still used. It does not edit the source. [Agent workflow](agent-workflow.md) · [Borrow diagnostics](borrow-explain.md).

## Check a proof separately from a program

Use Mikasa’s AnTT-inspired proof checker on explicit proof terms in `.mproof` files. Open goals are unfinished obligations, not verified theorems. The separate verify command checks supported obligations inside a Mikasa function; a successful proof file does not certify that function. [Proof syntax and open goals](mikasa-proof.md).

Use the same checkout and a trusted fixture to try each query:

```sh
astra property examples/mikasa/property/bounded.mika --case -3
mikasa inspect examples/mikasa/contracts-combined.mika --function credit --format compact
mikasa verify examples/mikasa/verify_damage.mika --function damage_at --format compact
mikasa fix --explain tests/fixtures/borrow-explain/live.mika
```

## Look up a command or function

[CLI commands and options](cli-reference.md) · [Standard library by module](stdlib-reference.md).
