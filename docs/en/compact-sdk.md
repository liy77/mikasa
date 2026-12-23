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
checking and runtime checks are unchanged. Optional features such as JIT are
not turned on automatically. Use ordinary `--release` when you need the usual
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

### Measured example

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
