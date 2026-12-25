# Four-compiler checked native benchmark

Run on Linux x86-64 with a C23 compiler (`<stdckdint.h>`), Rust, Mikasa's native
compiler and the official Blood compiler. The existing `runner.rs` and its
three-compiler invocation remain unchanged.

```sh
# Pin all four tools to the same CPU for a comparable sequential receipt.
taskset -c 2 python3 scripts/benchmarks/native/runner_four.py \
    --mikasa /path/to/mikasa --rustc rustc --cc gcc \
    --blood /path/to/blood --out native-four.json
```

The six Blood fixtures implement the same signed i64 recurrences and vector
permutation as their Mikasa/Rust/C counterparts. The 512-function compile
fixture is generated for all four languages; all output checks are required,
but the scale fixture's runtime is deliberately omitted because an optimizer
can fold the whole computation. Five overflow/remainder probes check signed
integer failure behavior before measuring. C uses C23 checked arithmetic,
Rust enables overflow checks with aborting panics, and Blood's default checked
arithmetic remains enabled.

Each tool receives a unique executable output path for every compile; four
balanced warmup rounds are followed by twelve measured rounds. Blood uses
its normal warm project store but `BLOOD_OBJ_CACHE=0` disables compiled-object
reuse. Its command is `blood build --release --opt 3 --lto off`: no daemon,
profile-guided optimization or LTO is used for these comparisons. Measurements
include compiler process startup, output capture and program startup, and the
receipt records exact commands, compiler binaries' SHA-256 hashes, platform,
CPU affinity, source hashes, checksums, raw nanoseconds, medians and p90.

The receipt also records byte sizes and SHA-256 hashes of measured executables
before running them. These are produced by the commands above without a separate
strip or compression step. Sizes apply to these fixtures and settings, and do
not include external runtime dependencies or guarantee ordering for all programs.

The tested official Blood release is [v0.0.22](https://github.com/anomalyco/blood/releases/tag/v0.0.22)
(`blood-0.0.22-linux-x86_64.tar.gz`, published SHA-256
`f2189452575967f00d754e8a9c67dc6a915f9d8e8110b65514dcf52547e20b7b`).
The binary can be supplied separately; the runner never downloads tools.
