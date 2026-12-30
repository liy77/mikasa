# Reproducing the native CLI benchmarks

The machine-readable measurement receipt is [benchmarks/cli-tools.json](benchmarks/cli-tools.json). The [published charts](https://liy77.github.io/mikasa/docs/benchmarks/#cli-tools) use its verified results directly. These are end-to-end measurements of four small, precisely defined CLI operations, not rankings of every feature of every tool or language. Historical receipts: [initial](benchmarks/cli-tools-initial.json), [JSON parallel pass](benchmarks/cli-tools-json-parallel.json), [fixed-width worker pass](benchmarks/cli-tools-worker-pipeline.json) and [previous block tuning](benchmarks/cli-tools-2858a6b.json).

## Build and run

Build Mikasa in release mode on the benchmark host, not in debug mode. Provide actual rival binaries; do not time wrappers that initiate downloads or builds on each invocation. All executables and data should be on comparable local filesystems. On WSL, for example, use the Linux filesystem rather than the mounted Windows volume. Stop concurrent builds before timing.

```sh
cargo build --locked --release --bin mikasa
python3 scripts/bench_native_cli.py \
    --mikasa target/release/mikasa \
    --revision "$(git rev-parse HEAD)" \
    --jq /path/to/jq --bjq /path/to/bjq \
    --ripgrep /path/to/rg --bgrep /path/to/bgrep \
    --gawk /usr/bin/gawk --bawk /path/to/bawk \
    --workspace /path/to/local/benchmark-workspace \
    --rows 400000 --samples 20 --warmup 3 \
    --output docs/benchmarks/cli-tools.json
```

The script generates deterministic UTF-8 JSON Lines, message logs, and comma-delimited fields, including escaped JSON, non-ASCII strings and empty fields. It independently generates the exact expected bytes for the four workloads. Each competitor must exit successfully and match expected byte length and SHA-256 both before and after timing. Missing rivals remain skipped; incompatible or incorrect results remain errors and get no timing.

Each measured run starts a fresh process, reads the same file, performs the same operation and writes stdout to the null device. Input generation and correctness hashing are not timed. The script alternates rivals in seeded, shuffled order, performs warmups, and records every wall-time sample, the median and nearest-rank p95. This is warm-cache process latency, not a cold-disk benchmark. The receipt stores host CPU, logical CPUs, RAM, OS, filesystem, locale, candidate commit, exact argument vectors, versions and executable hashes.

### JSON projection mode

For releases with ordered parallel file projection, the two JSON workloads use the default raw-output regular-file path (no explicit thread flags). The implementation caps workers at the smaller of eight and Rust's available_parallelism(), chooses worker count using a 256 KiB target per partition in batches of at most 4 MiB, aligns partition boundaries to complete lines, and reduces concurrency for shorter batches. The existing serde validator still parses every field. Output and errors are committed in input order; pretty/multivalue documents or composite output return to the original parser, and stdin, --unbuffered, non-raw or more general filters stay sequential. The workload's 56.6 MB file permits the full configured worker cap on sufficiently parallel hosts. Record the host runtime's actual Rust available_parallelism value with the harness option --mikasa-jq-available-parallelism N (metadata only; it never changes the candidate's thread count).

### Literal grep pipeline mode

For the pipelined native grep release, the large-file literal search uses a single sequential file descriptor and up to four persistent workers with reusable inputs and ordered output; the reader reserves a host parallelism slot. The ordinary block size is 256 KiB for files below 64 MiB and 512 KiB for larger files. For files at least 16 MiB when three or more worker slots are available, the adaptive release starts two workers. Low-output chunks grow their reusable slots to 512 KiB; when an actual chunk emits at least half its input bytes, the pipeline widens to the available cap and uses the ordinary block size. This only changes scheduling, with no extra file reads or replay. The hybrid release begins every eligible regular-file literal search in a reusable sequential block (at most 128 KiB, with a 4 KiB minimum). A chunk emitting at least one eighth of its input can enter the ordered worker pipeline on a large file (at least 8 MiB); four consecutive chunks emitting less than one thirty-second drain queued results in order and return to sequential scanning. Each file can enter the parallel pipeline at most twice; the last entry stays parallel. Small files and low-output searches avoid thread startup, while dense scans retain the adaptive worker width. The strict unambiguous single-path or stdin literal CLI form can bypass command-tree construction, with all other options and errors still using the canonical parser. Parallel scheduling is enabled for eligible regular files of at least 8 MiB. Smaller eligible regular files use the reusable sequential block. Standard input, regular expressions, filename/line-number prefixes, count, invert and quiet retain the ordinary scanner. An overlong record continues through the ordinary scanner with its unread prefix; CRLF and unterminated records retain their existing semantics. Use `--mikasa-grep-available-parallelism N --mikasa-grep-adaptive --mikasa-grep-hybrid` to record measured host parallelism and hybrid scheduling (metadata only; omit the hybrid flag for earlier adaptive binaries, and both flags for fixed-width binaries). Sparse and no-match inputs can favor other tools; the benchmark measures the specified fixture, not every search workload. When comparing revisions, pass `--baseline-mikasa /path/to/previous --baseline-revision COMMIT`: the baseline executes the same input, in the same seeded randomized rounds, and is recorded separately in each workload.

### Hybrid grep validation

The [current matched primary receipt](benchmarks/cli-tools.json), [independent repeat](benchmarks/grep-confirmation.json) and [thirteen supplemental cases](benchmarks/grep-variants.json) record the whole executable, including startup. They cover small mixed, sparse, empty-match and dense workloads, large files with and without matches, density transitions, variable-length records and redirected standard input. Every executable is checked against identical output bytes and exit status before and after timing; no-match cases must return status 1. [Build provenance and binary hashes](benchmarks/grep-hybrid-build.json) identify the exact tested source and toolchain. The [live grep tables](https://liy77.github.io/mikasa/docs/lib-grep/#grep-verification) show all winners and losses independently.

### Historical adaptive grep validation

The [previous four-workload receipt](benchmarks/cli-tools-0c9fb6b.json) compares the actual release executables built from `0c9fb6b` and `5a68618` in the same shuffled rounds. On the 28.8 MB literal-search fixture, the new median was 8.825 ms (baseline 9.681 ms, ripgrep 12.894 ms, Blood bgrep 8.938 ms). A separately recorded 40-sample confirmation gave 9.988 ms (baseline 10.901 ms, ripgrep 13.926 ms, Blood bgrep 9.776 ms). Both measurements show an 8–9% baseline improvement; the winner against Blood is not stable at this small margin, and Blood also has the lower p95 in both runs. [Confirmation samples](benchmarks/grep-adaptive-confirmation.json) and [build provenance](benchmarks/grep-adaptive-build.json) retain all measurements and exact binary identities.

The independent [size and density cases](benchmarks/grep-adaptive-variants.json) use matched release binaries, identical expected output and exit status, and 20 samples per tool. The candidate beats Blood on the large mixed, dense and shift-to-dense cases; Blood leads the small, sparse, no-match, shift-to-sparse and variable-length cases. These are not universal performance rankings. Reproduce the supplemental suite with `scripts/bench_native_grep_variants.py --help`.

### AWK field projection pipeline mode

Regular files at least 4 MiB use up to four persistent workers for single-field projections (`$0` or `$N` with default whitespace or a single ASCII separator). Each worker reuses a 512 KiB input block and bounded output, validates the entire input as UTF-8, and returns complete records in original order, including the first invalid-record error. Standard input, small files, general projections, and multi-byte separators for `$N` stay sequential; an overlong record falls back without rereading earlier records. Record available parallelism using `--mikasa-awk-available-parallelism N` (metadata only). The reported workload is comma-delimited `$2`, not general AWK scripting.

## Standalone mikasa-tools

The [standalone receipt](benchmarks/cli-tools-standalone-2026-12-30.json) measures `mikasa-tools` in the same randomized rounds as the full `mikasa` and the rivals. Ryzen 7 5700G under WSL2, 400,000 rows, 30 samples after 3 warmups, no concurrent builds. `mikasa` was built with `--release` and stripped; `mikasa-tools` also used `codegen-units=1`, as in the release workflow. This is a separate run from the receipt above.

| Workload | Tool | Median (ms) | p95 (ms) | Bytes |
|---|---|---:|---:|---:|
| JSONL field projection | mikasa-tools | 72.14 | 78.96 | 4,679,568 |
| JSONL field projection | Mikasa | 72.65 | 79.80 | 66,911,536 |
| JSONL field projection | Blood bjq | 133.92 | 157.98 | 3,533,512 |
| JSONL field projection | jq | 770.16 | 813.02 | 2,267,912 |
| JSONL filter and projection | mikasa-tools | 47.96 | 53.06 | 4,679,568 |
| JSONL filter and projection | Mikasa | 48.58 | 55.39 | 66,911,536 |
| JSONL filter and projection | Blood bjq | 96.55 | 98.34 | 3,533,512 |
| JSONL filter and projection | jq | 805.30 | 814.55 | 2,267,912 |
| Literal search in one log file | mikasa-tools | 10.80 | 11.71 | 4,679,568 |
| Literal search in one log file | Mikasa | 12.40 | 13.10 | 66,911,536 |
| Literal search in one log file | Blood bgrep | 12.59 | 13.05 | 4,451,248 |
| Literal search in one log file | ripgrep | 17.54 | 17.81 | 5,445,512 |
| Literal search in one log file | GNU grep | 24.24 | 25.21 | 191,056 |
| Simple delimiter field extraction | mikasa-tools | 6.67 | 7.17 | 4,679,568 |
| Simple delimiter field extraction | Mikasa | 8.49 | 9.01 | 66,911,536 |
| Simple delimiter field extraction | Blood bawk | 13.39 | 13.80 | 1,489,752 |
| Simple delimiter field extraction | GNU awk | 62.22 | 63.07 | 901,712 |

In this run every tool writes stdout to a regular file, and the harness checks the byte count of each timed run. GNU grep stops at the first match when stdout is `/dev/null`, so `--grep` selects `--sink file`. The [first attempt](benchmarks/cli-tools-standalone-devnull-2026-12-30.json) used `/dev/null` and is kept for reference only. GNU grep and GNU awk link shared libraries, which their sizes exclude. Add `--mikasa-tools PATH`, `--grep PATH` and `--build-flags TOOL=FLAGS` to the command above to repeat it.

## Rival versions and official sources

Use the versions recorded in the receipt; a new release is a new measurement, not a drop-in replacement for historical numbers. Stable rival binaries verified for the Dec 24 comparison include:

| Utility | Version | Official source |
| --- | --- | --- |
| jq | 1.8.2 | [jqlang release](https://github.com/jqlang/jq/releases/tag/jq-1.8.2) |
| ripgrep | 15.1.0 | [BurntSushi release](https://github.com/BurntSushi/ripgrep/releases/tag/15.1.0) |
| GNU awk | 5.3.2 | [GNU gawk](https://www.gnu.org/software/gawk/) / the benchmark host's Ubuntu package |
| Blood bjq | 0.1.2 | [anomalyco tap formula](https://github.com/anomalyco/homebrew-tap/blob/master/bjq.rb) |
| Blood bgrep | 0.1.9 | [anomalyco tap formula](https://github.com/anomalyco/homebrew-tap/blob/master/bgrep.rb) |
| Blood bawk | 0.1.3 | [anomalyco tap formula](https://github.com/anomalyco/homebrew-tap/blob/master/bawk.rb) |

The Blood x86-64 Linux archives were verified against the checksums in the official distribution formula:

- [bjq 0.1.2 archive](https://anoma.ly/release/bjq/files/8757312032b4f1be78102a0773683cab7369937d70bacd451622c1c1d7fa939e/bjq-0.1.2-linux-x64.tar.gz), SHA-256 8757312032b4f1be78102a0773683cab7369937d70bacd451622c1c1d7fa939e.
- [bgrep 0.1.9 archive](https://anoma.ly/release/bgrep/files/329abdc0d96467cb97d56cbfdc4f8c64dff051c97ae284deccbf1e81ac6d37fb/bgrep-0.1.9-linux-x64.tar.gz), SHA-256 329abdc0d96467cb97d56cbfdc4f8c64dff051c97ae284deccbf1e81ac6d37fb.
- [bawk 0.1.3 archive](https://anoma.ly/release/bawk/files/49ce3d651b142fc0a16c5d56e4fbb58f33e96eda275df0b1e77d1195aadc63b9/bawk-0.1.3-linux-x64.tar.gz), SHA-256 49ce3d651b142fc0a16c5d56e4fbb58f33e96eda275df0b1e77d1195aadc63b9.

The official Blood project and compiler sources are [anomalyco/blood](https://github.com/anomalyco/blood). These are its actual distributed CLI utilities, not reimplementations of Blood in another language. The receipt also records SHA-256 of every executable used.

## Interpret the charts

Lower elapsed time is better for the exact operation measured. jq, bjq, ripgrep, bgrep, GNU awk and bawk support features outside the Mikasa CLI subset; these are not included in the tests. A win or loss on one deterministic input cannot prove a universal language or tool speed ranking.

To independently test the harness's fixture construction, output verification and percentile calculation:

```sh
cd scripts
python3 -B -m unittest test_bench_native_cli -v
```

## Current compact grep frontend (Linux tmpfs)

The selected Linux x86-64 **static C runtime (static CRT)** frontend runs the
real Mikasa grep engine without launching the sibling compiler. Its stripped
executable size is **3.96 MiB** (4,148,432 bytes), smaller than Blood bgrep
(**4.25 MiB**) and ripgrep (**5.19 MiB**). The separate compiler core is
47,975,376 bytes and was not measured. This is not the installed SDK size
or a freestanding Mikasa-generated AOT program.

Two 30-sample interleaved runs on a Linux tmpfs benchmark workspace verified
the exact output and exit status of all 13 workloads. Mikasa had the lowest
median in **13/13 in both rounds** against Blood and ripgrep. This is a
measurement of these 13 inputs and configurations, not all possible grep
workloads or all p95 values.

The large no-match workload was the remaining bottleneck. On the same new
tmpfs runs, it measured 6.162 and 6.214 ms, versus the matched reference
frontend's 6.471 and 7.148 ms, Blood's 8.178 and 8.310 ms, and ripgrep's
15.362 and 14.824 ms. The paired median gains over the reference were 0.633
and 0.648 ms (21 of 30 paired rounds faster in each run). The focused
30-sample experiment measured 6.180 vs 7.606 ms, a paired gain of 1.362 ms
(23/30). Unsuccessful approaches are retained. Shared-host scheduling and
filesystem differences limit generalization.

On Unix, medium-to-large regular files with moderate observed output density
can use disjoint record-aligned positional reads across up to eight workers.
Each worker stages at most 8 MiB of output; overlong records, changed file
metadata, read/allocation errors, or limits decline before any staged output
is published and fall back to the streaming scanner. Output order, CRLF,
arbitrary bytes and unterminated final records remain unchanged. Small scans
avoid thread-capacity discovery, and the large sparse scout starts earlier. It now uses 256 KiB cache-local read buffers
and the caller scans the first stripe alongside up to seven peer workers,
avoiding an extra thread while preserving ordered results. These are general
scan strategies, not rules based
on benchmark input names. The static CRT profile separately reduces startup
cost at the expense of a larger executable than the dynamic frontend.

[First round](benchmarks/grep-compact-local-scout-first-2026-12-25.json) ·
[Repeat](benchmarks/grep-compact-local-scout-repeat-2026-12-25.json) ·
[Build, hashes, all experiments](benchmarks/grep-compact-optimization-round3-provenance-2026-12-25.json).

### Don't trust? Test yourself

On a Linux x86-64 build host with a GNU C toolchain and the pinned Rust/submodule
dependencies, build the selected frontend using the named profile. The
explicit target keeps host proc macros dynamic:

```sh
CARGO_PROFILE_COMPACT_SDK_LTO=thin RUSTFLAGS="-C target-feature=+crt-static" \
  cargo build --locked --profile compact-sdk -p mikasa-frontend \
    --target x86_64-unknown-linux-gnu
```

Use the built frontend as `mikasa` and place a compatible compiler core next
to it under the SDK's `mikasa-core` name for the runner's version probe. The
grep measurement does not launch that core. Retain a separately built
reference frontend when supplying the baseline, and use the exact rival
executables listed above. Run the [full variation harness](https://github.com/liy77/mikasa/blob/main/scripts/bench_native_grep_variants.py)
with `--samples 30 --warmup 3` and a fresh output filename. See
[all benchmark scripts](https://github.com/liy77/mikasa/tree/main/scripts/benchmarks).
New hosts produce new measurements, not replacements for the recorded raw
samples.

### Historical static CRT (reference only)

The earlier static CRT frontend measured 4,148,240 bytes, won 11/13 and
12/13 comparisons, and lost the repeat large no-match workload by 0.006 ms.
Both raw rounds remain available:
[first](benchmarks/grep-compact-static-scout-first-2026-12-25.json),
[repeat](benchmarks/grep-compact-static-scout-repeat-2026-12-25.json) and
[provenance](benchmarks/grep-compact-optimization-round2-provenance-2026-12-25.json).
They are reference data, not the selected current profile.

### Historical / reference-only dynamic frontends

The smaller dynamic frontend from the earlier coalesced release measured
3.05 MiB (3,202,024 bytes) on overlayfs and won 6/13 and 8/13 median comparisons in two
rounds. Its [first round](benchmarks/grep-compact-coalesced-first-2026-12-25.json),
[repeat](benchmarks/grep-compact-coalesced-repeat-2026-12-25.json), and
[provenance](benchmarks/grep-compact-provenance-2026-12-25.json) remain accessible.
The new adaptive dynamic experiment on tmpfs was 3.07 MiB and won 11/13 against both
rivals and 13/13 against Blood alone in its recorded 20-sample run
([receipt](benchmarks/grep-compact-adaptive-dynamic-2026-12-25.json)).
Dynamic and static CRT measurements are distinct profiles; do not directly
compare tmpfs to historical overlayfs or WSL2 timings.

## Verified executable sizes

The original CLI receipts did not record all executable sizes. The [verified size evidence](benchmarks/executable-sizes-verified.json) recovers the exact rival binaries from their official Linux distributions and joins them to historical data **only by identical SHA-256** (the timings remain unchanged). These are uncompressed executable bytes, not the download archive, installed package, or compiler size.

| Executable | Bytes | Size |
| --- | ---: | ---: |
| Blood bgrep 0.1.9 | 4,451,248 | 4.25 MiB |
| ripgrep 15.1.0 | 5,445,512 | 5.19 MiB |
| Blood bjq 0.1.2 | 3,533,512 | 3.37 MiB |
| jq 1.8.2 | 2,267,912 | 2.16 MiB |
| Blood bawk 0.1.3 | 1,489,752 | 1.42 MiB |
| GNU awk 5.3.2-1ubuntu1 | 897,616 | 876.58 KiB |

A compact CLI frontend and the full Mikasa compiler are different artifacts. Compare the **actual executable timed in each row**; a smaller frontend does not make the compiler core or entire SDK that size.

## Standalone executable and complete SDK: paired test

Revision 73a72e6 was built with the regular release profile and as a complete
SDK whose pinned core is identical to the standalone binary. On WSL2,
40 samples per workload interleaved both profiles with the same rivals,
verifying output and status before and after timing. An external Windows
compilation overlapped this round; it was not isolated.

The standalone executable led Blood and ripgrep in 4/13 medians; the full
SDK led both in 12/13. On the 82.8 MB no-match file, medians were 11.38 ms
(standalone), 10.09 ms (SDK), and 9.15 ms (Blood). Empty file: 4.72 ms,
2.71 ms and 3.02 ms respectively. The empty-file test includes process
startup, file open/close and shutdown, not only scanning.
Static compact-frontend measurements on a different host do not measure
the full compiler.

- [Full paired receipt](benchmarks/grep-paired-73a72e6-first.json)
- [Provenance and hashes](benchmarks/grep-paired-73a72e6-provenance.json)
- [Earlier startup, A/B and RELR diagnostics (experiments)](benchmarks/grep-paired-49662dc-provenance.json)

### Static-PIE experiment: full executable without SDK

The same revision was linked with static CRT (PIE retained). In the matched
round the full executable improved median time in 13/13 workloads over
dynamic standalone, but led both Blood and ripgrep in 6/13. A separate
100-sample empty-file diagnostic reduced median time from 2.632 to 2.046 ms
(22.3% less time; Blood: 1.670 ms). ELF/PE emission and execution, C FFI, and
localhost TCP were verified. It is not the default: general NSS and dynamic
library compatibility are not established.

To reproduce the experimental profile on GNU Linux at the measured revision:

```sh
cargo rustc --locked --release --target x86_64-unknown-linux-gnu -p mikasa --bin mikasa -- -C target-feature=+crt-static
```

- [Formal receipt (concurrent compilation)](benchmarks/grep-paired-73a72e6-static-contended.json)
- [Startup diagnostic](benchmarks/grep-startup-73a72e6-static-diagnostic.json)
