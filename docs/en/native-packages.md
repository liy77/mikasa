# Native AOT packages

[Português (Brasil)](../pt-br/native-packages.md)

Mikasa's native compiler is the primary execution path. Packages written in Mikasa are compiled as source by Astra; compatible Rust packages can be connected through an explicitly built native adapter without translating the application into Rust.

## Two package sources

| Source | What is downloaded | Native AOT usage |
| --- | --- | --- |
| GitHub (Mikasa) | An immutable source revision | Import public Mikasa functions; the native compiler checks the supported language subset. |
| Cargo registry (Rust) | A locked crate dependency graph | Use a trusted native ABI adapter; the application remains Mikasa machine code. |

Fetching and executing a package are different operations. A download must not run the package's build scripts or application code. Building a trusted Rust adapter can run Cargo build scripts and procedural macros; review the dependency and adapter before building it. Native services and dynamic library calls are not OS sandboxes.

## Installing native Mikasa source packages from GitHub

A source package is a GitHub repository containing a public `lib.mika` (or another
entry file). A real example from the Mikasa repository, pinned to a known commit (replace the URL and entry for your own library):

```sh
mikasa package add math https://github.com/liy77/mikasa --rev a5aaa87a0855a853ccf91ec43e2693042dce4893 --entry examples/mikasa/multifile/math.mika
mikasa package list
```

By default the first add resolves HEAD once to its full 40-character Git commit
SHA. Use `--rev FULL_COMMIT_SHA` to choose an exact immutable revision. Repeating
add for the same alias keeps its existing pin; remove and add intentionally to
switch versions. Commit `mikasa-packages.lock` along with your project. In another
checkout, restore the exact sources with `mikasa package install`.

This package exposes `dobro(n: int)` for an ordinary native program:

```mika
import { dobro } from "pkg:math"

func main() {
    println(dobro(21))
}
```

```sh
mikasa run main.mika
mikasa build main.mika
```

Installation requires Git on PATH and HTTPS access to the named public GitHub
repository; compilation never fetches implicitly. The shared cache is
`~/.mikasa/cache/source-packages` (override with absolute
`MIKASA_PACKAGE_CACHE`), with one source snapshot per repository and revision,
not a cloned checkout in every project. A lock records the repository,
revision, entry and SHA-256 digest of the extracted source tree. Cache changes
or missing snapshots fail compilation. `mikasa package remove math` changes
only your project's lock and leaves the shared snapshot for other projects.

Downloads use a temporary bare fetch without checkout, hooks, credential
prompts, submodules, inherited Git configuration or third-party build scripts.
Git first requests commit/tree metadata, then batches the .mika blobs. Only regular portable UTF-8 sources are retained (2 MiB per file, 16 MiB total, up to 2048 files). Servers that do not honor the partial fetch filter are refused. A local Git protocol test verified no asset blob download. The example above also fetched from real GitHub and executed as native ELF: it returned 42 (674-byte standalone ELF). A second project reused the same revision without network, preserving the identical cache of 408 sources and 979.4 KiB (1,002,896 logical bytes). This does not authenticate an author or make its code trustworthy.
Review the pinned source before compiling or running: native/VM execution is
not a sandbox. Internal imports must stay within the snapshot or use built-in
libraries. Package-to-package dependencies, external Rust/Cargo/Wasm imports,
owned artifacts, native source locks and generated Rust are not supported by
this source package profile yet. Native coverage remains operation-specific.



## Fetch Cargo libraries

`@cargo/` selects the installer. The application imports its Rust file or local crate by the original path, without any `@cargo/` prefix in source.

The `@cargo/` installer fetches a crate and its verified dependency graph into Cargo's global cache. It neither compiles the crate nor duplicates its source in the project.

```sh
mikasa init
mikasa install @cargo/libm@0.2.16
mikasa cargo fetch --offline
```

A complete version pins a release; omitting it resolves a version and records the lock. Quote a version requirement containing shell-special characters such as `^`. Restore from the lock; `--offline` uses only the existing cache and fails if a dependency is missing. Cargo must be installed for this workflow, but not to compile pure Mikasa programs with Astra. Commit `.mikasa/cargo/Cargo.toml` and `.mikasa/cargo/Cargo.lock` alongside `properties.kson` and `properties.lock`. The Cargo lock pins transitive dependencies. These are small metadata, not a build directory per crate. The shared cache lives in `CARGO_HOME` (usually `~/.cargo`); failed resolution does not replace existing locks.

### Measured cache reuse

On Linux x86-64, a real crates.io fetch of `itoa@1.0.17` took 8.34 s cold (including network and index update), 74.73 ms for an offline restore in the same project, and 68.99 ms in a second project. Archive plus extracted source stayed at **65.1 KiB**, with one copy of each. These are measurements for this crate and machine, not universal network or package performance.

Use `mikasa cargo remove @cargo/libm` (or `mikasa remove @cargo/libm`) to remove the project's dependency without clearing the global cache. This does not uninstall a separately registered native adapter.

## Natural Rust imports in AOT

A standalone `.rs` file or a local crate needs no special prefix in Mikasa source. Write normal public Rust functions, such as `pub fn twice(value: i64) -> i64 { value * 2 }`. Mikasa automatically generates the necessary ABI adapter for supported signatures; it does not transpile the `.mika` application into Rust.

```mikasa
import { twice } from "./helper.rs"
import { square_root } from "./math-crate"
func main() {
    println(twice(21))
    println(square_root(1764.0)==42.0)
}
```

The [complete example](../../examples/native/rust-imports/) includes `helper.rs` and the internal `math-crate`, using real `libm`. After reviewing the code, prepare the adapters once:

```sh
mikasa install @cargo/libm@0.2.16
mikasa rust bind ./helper.rs --trust
mikasa rust bind ./math-crate --trust
mikasa run --backend native --services main.mika
```

Expected output is `42` and `true`. On Linux x86-64 the example passed exactly this workflow: the app ELF is **7.31 KiB** (7,485 bytes); the two adapters are approximately **403.7 KiB** each (413,328 and 413,336 bytes). The Astra broker is also required. The installer uses `@cargo/` for downloads only. `rust bind` prepares the verified native adapter, without ABI JSON or a handwritten wrapper. The application remains Mikasa machine code on hosted AOT; imports do not invoke Cargo. When Rust source or Cargo.lock changes, run `rust bind` again.

`mikasa build --trust FILE` and `mikasa run --trust FILE` prepare, in one step, every missing or stale adapter the program imports. They download locked Cargo dependencies and compile the Rust code with your privileges. `mikasa run --trust` also starts the host services for a program that uses adapters, unless `--no-services` or `services = false` turns them off. For `@cargo/NAME`, `--trust` installs `adapter/Cargo.toml` with `exports.json` from the project root when that adapter depends on `NAME`. Safe `pub extern "C"` functions are recognized too, including those marked `#[no_mangle]` or `#[cfg_attr(..., no_mangle)]`.

Automatic adaptation covers safe public functions with 0–3 homogeneous arguments and return values of `i32`, `i64`, `f32` or `f64`. Local crates and path dependencies must reside in dedicated project subdirectories with an existing Cargo lock. A standalone `.rs` file must be self-contained. Complex Rust types, generics, references and methods are not automatically adapted. Freestanding AOT cannot load dynamic libraries; this integration requires Astra services. Native code and build scripts are trusted, not sandboxed; `--trust` is explicit authorization.

On supported x86-64 hosts, a Mikasa binary built with the optional JIT feature can run the same prepared source via `mikasa run --backend jit main.mika`. The JIT loads the checked C-ABI wrapper through its native service gateway; it does not execute Cargo or compile Rust on import. Before preparation, or after a source/dependency/lock change, resolution fails without executing the application. Direct Rust/Wasm bridge imports remain unsupported by the JIT. The native adapter is trusted host code, not sandboxed by JIT fuel.

### Configure the project once

The same example now includes these declarations in properties.kson:

```kson
$cargo
    libm = "0.2.16"

$rust_adapters
    helper = "./helper.rs"
    math = "./math-crate"

$runtime
    entry = "main.mika"
    backend = "native"
    services = true
```

After reviewing both Rust inputs and their locks, run:

```sh
mikasa prepare --trust
mikasa run
```

The explicit preparation command restores the registry graph using the shared Cargo cache and binds the declared local Rust libraries; add `--offline` when dependencies are already cached. It does not rewrite the declarative requirements. The configured runtime selects hosted native AOT without repeated flags. A plain run, check or build never automatically prepares adapters. If a local Rust source changes, run prepare again explicitly. With any declared adapter, prepare without `--trust` refuses before downloading packages or compiling code. Review the project before enabling host services, and override the grant with `mikasa run --no-services` if needed. See [project configuration](project-cli.md) for all settings and precedence.

For adapter builds on Windows/MSVC, Mikasa prefers equivalent ordinary absolute paths instead of verbatim path prefixes and uses compact generated adapter names. This avoids Cargo 1.101 linker failures on typical paths, including spaces. If an especially deep cache still causes LNK1181 or LNK1104, set `CARGO_TARGET_DIR` to a short absolute directory before `mikasa prepare --trust` (or `mikasa rust bind`). This changes only Cargo's build location, not the verified adapter cache or project lock.

### Custom adapters

For manually declared C-ABI interfaces, the optional `mikasa cargo bind @cargo/NAME --manifest adapter/Cargo.toml --exports exports.json --trust` route remains available. See the [advanced libm example](../../examples/native/cargo-libm/), with a 7.25 KiB ELF (7,422 bytes) and 407.10 KiB adapter (416,872 bytes), plus the Astra broker. This route is not required for the supported natural imports above. `mikasa cargo unbind @cargo/NAME` removes only the target wrapper without clearing the cache. Adapters are reused in the global cache and verified by SHA-256 before loading.

## Project namespace imports

Alongside direct paths, `crate::` resolves modules from the project root
(the nearest `properties.kson`; without a manifest, the entry file's directory).

```mikasa
import { total } from crate::math::operations
import { calculate } from crate::native::helper
import { score } from crate::native::score
```

The first may resolve to `math/operations.mika`, the second to `native/helper.rs`, and
the third to a local crate at `native/score/Cargo.toml`. Module directories with
`mod.mika` (or matching .crs and .rs forms) are also recognized. Prepare Rust explicitly
before execution; importing does not invoke Cargo. Keep paths with hyphens quoted,
such as `"./math-crate"`. Namespace segments must be identifiers, imports named, and
the target unambiguous; conflicting candidates or paths outside the project are errors.
`pub(crate)` remains crate-restricted and private functions are not exported.
This is not the full Rust `use` grammar. Frozen owned artifacts still reject this
form; use direct imports where necessary.

In `native/rust-imports`, after `mikasa prepare --trust`, run
`mikasa run namespace.mika` to test `crate::helper` alongside the direct path.

## Storage and reproducibility

Keep package locks with the project. Source archives and registry crate contents belong in a shared cache, not duplicated in every application. A cached installation need not download unchanged objects again. The first download still depends on network speed and dependency size; binary adapter compilation is a separate operation.

A native build must not silently download a missing package, rebuild an adapter or fall back to generated Rust. Missing or unsupported dependencies should produce a diagnostic.
