# Building a smaller Mikasa SDK

[Português](../pt-br/compact-sdk.md) · [Installation](INSTALL.md)

If you distribute the `mikasa` and `astra` **host tools**, build the optional
`compact-sdk` profile from a checkout with the pinned submodule initialized:

```sh
git submodule update --init
cargo build --locked --profile compact-sdk -p mikasa --bin mikasa -p astra-vm --bin astra
```

The binaries are in `target/compact-sdk/` (or the corresponding directory
under `CARGO_TARGET_DIR`). This inherits release optimization and strips symbols. Features, panic behavior, borrow
checking and runtime checks are unchanged. The profile keeps the features
enabled by default. Use ordinary `--release` when you need the usual
symbols for debugging. The profile does not enable ThinLTO.

This is a Rust/Cargo build of the **compiler**, not self-hosting. Applications
emitted with `astra native` do **not** bundle these compilers; use the byte
size of the emitted file, not either SDK binary, to assess an application's
size budget.

## Reproduce the CLI smoke test (Linux x86-64)

```sh
printf '%s\n' 'func int answer() { return 42 }' 'println!("{}", answer())' > answer.mika
target/compact-sdk/mikasa inspect answer.mika --function answer --format json
target/compact-sdk/astra run answer.mika
target/compact-sdk/astra native answer.mika -o answer
./answer
wc -c < answer
```

The inspector should report `func int answer()`; both executions should print
`42`. File sizes and timings depend on platform, code and build flags.

## Measured on 2026-12-30

Linux x86-64 (WSL2), rustc 1.100.1, locked dependencies, revision `32140224` with the optional features below. Bytes on disk. The [receipt](../benchmarks/native-sdk-size-2026-12-30.json) has the command, bytes and SHA-256 of every executable.

### Before the change

| Host binary | Published v0.26.12 | Release at `32140224` | Release + strip at `32140224` |
|---|---:|---:|---:|
| mikasa | 67,146,840 | 85,835,112 | 66,907,216 |
| astra | 59,014,136 | 76,463,432 | 58,760,368 |
| mikasa-tools | not published | 7,602,264 | 5,461,080 |

The published Linux assets come from revision `dc021be5`, built and stripped on GitHub runners.

### Release profiles

| Profile | mikasa | astra | mikasa-tools |
|---|---:|---:|---:|
| release | 85,837,752 | 76,466,008 | 7,602,264 |
| strip | 66,911,536 | 58,764,336 | 5,461,080 |
| strip + `codegen-units=1` | 58,523,408 (-12.5%) | 51,881,904 (-11.7%) | 4,679,568 (-14.3%) |
| strip + ThinLTO | 67,565,048 (+1.0%) | 59,439,256 (+1.1%) | 5,478,056 (+0.3%) |
| strip + full LTO | 56,760,184 (-15.2%) | 50,275,384 (-14.4%) | 4,818,064 (-11.8%) |
| strip + `panic=abort` | 58,842,368 (-12.1%) | 51,930,456 (-11.6%) | 4,679,144 (-14.3%) |
| strip + `codegen-units=1` + full LTO | not measured | not measured | 4,563,592 (-16.4%) |
| previous row + `panic=abort` | not measured | not measured | 4,130,832 (-24.4%) |

Percentages compare with stripping alone. ThinLTO again produced larger executables. Full LTO saved about three more points than one codegen unit on `mikasa` and `astra`, and less on `mikasa-tools`. Build times were observed under concurrent builds and are in the receipt only as observations. `panic=abort` was not adopted: the hosted workers and `@tasks` use `catch_unwind` to contain a panic, and aborting would end the whole process.

The optional `compact-sdk-cgu1` profile adds `codegen-units=1` to `compact-sdk`. It builds more slowly and changes no checks. `compact-sdk` and the default release profile stay as they were, so everyday builds keep their speed. The release workflow builds `mikasa-tools` with one codegen unit.

```sh
cargo build --locked --profile compact-sdk-cgu1 -p astra-vm --bin astra
```

## Optional services

The default build of `mikasa` and `astra` includes every service. To leave some out, turn off the defaults and name the ones you need:

```sh
cargo build --locked --release -p astra-vm --bin astra --no-default-features --features db,image
cargo build --locked --release -p mikasa --bin mikasa --no-default-features --features services
```

| Feature | Contents | Crates |
|---|---|---|
| `jit` | JIT | wasmtime |
| `gpu` | `@gpu` | wgpu |
| `image` | `@image` and SVG | image, jpeg-encoder, resvg |
| `pdf` | `@pdf`, with the codecs for embedded pictures | lopdf, image |
| `db` | `@db` (SQLite and PostgreSQL) | rusqlite, postgres |
| `quic` | `@quic` and HTTP/3 | quinn, h3 |
| `services` | `gpu`, `image`, `pdf`, `db` and `quic` | |

Calling a service that was left out stops the program with an error that names the feature, in the VM and in hosted AOT. HTTP/3 is refused and never falls back to TCP. To leave out only the JIT, use `--no-default-features --features services`.

| Features (stripped) | astra | mikasa |
|---|---:|---:|
| default | 58,764,336 | 66,911,536 |
| `services` | 47,233,792 (-19.6%) | 55,420,288 (-17.2%) |
| none | 32,938,360 (-43.9%) | 41,101,248 (-38.6%) |
| only `jit` | 44,452,256 (-24.4%) | not measured |
| only `gpu` | 37,692,520 (-35.9%) | not measured |
| only `image` | 36,744,296 (-37.5%) | not measured |
| only `pdf` | 35,694,992 (-39.3%) | not measured |
| only `db` | 35,739,872 (-39.2%) | not measured |
| only `quic` | 34,759,256 (-40.8%) | not measured |
| none + `codegen-units=1` | 29,010,096 (-50.6%) | 35,807,480 (-46.5%) |

Every build passed the smoke test, and every `astra` emitted the same 668-byte native program. To repeat the measurement:

```sh
python3 scripts/benchmarks/sdk_size.py --work /tmp/sdk-size --output sdk-size.json
python3 scripts/benchmarks/sdk_size.py --work /tmp/sdk-size --output one.json --variant astra:strip:only-db
```

## Historical example

Linux x86-64, rustc 1.100.1, locked dependencies, default features (no JIT),
SDK source corresponding to revision `5aa9e3b`. Sizes are bytes on disk;
the compared release binary came from the same compiler sources at `aced936`.

| Host binary | Release | Release + ThinLTO + strip (experiment) | compact-sdk | Reduction vs release |
|---|---:|---:|---:|---:|
| mikasa | 24,571,856 | 19,511,664 | 19,310,448 | 21.4% |
| astra | 20,681,176 | 16,152,984 | 16,000,200 | 22.6% |

Neither host tool is below 1 MB. ThinLTO was not selected because both host
binaries were larger than with stripping alone. All three profiles passed the
smoke test and emitted the same 624-byte native program. For release vs
compact-sdk, 31 alternating warm CLI runs compiling and writing that one file
(5 warm-up runs per profile excluded) had median times of 2.00 and 1.97 ms,
respectively. This does not establish a general speedup.
