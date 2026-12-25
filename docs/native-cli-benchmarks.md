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

## Current compact grep frontend (Linux overlay)

The native host-tool frontend uses the real Mikasa grep engine without loading
its sibling compiler core. The tested executable was **3.05 MiB** (3,202,024
bytes), smaller than the exact Blood bgrep and ripgrep executables below.
The separate compiler core was 47,975,376 bytes and was not timed. The frontend
is not the whole SDK or a freestanding Mikasa-generated AOT program.

Two randomized, interleaved rounds of 30 samples on the cloud Linux x86-64
overlay filesystem verified exact output and exit status on all 13 workloads.
Mikasa beat both rivals in 6/13 and 8/13 median comparisons. The coalesced
record-copy optimization and changed block size preserve CRLF, arbitrary bytes
and unterminated-line behavior; the two rounds do not establish a general
speedup over the preceding frontend. Losses and rejected experiments remain
recorded. This is not comparable to the earlier WSL2 measurements.

[First round](benchmarks/grep-compact-coalesced-first-2026-12-25.json) · [Repeat](benchmarks/grep-compact-coalesced-repeat-2026-12-25.json) · [Build, hashes and rejected experiments](benchmarks/grep-compact-provenance-2026-12-25.json).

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
