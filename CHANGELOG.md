# Changelog

All notable changes to Mikasa and Astra. Versions follow the project's
CalVer scheme (`0.YY.M`, stamped from the build date).

## [Unreleased]

### Added
- `@uikit` `Window.replace_content(draft, timeout)` shows new content inside a running window. See [replacing content](docs/en/native-uikit.md#replacing-content).
- `mui_syntax::format`, the formatter behind `mikasa format` for `.mui` files. See [formatting](docs/en/mui.md#formatting).
- Dynamic native AOT: `mikasa run` and `mikasa build` compile programs the static compiler cannot handle into x86-64 code that shares the VM runtime. `--dynamic` forces it and `--strict` (or `MIKASA_STRICT=1`) disables it. `mikasa build --services` writes a self-contained executable with its host services. See [dynamic native code](docs/en/aot-stdlib-coverage.md#dynamic-native-code).
- Direct AOT accepts every function of classic `@std`, including `is_dir`, `list_dir`, `env`, `readln` and `proc_spawn`, and the value forms of the VM: vectors of any element, `Option` and `Result` methods, `match` patterns, tuples, methods, closures and `std::` paths. See [values and builtin methods](docs/en/aot-stdlib-coverage.md#values-and-builtin-methods).
- Windows executables carry the MS-DOS header and stub, an unwind table, version information, an application manifest and a checksum. `mikasa build --gui` works with the native backend.
- `mui-syntax` style readers for renderers that run every frame: `prop`, `f32_value`, `dim_value`, `color_value`, `eval_dim_value` and the borrowing `string_ref`, `enum_ref` and `keyword` avoid repeated lookups and allocations. `eval_dim_mixed` evaluates dimensions that combine window metrics, signals and conditions. See [style evaluation](crates/mui-syntax/README.md#style-evaluation).
- `scripts/benchmarks/threads/compare.py` compares two `astra` builds on thread, synchronization and code generation fixtures. See [measured speedup](docs/en/concurrency.md#measured-speedup).
- Releases ship `mikasa-tools`, the standalone `grep`, `awk`, `sed`, `jq`, `fd` and `du` executable. `scripts/bench_native_cli.py --mikasa-tools` measures it.
- Cargo features `gpu`, `image`, `pdf`, `db` and `quic` (together `services`) for `astra` and `mikasa`. The default build stays complete. The optional `compact-sdk-cgu1` profile and `scripts/benchmarks/sdk_size.py` help build and measure smaller tools. See [smaller SDK](docs/en/compact-sdk.md).
- Direct AOT accepts generic classes, `Vec<str>`, `Result` parameters, command-line arguments on Windows and standalone `@fs`, `@json`, `@url`, `@std` and utility libraries. See [AOT coverage](docs/en/aot-stdlib-coverage.md).
- `mikasa sed -E` (or `-r`) is accepted, so GNU sed command lines run as written.
- `mikasa fd -e json` (`--extension`, repeatable) keeps only names with that extension, ignoring ASCII case.
- `@db` opens SQLite files and Postgres URLs, binds `$1`, `$2`, … and returns query rows as JSON. `mikasa-lsp` highlights SQL in strings and completes keywords, tables and columns. See [SQLite and Postgres](docs/en/mikasa-db.md).
- Built-in `cat!` joins any number of strings. See [declarative macros](docs/en/macros.md).
- `mikasa check` and `mikasa-lsp` discover built-in libraries from hosted `std/native_*.mika` modules and the Astra service table, so a new `@name` does not need a second editor list.
- `mikasa build APP.mika --target ios-arm64` compiles to an arm64 object for the linker of the platform, as do `ios-simulator-arm64`, `macos-arm64` and `linux-arm64`. Its small C library, `mikasa_aot_rt.c`, is written next to it and starts the program with `mikasa_run`. `#[link(name = "host", kind = "static")] extern "C" { … }` calls the C, Objective-C or Swift it is linked with, with numbers, booleans and text. See [arm64 objects](docs/en/native-cli.md#arm64-objects-for-ios-macos-and-linux).
- `mikasa build --backend native APP.mika` makes a Windows program from a MocidaUI app: the native host with the interface, icon and version inside, and the background programs of `<app>.sidecar` compiled ahead of time into `runtime/`. The new `mikasa-rt` runs them, so the app needs neither the compiler nor the sources.
- VM, JIT and AOT: a file is a module with a name. `import { self, Kind } from crate::llm` gives `llm.ask()` and `Kind`, `import { * } from` brings every export, and `import name from "./file.mika"` uses the name given. Two files may export the same name, and files may import each other.
- VM, JIT and AOT: Rust's `#[cfg(...)]` before an item, a member, a field, a match arm or a statement, with `all`, `any`, `not`, the target keys, `test` and `feature`. What the target leaves out, and every `#[test]` function, is not compiled.
- `0xFF`, `0o17`, `0b101` and `1_000` in the VM, the JIT and AOT, as generated Rust already had.
- `&`, `|`, `^`, `<<` and `>>`, with `&=`, `|=`, `^=`, `<<=` and `>>=`, in the VM, the JIT and AOT, as generated Rust already had. The first three also take booleans. A shift amount outside 0 to 63 stops the program. See [the example](examples/native/bits.mika).
- VM and AOT: a `static` that changes. `static mut COUNT: i32 = 0`, `AtomicI32`, `AtomicBool` and the other atomic numbers keep one value for the whole program, with `load`, `store`, `swap`, `fetch_add` and `fetch_sub`. See [the example](examples/native/statics.mika).
- `@c`: any C signature with up to 16 mixed arguments, pointers, structs in checked memory, UTF-8 and UTF-16 text, callbacks and COM-style methods, in the VM, the JIT, hosted AOT and generated Rust. `#[link(name = "user32")]` opens a library of the operating system, and `extern "system"` is accepted.
- VM, JIT and AOT: `const` and literal `static`, `let`, `let … else`, tuple bindings, and `match` with ranges, tuples, guards, `name @ pattern`, negative numbers, `return`/`break`/`continue` arms and enum variants with named or several fields. AOT also takes `if let … { return }`. See [the example](examples/native/rust_forms.mika).
- `mikasa jq` runs the whole jq language; the simple filters keep their faster route. `mikasa grep` has `-o`, `-l`, `-A`, `-B`, `-C` and `-r`. `mikasa sed` takes line and pattern ranges, `10,20p`, `$d`, `/from/,/to/p`, and several commands with `;` between them.
- `astra main.mika` runs a file in the VM and `mikasa main.mika` with native AOT, without `run`. `--jit` before the file uses the JIT, which both executables now include; build with `--no-default-features` to leave it out.
- Doc comments (`///`, `//!`) and compiler hints such as `#[inline]` no longer stop a program from building with the VM and AOT.
- `@http`: connection reuse, HTTP/2, `start`/`wait`/`read_line` for streamed and side by side requests, `download`, `body_file`, `append_body`, forms and multipart, `json`, `bearer`, `query`, gzip, proxy, system certificates and `connect_ahead`, in the VM, the JIT, hosted AOT and precise projects. The fixed limits on open handles, headers and bodies are gone; `limit(bytes)` sets one for untrusted servers.

### Changed
- The GUI installer runs in a single window in English or Portuguese, lists the package contents, offers free alternative destinations, shows real progress, and explains errors and first steps. `MIKASA_INSTALL_LANG` selects the language.
- `mikasa format` exits with 1 for a missing or unsupported path and for a `.mui` file it cannot format safely.
- Native threads: each of the 64 worker slots reuses one OS thread, and a blocked thread spins briefly before sleeping in the kernel until the state it waits for changes. Reads of an `int` or `bool` Arc take no lock. See [concurrency](docs/en/concurrency.md).
- Native: text checkpoints are left out where no text is made, locals are updated in place, operands are read later when that is safe, and common vector operations are inlined inside loops.
- `@task` jobs run on a pool of reused threads, and hosted launches notice a finished program sooner. See [tasks](docs/en/native_services_tasks.md).
- `mikasa --version` prints one line.
- Buffered HTTP/2 GET and HEAD requests over HTTPS in the VM and hosted AOT go through Hyper directly on the calling thread. `scripts/benchmarks/http/profiler.py` and `compare.py` profile and compare builds. See [HTTP connections](docs/en/native_services_http.md).
- `--no-default-features` now also leaves out the optional services. Use `--no-default-features --features services` to leave out only the JIT.
- Module aliases are read with a dot: `import fs from @fs` gives `fs.exists(path)`. `fs::exists` is an error, and `mikasa-lsp` offers the fix. See [module access](docs/en/module-visibility.md#module-access).
- `func name(...) -> T` and `let name: T = value` are errors in `mikasa check`, the editor and every backend, and the message gives the line to write: `func T name(...)`, `name: T = value`. `fn` and the arrows inside types are as before.
- The library is named in `snake_case`: `Fs::read_bytes`, `Buffer::from_bytes`, `text.to_bytes()`. The camelCase names still build; each prints one warning a file with the present name. A name the program declares itself is left alone.
- The words of the language are `snake_case` too: `will_set`, `did_set`, `new_value`, `old_value` and `build_block`. The old spellings still build. Markers keep theirs: `@propertyWrapper`, `@resultBuilder`.
- Native: a vector takes its storage from a pool of freed pages instead of asking the system each time. 100,000 short vectors went from 1,582 ms to 2 ms on Windows.
- Native services on Windows: calls travel through shared memory, as they already did on Linux. One call went from 16 µs to under 1 µs.
- `mikasa run` keeps the compiled native program (in `~/.astra/cache/run`, or `ASTRA_CACHE_DIR`) and starts it at once while its sources, imports and compiler are the same. A program of 15,000 lines went from 8 s to under half a second to start. `MIKASA_NO_RUN_CACHE=1` turns it off.
- `Binary::zlib_decompress_range_into`: pieces read one after the other go on with the same stream. A result of 12 MB read in pieces of 128 KiB is inflated once, not about fifty times over.
- Native: a contract that does not hold names its function.
- Mikasa built-in libraries now use the reserved `@` namespace (`@std`, `@quic`, `@mqtt`, `@tcp`, `@udp`, `@io`, `@http` and more). Previous imports retain their behavior; `@http_legacy` and `@net_legacy` select the historical APIs.
- Moved the Rust backend to `src/transpiler/` and grouped its build, source, package, diagnostics and UI code by responsibility.
- Non-interactive builds no longer track animation-only Cargo progress data.
- Development artifacts and the installer use the `mikasa` binary name. Historical release aliases remain supported.
- Removed checked-in generated Rust output. Rebuild it locally when needed.

### Fixed
- `mikasa format` no longer drops code after comments in `.mui` handlers or produces a different result on each run.
- `mikasa format` keeps non-ASCII characters outside strings in `.mika` files.
- Native: `ensures` is checked when a `void` function reaches its end and on a `return` inside an expression or `match` arm.
- Native: struct `invariant` checks follow parameters, aliases and function results. Compound assignment, `++`, `--` and `&mut` on such fields are refused.
- Native: operands keep their left-to-right order around mutating calls, `Result` arguments and calls that return records or `Vec<str>`. A call in a `while` condition runs on every iteration, and one on the right of `&&` or `||` runs only when needed.
- Native: changes made to an `&mut` record in `defer` or in `return expr` reach the caller.
- Native: a `Result` match arm that ends in `if`/`else` keeps its value, and the storage of a `Result` parameter cannot be indexed.
- Native: methods cannot take or return `Vec<str>`, user functions cannot replace built-in text helpers, and `for` walks the elements a `Vec<str>` had when the loop started. Top-level `Vec<str>` bindings and a `push` at the end of a block work.
- Native: paths with a NUL byte are refused, and `list("C:")` lists the current directory of that drive.
- Native `@json`: documents up to the documented 256 KiB work, `minify` no longer uses quadratic memory, and user functions may be named `kind`, `encode`, `decode` or `lookup`.
- `#[needs(...)]` counts `@du` and `@fd` as filesystem access, also through a glob import.
- `mikasa run --backend vm` runs Postgres, QUIC and other blocking services outside the command line's async runtime.
- `mikasa update` picks the `mikasa` asset for the current platform.
- The run cache notices a `properties.kson` that changes a crate boundary.
- Direct HTTP/2 closes discarded connections, tries the next address when one does not answer, and uses a connection opened by `connect_ahead`.
- `astra-vm` tests build without the `quic` feature, and `aot_coverage.py` counts examples with a typed `main`.
- `scripts/capture-cli-examples.py` keeps UTF-8 text intact on Windows.
- The `mikasa rust bind` hint on Windows shows a path that can be pasted.
- A floating-point literal after non-ASCII text on the same line, as in `f("você") >= 0.5`, stays one number.
- A statement line that opens with `(` or `[` is a new statement instead of a call or an index on the line before.
- VM: `return`, `break` and `continue` inside a `match` arm or another expression block reach the enclosing function or loop, and a trailing `if`/`else` gives that block its value.
- Named tests see the module bindings of their program.
- An imported module's `static mut` keeps the values that module assigns to it.
- Native: text that a function makes from a vector it was lent, or opens from a `Result` on the way to the text it returns, no longer fills the text arena of a long loop.
- Native: a function can return a vector literal made of variables.
- MocidaUI text interpolation keeps live signal updates, and toolbar tests no longer depend on a sibling checkout.


### Added
- Managed Buffer and Document classes; ergonomic wrappers for file/network/data/math/compression APIs, native WS/WSS and local TCP pub/sub, advanced host system information and shared data format services.
- Declarative macro expansion with typed parameters, variadic repetition, explicit hygiene and bounded diagnostics; checked scalar record reflection and receiver-aware method lowering.
- Built-in import and export suggestions, completion and signature help; bilingual library catalogue and syntax-colored examples.
- **Shared native services**: checked runtime APIs for TCP/UDP, binary I/O, MQTT 3.1.1, QUIC, TLS, HTTP(S), SHA/HMAC, codecs, compression and system clocks. Same service implementation for VM/JIT and brokered PE/ELF AOT. See [native services](docs/en/native-services.md).
- **Astra native standard library**: seven portable modules (`cmp`,
  `num`, `bits`, `collections`, `iter`, `convert`, `slice`), verified
  standalone Windows x86-64 PE and Linux x86-64 ELF. Native `dbg` emits
  stderr and preserves its value.
- **Native concurrency**: real OS threads and the hardware SeqCst atomic
  bank, now with up to 64 live workers and on-demand Linux/Windows stacks,
  scoped noncopyable Mutex/RwLock guards, condition waits, and typed immutable
  Arc ownership of int, bool, string, Vec<int>, and Vec<bool>. See [concurrency](docs/en/concurrency.md) for the supported
  lanes and the limits on generic Rust types or arbitrary transfers.
- **Native time**: 26 named functions, concrete Duration, Instant and
  SystemTime records, wall and monotonic clocks, checked sleeps and UTC
  formatting. See [native time](docs/en/native-time.md).
- **Native generic collections**: int/bool HashMap, HashSet, circular
  VecDeque and snapshot iterators with checked ownership and exact tuple
  vector borrow signatures. See [native collections](docs/en/native-collections.md).
- **Native floating point**: distinct f32/f64 scalar operations, casts,
  IEEE comparisons, casts, exact output and bounded transcendental math
  (sin, cos, atan, log2, ln, log10, exp2 and exp) without a host math runtime.
- **Native OS I/O**: checked byte-bank fills, Windows stdin/stdout, bounded
  environment lookup, explicit executable process launch, and numeric IPv4
  TCP/UDP client operations with nonblocking I/O and bounded waits. See
  [native streams](docs/en/astra-native-streams.md); no DNS/TLS/listener or
  arbitrary process argument API.
- **Native derives**: Default, Debug, Clone, Copy, PartialEq, Eq, PartialOrd,
  Ord and Hash for concrete scalar records and compatible nested records.
  See [derives](docs/en/derives.md).

- **`mikasa update`** — downloads the newest `nightly*` release of
  `liy77/mikasa` whose asset matches this OS (`apple`/`darwin`,
  `windows`, `linux`) and replaces the running `mikasa` binary.
- **`mikasa format`** — a pretty-printer for MUI (`.mui` / `.crm`) files. Tokenizes
  the source (keeping comments + strings verbatim), builds a shallow node tree and
  re-emits it with a **fit-or-break** rule: an element call `Name(prop: v, …)` that
  fits in 100 cols stays on one line, otherwise every argument breaks onto its own
  line; `{ … }` child/view bodies always break into indented statements; short
  inline handlers (`onClick: { x += 1 }`) stay inline, long ones (e.g. a big
  `onKeyInput`) break with the closure param kept on the brace line. Comments and
  string literals are reproduced byte-for-byte and the output is idempotent. Works
  on a file or a directory (recurses, skipping `dist`/`target`/`.git`); `--check`
  reports files that would change (exit 1) without writing, `--stdout` prints the
  result. Implementation: `src/transpiler/ui/format.rs`.
- **`mikasa build <file>`** — a friendly alias for `mikasa -c -i <file>`. Accepts
  the same flags (`--release`, `--clean`, `--bundle`, `--output`, `--target`,
  `--verbose`), so `mikasa build app.mui --release --clean` behaves exactly like
  `mikasa -c -i app.mui -r --clean`. The original `-c -i` form is unchanged.
- **Mikasa: optional return-type sugar** — `func Type? name(...)` lowers to
  `-> Option<Type>` (the tokenizer folds the trailing `?` into the return-type
  token, so `convert_type` resolves it).
- **MUI: computed dimension props** — `width` / `height` now resolve
  `Window.width` / `Window.height` (and `Screen.*`), arithmetic on them
  (`Window.height - 40`), and another widget's declared size by id
  (`width: left_panel.width`). Shared evaluator in `mui-syntax::style`
  (`DimEnv` / `eval_dim` / `collect_id_dims`); the dev runtime fills the metrics
  from the live window, the codegen from the `app { }` block. `Stack` now
  honours an explicit `width`/`height` instead of a fixed default.
- **MUI: common `x:` / `y:` props on every widget** — each given axis overrides
  the auto-flow layout cursor while a missing axis keeps flowing (`x: 100` pins
  the column, the widget still stacks vertically). Wired through both the
  codegen (`position_args`) and the runtime (`place`). New example:
  `examples/mui/positioned/`.
- **MUI `Popup` component** (runtime + codegen + LSP) — a non-modal floating
  card: a positioned container (`x:` / `y:`) drawn above its siblings via a high
  z-index (default 1000, override with `zIndex:`), with `visible: false` to
  hide. Built from the `Rectangle` container path; `zIndex:` is now honoured on
  any widget. New example: `examples/mui/popup/`.
- **MUI `Dialog` and `Audio` components** (runtime + codegen + LSP):
  `Dialog(cardWidth:, cardHeight:, radius:, cardColor:/background:,
  backdropColor:, dismissOnBackdrop:, visible:) { … }` is a backdrop + centered
  card overlay (mocida's `UIDialog`); `Audio("clip.wav", volume:, autoplay:)` is
  a non-visual one-shot WAV (mocida's `UISound`), kept alive for the document's
  lifetime. New example: `examples/mui/dialog/`.

### Changed
- **Mikasa: a bare `self` receiver now borrows (`&self`)** on `impl` methods,
  matching the `class` path and the convention across real Mikasa code
  (read-only accessors). Methods no longer consume the receiver by default, so a
  value can be inspected by many methods without being moved.

### Fixed
- **Mikasa: `for x in <identifier> { … }` got `,` separators instead of `;`.**
  The struct-literal brace detector mistook the loop body `{` (which follows an
  identifier) for a struct literal, so multi-statement loop bodies transpiled to
  invalid Rust. `for` now arms `expect_block_brace` like the other control-flow
  keywords. (`for i in 0..5` was unaffected — that `{` follows a number.)
- **MUI host build bound against a stale staged mocida SDK.** `apply_mocida_env`
  preferred `mocida/release/stage` even when its headers were older than the C
  source headers, so bindgen generated an incomplete `sys` and the `mocida`
  wrapper failed with ~40 "cannot find function in sys" errors. It now uses the
  staged SDK only when it's at least as fresh as `mocida/src/headers`, otherwise
  binds against the source headers + the source `build/` lib.
- **Mikasa: generic return / parameter types on `impl` methods** —
  `func Option<T> find(self, xs: Vec<T>)` no longer silently drops the method.
  `process_impl_methods` now gobbles the `<…>` after the return-type base (so it
  finds the real method name) and on param types (so `Vec<T>` isn't split at the
  inner comma). New example: `examples/mikasa/methods.crs`.
- **Mikasa: `impl` method bodies now lower through the real statement machinery**
  (a sub-parser) instead of a naive token-join. Multi-statement bodies get `let`
  injection and `;` terminators, instead of collapsing onto one invalid line
  (`len = self.length() if len == 0.0 {…}`).
- **Mikasa: struct-literal fields are no longer mistaken for typed declarations**
  — `Vec2 { x: self.x }` stayed correct but `x: self.x` (identifier value) became
  `let x: self; .x`. `parse_type_declaration` now skips when the value continues
  as an expression or sits between struct fields.
- **Mikasa: multi-line struct literals and operator-continued lines** no longer
  get a spurious `;`. The tokenizer tracks struct-literal braces (separating
  fields with `,`) and suppresses the statement `;` after a line that ends in a
  binary/infix operator (`a &&` / `x +` / `obj.`). Regression tests:
  `crates/mikasa-parser/tests/impl_methods.rs`.

## [v0.26.6] - 2026-06-03

First tagged release. Mikasa is a high-level language that transpiles to Rust,
shipped as the `cforge` compiler, with a declarative UI front-end (**MUI**) on
top of the mocida toolkit.

### Added
- **Shared native services**: checked runtime APIs for TCP/UDP, binary I/O, MQTT 3.1.1, QUIC, TLS, HTTP(S), SHA/HMAC, codecs, compression and system clocks. Same service implementation for VM/JIT and brokered PE/ELF AOT. See [native services](docs/en/native-services.md).
- **Mikasa language front-end** — tokenizer, parser and LSP. Variables
  (`mut x = 1`), `func` declarations, classes/structs/impl, imports, loops,
  `match` (guards / `_` / `|`), `if let`/`while let`, vec literals, closures,
  the try operator, optional chaining (`obj?.field`), string interpolation
  (`"$name"` / `"${expr}"`), ternary (`cond ? a : b`), generic return types,
  and `unsafe` blocks/functions.
- **`cforge` compiler** with `run` (transpile + build + run) and `-c`/`--compile`
  (emit Rust), plus the bundled `cstd` standard library.
- **MUI front-end** (`crates/mui-syntax`, `mui-codegen`, `mui-lsp`):
  - `mikasa run x.mui` / `.crm` renders a declarative UI live via the `mui-dev`
    host (no transpile).
  - `mikasa -c [-r] x.mui` lowers the component AST to a self-contained Rust
    crate (`mui-codegen`), optionally building a native binary; `-b` embeds the
    `app.bundle` assets for a single-file executable.
- **MUI components**: reactive `counter`, `onKeyInput` keyboard handling,
  styling + anchors, reusable components with params + cross-file `import`,
  `app.bundle` assets, and **`Video` / `WebView`** elements (runtime + codegen),
  with cross-platform `Video` corner `radius`.
- **VS Code extension** for Mikasa + MUI.
- **MUI-based GUI installer** (declarative `.mui`, no Tauri/webview shell) with a
  scope-detecting install flow.
- **Examples** under `examples/mikasa/` (language features) and `examples/mui/`
  (hello, counter, keyboard, styled, app, card, dashboard, bundle-demo, crm,
  video, webview).
- Cross-platform Python tooling (`scripts/`), CalVer + git-hash versioning, and
  a CI matrix (fmt / clippy / check / test / build) on Linux, Windows, macOS.

### Notes
- MUI handlers and live reactivity in the **codegen** path are still emitted as
  placeholders for now (the dev/runtime path has them); `loop:` is a reserved
  word, so use `repeat:` for video looping.
