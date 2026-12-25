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

`@cargo/` selects the installer; it is not required for ordinary Rust file imports. Path-based imports are described in the [Cargo bridge guide](astra-cargo-bridge.md). The named binding below is an explicit native adapter profile.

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

## Call a Rust library from native AOT

Fetching **does not** change the Rust ABI or invent exported functions. For service-backed native AOT, compile a small trusted Rust `cdylib` declaring `extern "C"` functions and describe their ABI in `exports.json`. Astra emits direct PE or ELF machine code for your Mikasa application; only the adapter needs Cargo. Homogeneous scalar i32, i64, f32 and f64 signatures with 0–3 arguments are supported. Arbitrary Rust types, references, structs and generics require an explicit adapter; freestanding AOT cannot load these libraries.

The [complete libm 0.2.16 example](../../examples/native/cargo-libm/) includes the adapter, JSON contract and `Cargo.lock`. In the example directory, after reviewing the files and fetching the dependency, use:

```sh
mikasa init
mikasa install @cargo/libm@0.2.16
mikasa cargo bind @cargo/libm --manifest adapter/Cargo.toml --exports exports.json --trust
mikasa run --backend native --services main.mika
```

```mikasa
import { sqrt_libm, pow_libm } from @cargo/libm
func main() {
    println(sqrt_libm(1764.0)==42.0)
    println(pow_libm(2.0,6.0)==64.0)
}
```

`--trust` authorizes compilation of the adapter and its dependencies; it is not a sandbox. Import only resolves the module installed for the matching OS and architecture; it does not invoke Cargo. The build cache and compiled libraries are shared in `CARGO_HOME/mikasa-native-adapters`; the project keeps a tiny import module. The adapter library's filename contains its SHA-256 digest, checked before first load. Native code still has the host process's privileges.

The real `libm` example emitted an x86-64 ELF guest of **7.25 KiB** (7,422 bytes) and a shared Rust adapter of **407.10 KiB** (416,872 bytes). The Astra broker is also required; these are not total SDK sizes. Windows needs its own native adapter and was not executed in this test.

Use `mikasa cargo unbind @cargo/libm` to remove or update the binding: it removes only the generated wrapper for the current target, never the shared library or cache. Then run `bind` again for a reviewed replacement.

## Storage and reproducibility

Keep package locks with the project. Source archives and registry crate contents belong in a shared cache, not duplicated in every application. A cached installation need not download unchanged objects again. The first download still depends on network speed and dependency size; binary adapter compilation is a separate operation.

A native build must not silently download a missing package, rebuild an adapter or fall back to generated Rust. Missing or unsupported dependencies should produce a diagnostic.
