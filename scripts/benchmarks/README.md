# Don't trust? Test yourself

The public [Mikasa benchmark dashboard](https://liy77.github.io/mikasa/docs/benchmarks/)
uses the versioned [receipts](../../docs/benchmarks/). Run the actual harnesses,
not the charts. The table below is the entry point for all benchmark families,
including the older experiments. Most native comparisons are Linux x86-64;
check each receipt for the precise OS, CPU, revision, tool versions and flags.
Use an idle machine, an existing build/cache and sufficient scratch space.
Nothing here requires downloading benchmark binaries from the website.

## Reproduce a measurement

| Family | Source and runner | Recorded methodology/results |
| --- | --- | --- |
| HTTP/1.1, HTTP/2 and HTTP/3 on loopback | [Precise, Astra VM, Native AOT, Blood, C and Python](http/README.md) · [Runner](http/runner.py) | [TCP](../../docs/benchmarks/http1-2026-12-27.json) · [TLS](../../docs/benchmarks/http2-2026-12-30.json) · [QUIC](../../docs/benchmarks/http3-2026-12-27.json) |
| HTTP/2 profile and build comparison | [Profiler](http/profiler.py), [comparison runner](http/compare.py) | [Comparison](../../docs/benchmarks/http2-compare-2026-12-30.json), [profile](../../docs/benchmarks/http2-profile-2026-12-30.json), [repeat](../../docs/benchmarks/http2-repeat-2026-12-30.json), [experiments](../../docs/benchmarks/http2-experiments-2026-12-30.json) |
| Four native compilers (Mikasa, Rust, C23, Blood) | [Fixtures and full instructions](native/README-four.md), [runner](native/runner_four.py) | [Current matched timings and executable sizes](../../docs/benchmarks/native-four-sized-3681fc9-2026-12-25.json), [historical timings](../../docs/benchmarks/native-four-2858a6b.json), [historical size pilot](../../docs/benchmarks/native-size-pilot-2026-12-25.json) |
| Three-way native and JIT | [Native runner](native/runner.rs), [native shell harness](../bench_astra_rust_c.sh), [revision runner](../bench_astra_revisions.sh), [JIT harness](../bench_astra_jit.sh), [Rust comparison](../bench_astra_rust.sh) | [Historical native and JIT receipts](../../docs/benchmarks/) |
| CLI JSON, grep and awk | [CLI runner](../bench_native_cli.py), [grep variations](../bench_native_grep_variants.py), [SDK delegation](../bench_frontend_delegation.py) | [CLI receipt](../../docs/benchmarks/cli-tools.json), [SDK primary](../../docs/benchmarks/grep-sdk-6c-primary.json), [SDK repeats](../../docs/benchmarks/grep-sdk-6c-repeat.json), [SDK build](../../docs/benchmarks/grep-scout-build.json) |
| Standalone mikasa-tools | [CLI runner](../bench_native_cli.py) with `--mikasa-tools` and `--grep` | [Receipt](../../docs/benchmarks/cli-tools-standalone-2026-12-30.json), [reference-only /dev/null run](../../docs/benchmarks/cli-tools-standalone-devnull-2026-12-30.json) |
| Threads, synchronization and code generation | [Comparison runner and fixtures](threads/compare.py), [results](../../docs/en/concurrency.md#measured-speedup) | [Linux](../../docs/benchmarks/native-threads-linux-2026-12-30.json), [Linux repeat](../../docs/benchmarks/native-threads-linux-repeat-2026-12-30.json), [Windows](../../docs/benchmarks/native-threads-windows-2026-12-30.json), [Windows repeat](../../docs/benchmarks/native-threads-windows-repeat-2026-12-30.json) |
| AOT coverage of the examples | [Coverage runner](aot_coverage.py), [guide](../../docs/en/aot-stdlib-coverage.md) | [Receipt with explicit grants](../../docs/benchmarks/native-aot-coverage-granted-2026-12-30.json), [receipt including typed `main`](../../docs/benchmarks/native-aot-coverage-typed-main-2026-12-30.json), [earlier receipt](../../docs/benchmarks/native-aot-coverage-2026-12-30.json), [reference-only baseline](../../docs/benchmarks/native-aot-coverage-before-2026-12-30.json) |
| SDK size by profile and feature | [Size runner](sdk_size.py), [guide](../../docs/en/compact-sdk.md) | [Receipt](../../docs/benchmarks/native-sdk-size-2026-12-30.json) |
| Current compact grep (static CRT; Linux x86-64) | [13-variation harness](../bench_native_grep_variants.py), [build and methodology](../../docs/en/native-cli-benchmarks.md#current-compact-grep-frontend-linux-tmpfs) | [First round](../../docs/benchmarks/grep-compact-local-scout-first-2026-12-25.json), [repeat](../../docs/benchmarks/grep-compact-local-scout-repeat-2026-12-25.json), [build and all experiments](../../docs/benchmarks/grep-compact-optimization-round3-provenance-2026-12-25.json) |
| Base64, GNU and Blood | [Mikasa fixture](../../examples/native/base64.mika), [GNU A/B runner](base64_ab.py), [Blood runner](base64_blood.py), [Blood encode](base64_encode.blood), [Blood decode](base64_decode.blood) | [GNU receipt](../../docs/benchmarks/base64-pairs-2026-12-25.json), [Blood receipt](../../docs/benchmarks/base64-blood-first-2026-12-25.json), [repeat](../../docs/benchmarks/base64-blood-repeat-2026-12-25.json) |
| FS bounded read and synced write | [Instructions and four-language fixtures](fs/README.md) | [Read](../../docs/benchmarks/fs-read-native-2026-12-25.json), [write](../../docs/benchmarks/fs-write-synced-2026-12-25.json) |
| Compression | [Native zlib](zlib_native.mjs), [A/B runner](zlib_ab.py), [C reference](zlib_reference.c), [native build harness](../bench_zlib_native.sh), [zlib-fast production harness](../bench-zlib-fast/) | [Native receipt](../../docs/benchmarks/zlib-native-ab-2026-12-25.json), [production A/B](../../docs/benchmarks/zlib-fast-production-ab-2026-12-25.json) |
| Buffer allocator and math | [Buffer runner](bench_native_buffer.py), [allocator source harness](../native_buffer_benchmark.rs), [math harness](../native_math_benchmark.rs) | [Buffer receipt](../../docs/benchmarks/native-buffer-allocator.json), [library summary](../../docs/benchmarks/library-recorded.json) |
| CSV and borrow analysis | [CSV harness](../bench_astra_csv.mjs), [borrow explanation harness](../bench-borrow-explain.mjs) | [Historical receipts and documented summaries](../../docs/benchmarks/) |

Run commands from the repository root. Supply the exact release executables
you want to compare; the runners do not automatically install rival tools.

```sh
# Use absolute paths for previously built executables.
python3 scripts/benchmarks/native/runner_four.py --mikasa /path/to/mikasa \
  --blood /path/to/blood --out native-four.json
python3 scripts/bench_native_cli.py --mikasa /path/to/mikasa \
  --samples 20 --output cli.json
python3 scripts/bench_native_cli.py --mikasa /path/to/mikasa --mikasa-tools /path/to/mikasa-tools \
  --grep /usr/bin/grep --build-flags "mikasa-tools=cargo build --release" --samples 30 --output tools.json
python3 scripts/benchmarks/threads/compare.py --before /path/to/old/astra --after /path/to/new/astra \
  --before-revision OLD --after-revision NEW --build-flags "cargo build --release" --samples 9 --output threads.json
python3 scripts/benchmarks/aot_coverage.py --mikasa /path/to/mikasa --output coverage.json
python3 scripts/benchmarks/aot_coverage.py --mikasa /path/to/mikasa --authorize --output granted.json
python3 scripts/benchmarks/sdk_size.py --work /path/to/scratch --output sdk-size.json
python3 scripts/benchmarks/base64_ab.py /path/to/old-base64 /path/to/new-base64 \
  --reference /usr/bin/base64 --runs 30 --output base64-gnu.json
python3 scripts/benchmarks/base64_blood.py --mikasa /path/to/new-base64 \
  --blood-encode /path/to/blood-encode --blood-decode /path/to/blood-decode \
  --blood-version 0.0.22 --revision "$(git rev-parse HEAD)" \
  --workspace /path/to/existing/scratch --output base64-blood.json
```

The Base64 Blood fixture uses the leaf `input`; choose an existing scratch
directory with no file of that name. Record the actual build flags and
revisions from each receipt. The historical CLI and compiler timings may not
match a different machine or current toolchain; do not combine timings from
different runs into a single ranking. For older documented microbenchmarks
without a retained standalone harness, follow the source/methodology links in
the [library summary](../../docs/benchmarks/library-recorded.json) and
[toolchain summary](../../docs/benchmarks/toolchain-recorded.json).

## Reporting results and binary sizes

- Publish all workloads, including losses, failures, and repeated runs.
- Verify exact outputs/checksums before and after timing where the harness
  supports it; report any difference in behavior or scope.
- Record executable file size in **bytes** and SHA-256 for every measured
  executable, including rivals. For compiled programs measure the generated
  artifact, not the compiler. For CLI tools record the actual executable used.
  For a split SDK report the frontend and core separately. Do not include
  input/output data, archive/compressed sizes or libraries in the executable
  size; disclose any strip, LTO or compression options.
- Use the same flags as the timed build; report ranges if sizes vary.
  In-process or compile-only measurements without an executable artifact
  should say "not applicable"; historical receipts without size evidence
  should say "not recorded", never estimate or borrow another build's size.
- Rerun timings on your own machine and compare against the raw receipt,
  including hardware, warmups, sample counts and the exact tool identities.

For a quick independent size and identity check on Linux:

```sh
stat -c '%n %s bytes' /path/to/mikasa /path/to/other-executable
sha256sum /path/to/mikasa /path/to/other-executable
```
