# Standard library coverage in Native AOT

[Português (Brasil)](../pt-br/aot-stdlib-coverage.md)

Mikasa Native is the primary execution route for Mikasa. Its own checked
standard library makes common systems, data and application operations available
without generating Rust. This table identifies the available AOT profile for each
module; it is not a claim that arbitrary Rust traits, generics, pointers or ABIs
are supported.

- **Standalone AOT:** the generated PE/ELF program performs the operation
  without a running Astra interpreter or broker.
- **Hosted AOT:** actual PE/ELF code calls bounded host services. The broker or
  an explicit external renderer/device may be required; no silent VM fallback.
- **Language / pending:** use existing language constructs or the linked
  route; importing an unsupported name is not emulated.

| Module names | AOT availability and actual scope |
| --- | --- |
| @path | Hosted [lexical paths and PathBuf](native-path.md): independent owned handles, mutation, copying and components. Not Rust OsStr or borrowed Path. |
| @time | [Direct-native clocks, Duration, Instant and SystemTime](native-time.md). |
| @collections, @iter, @slice | [Native scalar collections and iterators](native-collections.md); typed lanes and bounded source helpers, not arbitrary closure iterators. |
| @fs, @io, @env | [Filesystem/I/O](native-fs-classes.md) and [native I/O](native_services_io.md); @env aliases the checked host environment API. Standalone byte-bank I/O uses its documented [specific API](astra-native-streams.md). |
| @thread, @mpsc, @sync, @atomic | [Direct x64 named threads, channels, synchronization and atomics](concurrency.md); arbitrary Rust types and Ordering enum remain Rust-backed. |
| @process | [Hosted process and command API](native-process.md) with explicit process operations. |
| @net | [Native networking](native_services_net.md); host services and separate standalone socket subset. |
| @system, @os, @arch | Hosted [System](native_services_system.md), [platform classes](system-platform-classes.md) and [CPU](native-cpu.md). Thirty target-gated ABI queries are real host calls, not arbitrary platform syscalls. |
| @mem, @ptr, @alloc | [Standalone, checked memory layout and logical byte vectors](native-memory.md); not raw machine addresses or global allocators. |
| @rc, @cell, @borrow | [Hosted managed i64 ownership and checked borrow leases](native-shared-int.md); no arbitrary generic Rc or Rust lifetime equivalence. |
| @cmp, @num, @convert | [Portable checked scalar operations](stdlib-numeric.md). |
| @hash, @str, @string, @char, @ascii | [Portable text and checksums](portable-text.md): byte/Unicode scalar validation, parsing, noncryptographic checksums. |
| @array, @vec, @option, @result, @default, @ops | [Portable value and container helpers](portable-std.md); supported scalar and vector lanes, not unrestricted Rust generic types. |
| @task, @future | [Hosted Task/Promise operations](native_services_tasks.md); not arbitrary Rust Future, executors, or Pin. |
| @fmt, @primitive, @error, @panic | [Portable scalar formatting to UTF-8 bytes, bounds/classification, explicit error codes and checked fatal termination](portable-std.md). No generic formatting/error traits or Rust panic unwinding. |

Use the exact AOT examples linked above, and choose the target/profile explicitly.
Do not substitute a Cargo build for a standalone or hosted AOT test.

## Classic text, file and utility libraries

These named imports compile into the standalone executable on Linux and Windows x86-64. The compiler links only the functions a program uses. They keep the `#[needs(...)]` and `Pure` effect checks, and a native source lock refuses them.

| Module | Standalone functions and limits |
| --- | --- |
| @std | `trim`, `split`, `split_words`, `join`, `to_int`. |
| @url | `encode`, `encode_component`, `decode`, `query2`, `join`, following `std/url.mika`. The VM follows the same rules. |
| @crypto | `base64_encode`, `base64_decode`, `hex_encode`, `hex_decode` when an import names only these. Invalid input returns empty text. Hashes and HMAC still need the host services. |
| @fs | `read`, `read_lines`, `write`, `append`, `exists`, `is_file`, `is_dir`, `mkdir`, `remove_file`, `remove_dir`, `copy`, `rename`, `size`, `list`. `read` accepts UTF-8 files up to 16 MiB and stops the program for larger files or links. A listing holds up to 4,096 entries. |
| @json | `get`, `get_int`, `get_bool`, `has`, `len`, `minify`, `json_compact`, `json_raw` for documents up to 256 KiB. Compact output sorts keys and keeps the spelling of numbers. |
| @grep, @awk, @jq, @fd, @du | The functions of the [utility modules](astra-utilities.md), with the JSON and listing limits above. |

`Vec<str>` supports literals, indexing, `for`, `push`, `pop().unwrap()`, `clear`, `truncate`, `len`, `is_empty`, `join`, `sorted`, `reversed`, `take`, `skip`, equality and printing. Text supports `trim`, `trim_start`, `trim_end`, `to_lowercase`, `to_uppercase`, `contains`, `starts_with`, `ends_with`, `find`, `replace`, `slice`, `char_at`, `split`, `lines` and `chars`, and `int` and `bool` support `to_string()`. `for` walks the elements present when the loop starts. Methods cannot take or return `Vec<str>`; use a function. Other uses of `Vec<str>` are refused at compile time. A path that contains a NUL byte is treated as invalid. Text created at run time shares a 16 MiB budget per process. Invalid JSON, invalid selectors and unreadable `@fd` or `@du` entries print the reason and stop the program.

See also [generic classes](mikasa-generics.md#generic-classes), [Result parameters](astra-result.md#parameters-tests-and-values) and [command-line arguments on Windows](astra-native-streams.md).

## Coverage of the examples

[aot_coverage.py](../../scripts/benchmarks/aot_coverage.py) runs `mikasa build` on every `examples/**/*.mika` that declares `func main`, without running it, and groups the refusals.

```sh
python3 scripts/benchmarks/aot_coverage.py --mikasa target/release/mikasa --output coverage.json
```

On Windows x86-64, revision `4fad3236` built 238 of 269 examples and refused 31. With the support described above, 252 build and 17 are refused ([before](../benchmarks/native-aot-coverage-before-2026-12-30.json), [after](../benchmarks/native-aot-coverage-2026-12-30.json)). That count left out six examples whose `main` declares a return type. Counting them, 256 of 275 build and 19 are refused ([receipt](../benchmarks/native-aot-coverage-typed-main-2026-12-30.json)). A successful build includes programs that need host services at run time. The [tests](../../crates/astra-vm/tests/native_aot_coverage.rs) run the newly supported examples.

## Intentional refusals

These examples stay refused by ordinary `mikasa build`. Use the route named for each one.

| Examples | Reason | Route |
| --- | --- | --- |
| `cli-reference/guarded.mika`, `mikasa/guarded-http.mika`, `mikasa/stdlib-http-guarded.mika` | `@http_guarded` needs an origin granted at launch. | `mikasa aot-guarded --allow-http-origin ORIGIN FILE` or [another guarded launcher](astra-guarded-http.md). |
| `mikasa/ml-kem-768.mika`, `ml-kem-768-jit.mika`, `ml-kem-768-hosted-aot.mika` | `@pqc` keys stay in a host. | `--backend vm` or `--backend rust`; `astra jit-pqc` and `astra native-hosted-pqc` with `--allow-ml-kem768` for the closed examples. |
| `native/rust-imports/*.mika`, `cli-reference/rust-main.mika`, `mikasa/rust-interop*/` | Building never compiles Rust without consent. | `mikasa rust bind PATH --trust`, as described in [native packages](native-packages.md). |
| `native/cargo-libm/main.mika` | The `@cargo` adapter must be installed first. | `mikasa cargo bind @cargo/libm ... --trust`. |
| `mikasa/atomic-sync.mika` | Rust concurrency types such as `AtomicInt` and `Ordering`. | `--backend rust`, or the [named native functions](concurrency.md). |
| `mikasa/async.mika`, `mikasa/async_tokio_concurrent.mika`, `mikasa/async_tokio_tasks.mika` | Tokio-style `async`, `spawn` blocks and `join!` outside the portable subset. | `--backend rust`, or the [portable `@async` subset](native_services_tasks.md) as in `native/task_await_syntax.mika`. |
| `native/managed.mika` | Demonstrates shared references and dynamic values of the managed backend. | `mikasa run --backend managed FILE`. |
