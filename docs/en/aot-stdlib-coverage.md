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
| @thread, @mpsc, @sync, @atomic | [Direct x64 named threads, channels, synchronization and atomics](concurrency.md), plus the typed `int` subset [below](#async-typed-synchronization-and-closures). |
| @process | [Hosted process and command API](native-process.md) with explicit process operations. |
| @net | [Native networking](native_services_net.md); host services and separate standalone socket subset. |
| @system, @os, @arch | Hosted [System](native_services_system.md), [platform classes](system-platform-classes.md) and [CPU](native-cpu.md). Thirty target-gated ABI queries are real host calls, not arbitrary platform syscalls. |
| @mem, @ptr, @alloc | [Standalone, checked memory layout and logical byte vectors](native-memory.md); not raw machine addresses or global allocators. |
| @rc, @cell, @borrow | [Hosted managed i64 ownership and checked borrow leases](native-shared-int.md); no arbitrary generic Rc or Rust lifetime equivalence. |
| @cmp, @num, @convert | [Portable checked scalar operations](stdlib-numeric.md). |
| @hash, @str, @string, @char, @ascii | [Portable text and checksums](portable-text.md): byte/Unicode scalar validation, parsing, noncryptographic checksums. |
| @array, @vec, @option, @result, @default, @ops | [Portable value and container helpers](portable-std.md); supported scalar and vector lanes, not unrestricted Rust generic types. |
| @task, @future | [Hosted Task/Promise operations](native_services_tasks.md) and [standalone async](#async-typed-synchronization-and-closures); not arbitrary Rust Future, executors, or Pin. |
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

## Async, typed synchronization and closures

When the established paths refuse a program on x86-64, the compiler tries once more with the forms below. Programs accepted before keep their exact output. A native source lock and `#[needs(...)]` do not cover these forms.

| Form | Scope in Native AOT |
| --- | --- |
| `async func`, `await`, `.await` | Top-level functions returning `int`, `bool`, `str` or nothing. Awaiting a call runs it in place. |
| `spawn`, `join!`, `timeout`, `select!`, `sleep`, `yield_now`, `tokio::sync::Barrier` | Each concurrent future runs on its own OS thread, up to 64 at a time, with up to 8 `int`, `bool` or `str` inputs. A future that loses a race or misses its deadline stops at its next await point, and the caller waits for it to stop. `select!` takes the first ready branch in source order. `timeout` reports `Err("deadline has elapsed")`. |
| `async` beside `@async` | `Task::hash` also takes text, `wait_async(ms)` waits like `wait(ms)`, and a spawned block may sleep and then resolve or reject one promise. |
| `AtomicInt`, `AtomicI64`, `AtomicBool`, `Ordering` | `load`, `store`, `swap`, `fetch_add`, `fetch_sub`, `fetch_min`, `fetch_max` and `compare_exchange`. Invalid orderings are refused; every valid one runs as sequentially consistent. |
| `Arc`, `Mutex<int>`, `RwLock<int>`, `OnceLock<int>`, `channel()`, `spawn_with` | Guards are released at the end of their block. A channel holds 64 messages and then blocks the sender. Objects live until the process ends, in about 12,000 shared cells. |
| `.map(\|x\| ...)`, `.filter(\|x\| ...)` | Vectors of `int`, `bool` or `str` with a one-expression closure. |
| `json { "key": value }` | An immutable flat object of `int`, `bool` and `str`, read with literal keys. In a program with such a literal, `shared = c` shares the class instance `c`. |

Other uses are refused at compile time. Native threads cannot be combined with files, streams or host services in the same program.

## Coverage of the examples

[aot_coverage.py](../../scripts/benchmarks/aot_coverage.py) runs `mikasa build` on every `examples/**/*.mika` that declares `func main`, without running it, and groups the refusals.

```sh
python3 scripts/benchmarks/aot_coverage.py --mikasa target/release/mikasa --output coverage.json
python3 scripts/benchmarks/aot_coverage.py --mikasa target/release/mikasa --authorize --output granted.json
```

On Windows x86-64, revision `4fad3236` built 238 of 269 examples and refused 31. With the support described above, 252 build and 17 are refused ([before](../benchmarks/native-aot-coverage-before-2026-12-30.json), [after](../benchmarks/native-aot-coverage-2026-12-30.json)). That count left out six examples whose `main` declares a return type. Counting them, 256 of 275 build and 19 are refused ([receipt](../benchmarks/native-aot-coverage-typed-main-2026-12-30.json)). With async, typed synchronization and closures, 261 of 275 build without a grant, and all 275 build with `--authorize` ([receipt](../benchmarks/native-aot-coverage-granted-2026-12-30.json)). A successful build includes programs that need host services at run time. The [tests](../../crates/astra-vm/tests/native_aot_coverage.rs) run the newly supported examples.

## Programs that need an explicit grant

These examples stay refused by ordinary `mikasa build` and `mikasa run`. Only a flag on the command line grants access; sources and project files cannot. `aot_coverage.py --authorize` retries refused examples with the matching flag, prepares Rust adapters in a temporary copy and records which examples needed a grant.

| Examples | Reason | Grant |
| --- | --- | --- |
| `cli-reference/guarded.mika`, `mikasa/guarded-http.mika`, `mikasa/stdlib-http-guarded.mika` | `@http_guarded` needs an origin granted at launch. | `mikasa run --allow-http-origin ORIGIN FILE`; `mikasa build --guarded-http FILE`. See [guarded HTTP](astra-guarded-http.md). |
| `mikasa/ml-kem-768.mika`, `ml-kem-768-jit.mika`, `ml-kem-768-hosted-aot.mika` | `@pqc` keys stay in a host. | `mikasa run --allow-ml-kem768 FILE` or `mikasa build --allow-ml-kem768 FILE`. See [hosted PQC](astra-hosted-native-pqc.md). |
| `native/rust-imports/*.mika`, `cli-reference/rust-main.mika`, `mikasa/rust-interop*/` | Building never compiles Rust without consent. | `mikasa run --trust FILE` or `mikasa build --trust FILE`, as described in [native packages](native-packages.md). |
| `native/cargo-libm/main.mika` | The `@cargo` adapter must be installed first. | `mikasa run --trust FILE`, which installs `adapter/Cargo.toml` with `exports.json`. |

All four routes produce hosted AOT. The image written by `build` needs its launcher, so use `mikasa run` with the same flag to execute it. The [grant tests](../../tests/native_grants_cli.rs) run these routes.
